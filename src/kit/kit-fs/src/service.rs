//! The service that reads folders in the background and hands the window numbered answers.
//!
//! * Every [`Fs::load`] gets a [`Generation`]. An answer carries the generation of its request,
//!   and the one who asked drops answers that are older than the last request (R3).
//! * A new request for a folder cancels the one still running for it.
//! * Every mount point has a lane of its own, and every request has a deadline (R10).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use kit_tasks::{Event, Job, Outcome, Spec, TaskHandle, TaskId, Tasks, Wake};

use crate::entry::{Entry, LoadError};
use crate::mounts::Mounts;
use crate::read::{BATCH, DirMsg, read_folder, read_trash};
use crate::watch::Watch;

/// Number of a request. A later request has a greater number.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default)]
pub struct Generation(u64);

/// How a reading ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// Every entry is there.
    Complete,
    /// The folder was read, but some entries are missing (R9): no deleting, no overwriting
    /// based on this listing.
    Incomplete(LoadError),
    /// Somebody asked [`Fs::cancel`].
    Cancelled,
    Failed(LoadError),
}

/// What the window learns. Always check `generation` against the last [`Fs::load`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsEvent {
    /// More entries of a folder, in no particular order.
    Batch {
        path: PathBuf,
        generation: Generation,
        entries: Vec<Entry>,
    },
    /// The last event of a request.
    Finished {
        path: PathBuf,
        generation: Generation,
        end: End,
    },
    /// A watched folder changed and has been quiet for a moment: read it again.
    Changed { path: PathBuf },
}

struct Request {
    path: PathBuf,
    generation: Generation,
    /// The end of the reading itself, until the task finishes.
    ended: Option<End>,
}

pub struct Fs {
    tasks: Tasks<DirMsg>,
    ids: Arc<AtomicU64>,
    next: u64,
    deadline: Duration,
    batch: usize,
    mounts: Mounts,
    requests: HashMap<TaskId, Request>,
    /// The running request of each folder.
    current: HashMap<PathBuf, TaskHandle>,
    watch: Option<Watch>,
    wake: Wake,
    /// The trash folders to list instead of searching the mounts (tests).
    trashes_given: Option<Vec<PathBuf>>,
    /// The trash folders the last listing of the trash location was made from.
    trash_known: Vec<PathBuf>,
    /// The folders actually watched in place of the trash location (`files` and `info`).
    trash_watched: HashSet<PathBuf>,
}

impl Fs {
    /// `wake` wakes the window when an answer is waiting (in egui: `ctx.request_repaint()`).
    pub fn new(wake: Wake) -> Self {
        let mut fs = Self {
            tasks: Tasks::new(Arc::clone(&wake)),
            ids: Arc::new(AtomicU64::new(1)),
            next: 1,
            deadline: Duration::from_secs(30),
            batch: BATCH,
            mounts: Mounts::default(),
            requests: HashMap::new(),
            current: HashMap::new(),
            watch: None,
            wake,
            trashes_given: None,
            trash_known: Vec::new(),
            trash_watched: HashSet::new(),
        };
        fs.refresh_mounts();
        fs
    }

    /// How long reading one folder may take. The default is 30 seconds.
    pub fn set_deadline(&mut self, deadline: Duration) {
        self.deadline = deadline;
    }

    /// How many entries make one [`FsEvent::Batch`]. For tests.
    pub fn set_batch(&mut self, batch: usize) {
        self.batch = batch.max(1);
    }

    /// Lists these trash folders for the trash location instead of searching the mounts. For
    /// tests, so that they never look at the trash of the user.
    pub fn set_trashes(&mut self, trashes: Vec<PathBuf>) {
        self.trashes_given = Some(trashes);
    }

    /// Reads the table of mount points again (in the background).
    pub fn refresh_mounts(&mut self) {
        self.tasks
            .spawn(Spec::lane("fs-mounts"), |job: &Job<DirMsg>| {
                let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
                job.send(DirMsg::Mounts(Mounts::parse(&text)));
                Ok(())
            });
    }

    /// Starts reading a folder and returns the number of the request. A request that is still
    /// running for the same folder is cancelled.
    pub fn load(&mut self, path: &Path) -> Generation {
        self.cancel(path);
        let generation = Generation(self.next);
        self.next += 1;
        let (dir, ids, batch) = (path.to_owned(), Arc::clone(&self.ids), self.batch);
        let handle = if crate::trash::is_location(path) {
            let spec = Spec::lane("fs-trash").with_deadline(self.deadline);
            let (given, mounts) = (self.trashes_given.clone(), self.mounts.clone());
            self.tasks.spawn(spec, move |job: &Job<DirMsg>| {
                read_trash(job, given.clone(), &mounts, &ids, batch)
            })
        } else {
            let spec = Spec::lane(self.mounts.lane(path)).with_deadline(self.deadline);
            self.tasks.spawn(spec, move |job: &Job<DirMsg>| {
                read_folder(job, &dir, &ids, batch)
            })
        };
        self.requests.insert(
            handle.id(),
            Request {
                path: path.to_owned(),
                generation,
                ended: None,
            },
        );
        self.current.insert(path.to_owned(), handle);
        generation
    }

