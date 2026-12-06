//! What a folder holds: entries with an identity, and the snapshot of a folder.

use std::ffi::OsString;
use std::fmt;
use std::time::SystemTime;

/// Identity of an entry. It never changes while the entry stays in its folder (also over
/// reloads), and is never reused for another entry. Hold on to this, not to a row number (R2).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct EntryId(pub(crate) u64);

impl fmt::Display for EntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// What an entry is. For a link, what it points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    /// Sockets, pipes, devices, and links whose target cannot be read.
    Other,
}

/// Whether an entry is a symbolic link (R7: a link is an object of its own, never resolved
/// silently).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    None,
    /// The target exists; `Entry::kind` is the kind of the target.
    Valid,
    Broken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: EntryId,
    /// The name as the file system has it; need not be valid UTF-8.
    pub name: OsString,
    /// The name for display (and sorting): invalid bytes are replaced.
    pub label: String,
    pub kind: Kind,
    pub link: Link,
    /// Size of a file in bytes; `None` for folders and when the system did not tell.
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    /// The name begins with a dot.
    pub hidden: bool,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Dir
    }
}

/// Why a folder could not be read (completely).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The folder is gone.
    NotFound,
    PermissionDenied,
    /// The system said no; the text is the one of the system.
    Failed(String),
    /// It took longer than the deadline (a hanging drive).
    TimedOut,
    /// The reading went wrong inside (a bug); the text is for the log.
    Panicked(String),
    /// The lane of this mount point is clogged by stuck readers.
    Rejected(String),
}

impl LoadError {
    pub(crate) fn from_io(error: &std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound,
            std::io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            _ => Self::Failed(error.to_string()),
        }
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::PermissionDenied => f.write_str("permission denied"),
            Self::Failed(text) | Self::Panicked(text) | Self::Rejected(text) => f.write_str(text),
            Self::TimedOut => f.write_str("timed out"),
        }
    }
}
