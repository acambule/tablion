//! The protocol of the engine: jobs, commands and events. Everything here can be serialized, so
//! the engine can move into a process of its own later.
//!
//! Paths travel as raw bytes ([`RawPath`]): names on Linux need not be UTF-8, and a name that
//! does not survive a round trip would silently act on the wrong file.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A path or a name as the bytes the system uses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RawPath(Vec<u8>);

impl RawPath {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self(path.as_ref().as_os_str().as_bytes().to_vec())
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn as_os_str(&self) -> &OsStr {
        OsStr::from_bytes(&self.0)
    }

    pub fn as_path(&self) -> &Path {
        Path::new(self.as_os_str())
    }

    pub fn to_path_buf(&self) -> PathBuf {
        self.as_path().to_owned()
    }

    pub fn into_os_string(self) -> OsString {
        OsString::from_vec(self.0)
    }
}

impl From<&Path> for RawPath {
    fn from(path: &Path) -> Self {
        Self::new(path)
    }
}

impl From<PathBuf> for RawPath {
    fn from(path: PathBuf) -> Self {
        Self(path.into_os_string().into_vec())
    }
}

impl From<&OsStr> for RawPath {
    fn from(name: &OsStr) -> Self {
        Self(name.as_bytes().to_vec())
    }
}

impl From<&str> for RawPath {
    fn from(name: &str) -> Self {
        Self(name.as_bytes().to_vec())
    }
}

/// The number of a job; the engine hands them out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct JobId(pub u64);

/// Which object a path was when it was chosen: device and inode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Identity {
    pub dev: u64,
    pub ino: u64,
}

/// What an entry is. A symbolic link is a kind of its own, never what it points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    Fifo,
    Socket,
    CharDevice,
    BlockDevice,
    Other,
}

/// An entry an operation acts on. `expect` is what the user saw when choosing it (rule R5): if
/// the object behind the path is another one by now, the engine refuses to act.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operand {
    pub path: RawPath,
    pub expect: Option<Identity>,
}

impl Operand {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: RawPath::new(path),
            expect: None,
        }
    }

    pub fn expecting(path: impl AsRef<Path>, expect: Identity) -> Self {
        Self {
            path: RawPath::new(path),
            expect: Some(expect),
        }
    }
}

/// One entry of [`Operation::RenameMany`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameItem {
    pub source: Operand,
    pub new_name: RawPath,
}

/// What to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    CreateFile {
        parent: RawPath,
        name: RawPath,
    },
    CreateDir {
        parent: RawPath,
        name: RawPath,
    },
    /// A symbolic link `name` in `parent` that holds `target` as it is.
    CreateSymlink {
        parent: RawPath,
        name: RawPath,
        target: RawPath,
    },
    /// Renames within the folder; never replaces an entry.
    Rename {
        source: Operand,
        new_name: RawPath,
    },
    /// Sets the permission bits (`0o777`) of one entry. The bits above them (setuid, setgid,
    /// sticky) stay as they are. A link has no mode of its own and is refused, not followed.
    SetMode {
        target: Operand,
        mode: u32,
    },
    /// Renames many entries as one job: all of them or none. A new name may be the current name
    /// of another entry of the job (names can be swapped); nothing outside of the job is
    /// replaced. If a step fails, what was renamed is renamed back.
    RenameMany {
        items: Vec<RenameItem>,
    },
    Copy {
        sources: Vec<Operand>,
        dest_dir: RawPath,
    },
    Move {
        sources: Vec<Operand>,
        dest_dir: RawPath,
    },
    /// Deletes for good (the trash is another operation).
    Delete {
        sources: Vec<Operand>,
    },
    /// Symbolic links in `dest_dir` that point to the sources.
    Link {
        sources: Vec<Operand>,
        dest_dir: RawPath,
    },
    /// Moves to the trash of the freedesktop specification: the one of the drive the entry is
    /// on, or the one in the home folder (`home_trash`; `None` is the usual place).
    Trash {
        sources: Vec<Operand>,
        home_trash: Option<RawPath>,
    },
    /// Takes entries out of the trash and puts them where they came from. The operands are
    /// the paths in `<trash>/files`.
    Restore {
        items: Vec<Operand>,
    },
    /// Deletes entries of the trash for good (the operands are paths in `<trash>/files`).
    Purge {
        items: Vec<Operand>,
    },
    /// Deletes everything in these trash folders.
    EmptyTrash {
        trashes: Vec<RawPath>,
    },
}