    /// Cancels the running request for a folder; its end arrives as [`End::Cancelled`].
    pub fn cancel(&mut self, path: &Path) {
        if let Some(handle) = self.current.remove(path) {
            handle.cancel();
        }
    }

    /// Cancels every running request, for example when the view moves to another folder. The
    /// ends arrive as [`End::Cancelled`].
    pub fn cancel_all(&mut self) {
        for (_, handle) in self.current.drain() {
            handle.cancel();
        }
    }

    /// Whether a request for the folder is running.
    pub fn is_loading(&self, path: &Path) -> bool {
        self.current.get(path).is_some_and(|h| !h.is_finished())
    }

    /// Watches exactly these folders (inotify) and drops the watches of the others. A change is
    /// reported as [`FsEvent::Changed`]. Call it again when the set of folders changes.
    pub fn watch_only(&mut self, paths: &HashSet<PathBuf>) {
        if self.watch.is_none() && !paths.is_empty() {
            self.watch = Watch::new(Arc::clone(&self.wake));
        }
        // The trash location is not a folder: what is watched are the `files` and `info`
        // folders of the trash folders it was listed from.
        let mut real: HashSet<PathBuf> = paths
            .iter()
            .filter(|p| !crate::trash::is_location(p))
            .cloned()
            .collect();
        self.trash_watched.clear();
        if paths.iter().any(|p| crate::trash::is_location(p)) {
            for trash in &self.trash_known {
                for sub in ["files", "info"] {
                    self.trash_watched.insert(trash.join(sub));
                }
            }
            real.extend(self.trash_watched.iter().cloned());
        }
        if let Some(watch) = self.watch.as_mut() {
            watch.set(&real);
        }
    }

    /// Whether changes of the folder are reported. If not (no room for another watch, no
    /// support on that drive), whoever shows it has to read it again from time to time.
    pub fn is_watched(&self, path: &Path) -> bool {
        let Some(watch) = &self.watch else {
            return false;
        };
        if crate::trash::is_location(path) {
            // Nothing to watch while no trash folder exists: the view reads it again now and
            // then, and finds the first entry that way.
            return !self.trash_watched.is_empty()
                && self.trash_watched.iter().all(|p| watch.is_watched(p));
        }
        watch.is_watched(path)
    }

    /// Takes the answers that are waiting (at most `max` task events) and checks the deadlines.
    /// Call it once per frame.
    pub fn poll(&mut self, max: usize) -> Vec<FsEvent> {
        let mut out = Vec::new();
        for event in self.tasks.poll(max) {
            match event {
                Event::Message { id, message } => self.message(id, message, &mut out),
                Event::Progress { .. } => {}
                Event::Finished { id, outcome } => self.finished(id, outcome, &mut out),
            }
        }
        if let Some(watch) = &self.watch {
            let mut trash_changed = false;
            for path in watch.changed().into_iter().filter(|p| watch.is_watched(p)) {
                if self.trash_watched.contains(&path) {
                    // Both folders of a trash change together: one event for the location.
                    if !trash_changed {
                        trash_changed = true;
                        out.push(FsEvent::Changed {
                            path: crate::trash::location(),
                        });
                    }
                } else {
                    out.push(FsEvent::Changed { path });
                }
            }
        }
        out
    }

    fn message(&mut self, id: TaskId, message: DirMsg, out: &mut Vec<FsEvent>) {
        match message {
            DirMsg::Mounts(mounts) => self.mounts = mounts,
            DirMsg::Trashes(trashes) => self.trash_known = trashes,
            DirMsg::Batch(entries) => {
                if let Some(r) = self.requests.get(&id) {
                    out.push(FsEvent::Batch {
                        path: r.path.clone(),
                        generation: r.generation,
                        entries,
                    });
                }
            }
            DirMsg::End(end) => {
                if let Some(r) = self.requests.get_mut(&id) {
                    r.ended = Some(end);
                }
            }
        }
    }

    fn finished(&mut self, id: TaskId, outcome: Outcome, out: &mut Vec<FsEvent>) {
        let Some(r) = self.requests.remove(&id) else {
            return; // the mounts task
        };
        if self.current.get(&r.path).is_some_and(|h| h.id() == id) {
            self.current.remove(&r.path);
        }
        let end = match outcome {
            Outcome::Done => r.ended.unwrap_or(End::Cancelled),
            Outcome::Cancelled => End::Cancelled,
            Outcome::Failed(text) => End::Failed(LoadError::Failed(text)),
            Outcome::Panicked(text) => End::Failed(LoadError::Panicked(text)),
            Outcome::TimedOut => End::Failed(LoadError::TimedOut),
            Outcome::Rejected(text) => End::Failed(LoadError::Rejected(text)),
        };
        out.push(FsEvent::Finished {
            path: r.path,
            generation: r.generation,
            end,
        });
    }

    /// Cancels everything and waits at most `wait` for the workers; returns how many are stuck.
    pub fn shutdown(&mut self, wait: Duration) -> usize {
        if let Some(mut watch) = self.watch.take() {
            watch.stop();
        }
        self.tasks.shutdown(wait)
    }
}
