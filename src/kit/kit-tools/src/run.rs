use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// How much of the error output is kept.
const STDERR_KEPT: u64 = 4096;

/// How a program ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    /// The exit code; `None` if a signal ended the program.
    pub code: Option<i32>,
    /// The start of what it said on its error output.
    pub stderr: String,
}

impl Finished {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }
}

#[derive(Debug)]
pub enum RunError {
    Empty,
    /// The program could not be started.
    Start(std::io::Error),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "the command is empty"),
            Self::Start(e) => write!(f, "the program did not start: {e}"),
        }
    }
}

impl std::error::Error for RunError {}

fn is_program(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The file of a program: `name` itself if it has a `/`, else the first folder of `path` (a
/// `PATH` text) that holds an executable file of that name.
pub fn find_program(name: &str, path: &OsStr) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if name.contains('/') {
        let file = PathBuf::from(name);
        return is_program(&file).then_some(file);
    }
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|file| is_program(file))
}

/// Starts the command, waits for it and reports how it ended. The program gets no input and its
/// normal output is dropped. It may run as long as it likes (a window of its own), so call this
/// from a task.
pub fn run(argv: &[OsString]) -> Result<Finished, RunError> {
    let (program, args) = argv.split_first().ok_or(RunError::Empty)?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(RunError::Start)?;
    let mut kept = Vec::new();
    if let Some(mut err) = child.stderr.take() {
        let _ = (&mut err).take(STDERR_KEPT).read_to_end(&mut kept);
        // Read the rest so that the program never waits for room.
        let _ = std::io::copy(&mut err, &mut std::io::sink());
    }
    let status = child.wait().map_err(RunError::Start)?;
    Ok(Finished {
        code: status.code(),
        stderr: String::from_utf8_lossy(&kept).trim().to_owned(),
    })
}
