//! One running copy of the program. The first copy listens on a socket in `$XDG_RUNTIME_DIR`;
//! a copy that is started later hands its folders over and ends.
//!
//! Reading the arguments ([`paths_from_args`]) makes every path absolute before it is handed
//! over, because the first copy runs in another working folder. [`start`] blocks for a moment
//! and touches the file system: call it before the window opens, not from a frame.

mod args;
mod wire;

pub use args::{folder_of, paths_from_args};

use std::io;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

/// What a later copy asked for: the folders to show (a file stands for its folder). Empty:
/// only bring the window to the front.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub folders: Vec<PathBuf>,
}

/// What [`start`] found out.
pub enum Start {
    /// This is the first copy and must listen.
    Primary(Primary),
    /// Another copy runs and has the request; this one should end.
    Forwarded,
}

/// Called from the listening thread when a request has been queued: wake the window.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// The socket of the first copy. Dropping it removes the socket.
pub struct Primary {
    requests: Receiver<Request>,
    path: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// The socket for an id: `$XDG_RUNTIME_DIR/<id>.sock`; without that variable a file in the
/// temporary folder with the user's name.
pub fn socket_path(id: &str) -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir).join(format!("{id}.sock")),
        None => {
            let user = std::env::var("USER").unwrap_or_default();
            std::env::temp_dir().join(format!("{id}-{user}.sock"))
        }
    }
}

/// Becomes the first copy, or hands `paths` (absolute folders or files) to the one that runs.
/// An error means that neither worked: start without single-instance behavior.
pub fn start(id: &str, paths: &[PathBuf], wake: Wake) -> io::Result<Start> {
    start_at(&socket_path(id), paths, wake)
}

/// [`start`] with a socket path of its own.
pub fn start_at(socket: &Path, paths: &[PathBuf], wake: Wake) -> io::Result<Start> {
    for _ in 0..3 {
        match UnixListener::bind(socket) {
            Ok(listener) => return Ok(Start::Primary(Primary::listen(listener, socket, wake))),
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => {}
            Err(e) => return Err(e),
        }
        match send(socket, paths) {
            Ok(()) => return Ok(Start::Forwarded),
            // Nobody listens: a crash left the file behind. Take it over.
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                ) =>
            {
                let _ = std::fs::remove_file(socket);
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AddrInUse,
        "the socket of the running copy is not usable",
    ))
}

const TIMEOUT: Duration = Duration::from_secs(2);

fn send(socket: &Path, paths: &[PathBuf]) -> io::Result<()> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    wire::write_request(&mut stream, paths)?;
    wire::read_ack(&mut stream)
}

impl Primary {
    fn listen(listener: UnixListener, socket: &Path, wake: Wake) -> Self {
        use std::os::unix::fs::PermissionsExt;
        // Only the user may talk to it.
        let _ = std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600));
        let (tx, requests) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("instance".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if flag.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(mut stream) = stream else { continue };
                    let _ = stream.set_read_timeout(Some(TIMEOUT));
                    let _ = stream.set_write_timeout(Some(TIMEOUT));
                    let Ok(paths) = wire::read_request(&mut stream) else {
                        continue;
                    };
                    let folders = paths.iter().map(|p| folder_of(p)).collect();
                    if tx.send(Request { folders }).is_err() {
                        break;
                    }
                    wake();
                    let _ = wire::write_ack(&mut stream);
                }
            })
            .ok();
        Self {
            requests,
            path: socket.to_path_buf(),
            stop,
            thread,
        }
    }

    /// The requests that came in since the last call.
    pub fn poll(&self) -> Vec<Request> {
        self.requests.try_iter().collect()
    }
}

impl Drop for Primary {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wakes the thread out of `accept`.
        let _ = UnixStream::connect(&self.path);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests;
