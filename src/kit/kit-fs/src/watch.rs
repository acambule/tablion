//! Watching folders with inotify: the window learns that a folder changed and reads it again.
//!
//! One background thread waits for the kernel and collects bursts of changes: a folder is
//! reported once it has been quiet for [`QUIET`]. The only `unsafe` code of this crate lives
//! here; every block says why it is sound.

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fs::File;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kit_tasks::Wake;

/// A folder is reported when nothing happened in it for this long.
pub(crate) const QUIET: Duration = Duration::from_millis(200);
/// How long the thread waits for the kernel at most (it also looks at the stop flag then).
const WAIT: Duration = Duration::from_millis(250);

/// What is watched: entries coming and going, being moved, written or changed, and the folder
/// itself going away.
const MASK: u32 = libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MOVED_FROM
    | libc::IN_MOVED_TO
    | libc::IN_CLOSE_WRITE
    | libc::IN_ATTRIB
    | libc::IN_DELETE_SELF
    | libc::IN_MOVE_SELF
    | libc::IN_ONLYDIR;

/// The size of the fixed part of `struct inotify_event`.
const HEADER: usize = 16;

/// One event of the kernel, reduced to what is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Raw {
    pub wd: i32,
    pub mask: u32,
}

/// Takes the events out of a buffer that `read` filled. A cut-off event at the end is dropped.
pub(crate) fn parse(buf: &[u8]) -> Vec<Raw> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(head) = buf.get(at..at + HEADER) {
        let word = |from: usize| -> Option<[u8; 4]> { head.get(from..from + 4)?.try_into().ok() };
        let (Some(wd), Some(mask), Some(len)) = (word(0), word(4), word(12)) else {
            break;
        };
        let len = u32::from_ne_bytes(len) as usize;
        if buf.len() < at + HEADER + len {
            break;
        }
        out.push(Raw {
            wd: i32::from_ne_bytes(wd),
            mask: u32::from_ne_bytes(mask),
        });
        at += HEADER + len;
    }
    out
}

#[derive(Default)]
struct Maps {
    by_wd: HashMap<i32, PathBuf>,
    by_path: HashMap<PathBuf, i32>,
}

struct Shared {
    maps: Mutex<Maps>,
    stop: AtomicBool,
}

/// The folders being watched and the thread that listens.
pub(crate) struct Watch {
    fd: OwnedFd,
    shared: Arc<Shared>,
    changes: Receiver<PathBuf>,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    /// `None` if the system does not let us have another inotify instance.
    pub(crate) fn new(wake: Wake) -> Option<Self> {
        // SAFETY: `inotify_init1` takes no pointers; a result >= 0 is a new descriptor.
        let raw = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if raw < 0 {
            return None;
        }
        // SAFETY: `raw` is a fresh, valid descriptor that nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let reader = File::from(fd.try_clone().ok()?);
        let shared = Arc::new(Shared {
            maps: Mutex::new(Maps::default()),
            stop: AtomicBool::new(false),
        });
        let (send, changes) = channel();
        let thread = {
            let shared = Arc::clone(&shared);
            std::thread::Builder::new()
                .name("kit-fs-watch".into())
                .spawn(move || listen(reader, &shared, &send, &wake))
                .ok()?
        };
        Some(Self {
            fd,
            shared,
            changes,
            thread: Some(thread),
        })
    }

    fn maps(&self) -> std::sync::MutexGuard<'_, Maps> {
        self.shared
            .maps
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether a folder is being watched.
    pub(crate) fn is_watched(&self, path: &Path) -> bool {
        self.maps().by_path.contains_key(path)
    }

    /// Watches exactly these folders: new ones are added, the others dropped. A folder that
    /// cannot be watched (no room left, no permission, a drive without it) is left out; ask
    /// [`Watch::is_watched`].
    pub(crate) fn set(&mut self, paths: &HashSet<PathBuf>) {
        let gone: Vec<(PathBuf, i32)> = self
            .maps()
            .by_path
            .iter()
            .filter(|(p, _)| !paths.contains(*p))
            .map(|(p, wd)| (p.clone(), *wd))
            .collect();
        for (path, wd) in gone {
            // SAFETY: the descriptor is open as long as `self` lives; no pointers are passed.
            unsafe { libc::inotify_rm_watch(self.fd.as_raw_fd(), wd) };
            let mut maps = self.maps();
            maps.by_path.remove(&path);
            maps.by_wd.remove(&wd);
        }
        for path in paths {
            if self.is_watched(path) {
                continue;
            }
            let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
                continue;
            };
            // SAFETY: the descriptor is open as long as `self` lives, and `c_path` is a valid
            // NUL-terminated string that outlives the call.
            let wd = unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), c_path.as_ptr(), MASK) };
            if wd >= 0 {
                let mut maps = self.maps();
                // The same folder reached by another name has the same number: keep one.
                if let Some(old) = maps.by_wd.insert(wd, path.clone()) {
                    maps.by_path.remove(&old);
                }
                maps.by_path.insert(path.clone(), wd);
            }
        }
    }

    /// The folders that changed and have been quiet since.
    pub(crate) fn changed(&self) -> Vec<PathBuf> {
        self.changes.try_iter().collect()
    }

    /// Stops the thread.
    pub(crate) fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Waits for the kernel until asked to stop, and reports folders that were quiet for [`QUIET`].
fn listen(mut reader: File, shared: &Shared, send: &Sender<PathBuf>, wake: &Wake) {
    let mut buf = vec![0u8; 16 * 1024];
    let mut dirty: HashMap<PathBuf, Instant> = HashMap::new();
    while !shared.stop.load(Ordering::Relaxed) {
        let wait = if dirty.is_empty() { WAIT } else { QUIET / 4 };
        if !wait_readable(&reader, wait) {
            report(&mut dirty, send, wake);
            continue;
        }
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            let events = parse(buf.get(..n).unwrap_or_default());
            let mut maps = shared.maps.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            for event in events {
                if event.mask & libc::IN_Q_OVERFLOW != 0 {
                    // Events were lost: everything may have changed.
                    dirty.extend(maps.by_path.keys().map(|p| (p.clone(), now)));
                } else if let Some(path) = maps.by_wd.get(&event.wd).cloned() {
                    if event.mask & libc::IN_IGNORED != 0 {
                        // The kernel dropped the watch (the folder is gone).
                        maps.by_wd.remove(&event.wd);
                        maps.by_path.remove(&path);
                    }
                    dirty.insert(path, now);
                }
            }
        }
        report(&mut dirty, send, wake);
    }
}

fn report(dirty: &mut HashMap<PathBuf, Instant>, send: &Sender<PathBuf>, wake: &Wake) {
    let now = Instant::now();
    let quiet: Vec<PathBuf> = dirty
        .iter()
        .filter(|(_, at)| now.duration_since(**at) >= QUIET)
        .map(|(p, _)| p.clone())
        .collect();
    for path in quiet {
        dirty.remove(&path);
        if send.send(path).is_ok() {
            wake();
        }
    }
}

/// Waits until the descriptor has something to read, at most `wait`.
fn wait_readable(file: &File, wait: Duration) -> bool {
    let mut fds = libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = i32::try_from(wait.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: `fds` is one valid `pollfd` for the whole call, and the count says so.
    let ready = unsafe { libc::poll(&mut fds, 1, millis) };
    ready > 0
}