/// How a name that is already taken is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Resolution {
    /// Replace the entry once the replacement is complete.
    Overwrite,
    /// Folder into folder: add to it.
    Merge,
    /// Give the new entry another name ("name (2).ext").
    KeepBoth,
    Skip,
    /// Stop the whole job.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictPolicy {
    /// Ask through an event; the answer comes as a command.
    Ask,
    /// Settle every conflict the same way. Where the choice is not possible for a conflict (a
    /// folder cannot overwrite a file), the entry is skipped.
    Always(Resolution),
}

/// What to do when an entry fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorPolicy {
    Ask,
    /// Skip the entry, go on, list it in the report.
    Skip,
    /// Stop the job.
    Abort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureChoice {
    Retry,
    Skip,
    Abort,
}

/// How a copy is checked before it counts as done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verify {
    /// The size, and that the source did not change meanwhile.
    Size,
    /// Additionally read both files again and compare them.
    Content,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationRequest {
    pub operation: Operation,
    pub conflicts: ConflictPolicy,
    pub errors: ErrorPolicy,
    /// `None`: `Size` for copies, `Content` for a move across devices.
    pub verify: Option<Verify>,
}

impl OperationRequest {
    pub fn new(operation: Operation) -> Self {
        Self {
            operation,
            conflicts: ConflictPolicy::Ask,
            errors: ErrorPolicy::Ask,
            verify: None,
        }
    }

    pub fn conflicts(mut self, policy: ConflictPolicy) -> Self {
        self.conflicts = policy;
        self
    }

    pub fn errors(mut self, policy: ErrorPolicy) -> Self {
        self.errors = policy;
        self
    }

    pub fn verify(mut self, verify: Verify) -> Self {
        self.verify = Some(verify);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ErrorKind {
    NotFound,
    PermissionDenied,
    Exists,
    NoSpace,
    ReadOnly,
    CrossDevice,
    NameTooLong,
    NotEmpty,
    InvalidName,
    /// The target lies inside the entry that is copied or moved.
    IntoItself,
    /// The object behind the path is not the one that was chosen, or it changed during copying.
    Changed,
    /// A kind of entry the engine cannot handle (socket, device).
    Unsupported,
    Io,
}

/// Why an entry failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpError {
    pub kind: ErrorKind,
    pub path: RawPath,
    /// The error number of the system, if there was one.
    pub errno: Option<i32>,
    /// The text of the system; for the log, not a display text.
    pub detail: String,
}

/// Something that could not be carried over; the entry itself is complete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Warning {
    Owner,
    Mode,
    Times,
    Xattrs,
    /// The file system cannot replace without overwriting; the engine checked first, so
    /// something created in that moment could be replaced.
    WeakReplace,
    /// A source left behind because it changed after it was copied.
    SourceKept,
    /// A kind of entry that was not copied (socket, device).
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryInfo {
    pub path: RawPath,
    pub kind: EntryKind,
    pub size: u64,
    /// Seconds since 1970.
    pub modified: i64,
}

/// A name is taken. The answer is a [`Command::Resolve`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictQuery {
    pub job: JobId,
    pub id: u64,
    pub source: EntryInfo,
    pub target: EntryInfo,
    /// The same object (a copy onto itself).
    pub same_entry: bool,
    /// What the answer may be.
    pub allowed: Vec<Resolution>,
}

/// An entry failed. The answer is a [`Command::Decide`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailureQuery {
    pub job: JobId,
    pub id: u64,
    pub error: OpError,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub job: JobId,
    pub phase: Phase,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// The entry being worked on.
    pub current: RawPath,
    pub paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Queued,
    Planning,
    Running,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// Everything was done.
    Completed,
    /// Done, but entries were skipped or failed; see the report.
    CompletedWithProblems,
    Cancelled,
    /// Stopped because of an error.
    Aborted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemStatus {
    Done,
    /// Some of the entries inside were not carried over.
    Partial,
    Skipped,
    Failed,
    /// Not reached, because the job stopped.
    Untouched,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemResult {
    pub source: RawPath,
    /// The new path (copy, move, rename, create, link).
    pub target: Option<RawPath>,
    pub status: ItemStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub job: JobId,
    pub outcome: Outcome,
    pub done: Counts,
    pub items: Vec<ItemResult>,
    pub failures: Vec<OpError>,
    pub warnings: Vec<(RawPath, Warning)>,
}

/// What the engine says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    Progress(Progress),
    Conflict(ConflictQuery),
    Failure(FailureQuery),
    Finished(Report),
}

/// What the engine is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    Submit {
        job: JobId,
        request: OperationRequest,
    },
    Pause(JobId),
    Resume(JobId),
    Cancel(JobId),
    Resolve {
        job: JobId,
        id: u64,
        resolution: Resolution,
        /// Use the answer for the following conflicts of the job as well.
        for_all: bool,
    },
    Decide {
        job: JobId,
        id: u64,
        choice: FailureChoice,
        for_all: bool,
    },
}
