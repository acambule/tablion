//! What a folder holds: entries with an identity, and the snapshot of a folder.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use crate::trash::DeletionDate;

/// Identity of an entry. It never changes while the entry stays in its folder (also over
/// reloads), and is never reused for another entry. Hold on to this, not to a row number (R2).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct EntryId(pub(crate) u64);

impl EntryId {
    /// An id with a number of one's own choosing, for tests of code that works on ids.
    #[doc(hidden)]
    pub fn test(number: u64) -> Self {
        Self(number)
    }

    #[doc(hidden)]
    pub fn test_number(self) -> u64 {
        self.0
    }
}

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

/// What the trash knows about an entry in it. Only the entries of the trash location have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashMeta {
    /// The trash folder that holds it (with `files` and `info`).
    pub trash: PathBuf,
    /// The place it is stored at: `<trash>/files/<stored name>`.
    pub stored: PathBuf,
    /// Where it was before; `None` if the info file is missing or broken.
    pub original: Option<PathBuf>,
    pub deleted: Option<DeletionDate>,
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
    /// Device and inode of the entry itself (not of what a link points to), as the folder was
    /// read. An operation carries it to prove that it acts on the entry the user saw (R5).
    pub ident: Option<(u64, u64)>,
    /// Set for entries of the trash location (`trash:///`): their name is the original one, and
    /// the place they are stored at is in here.
    pub trash: Option<Arc<TrashMeta>>,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Dir
    }

    /// The part of the name after the last dot, if there is one that is not the whole name
    /// (`.env` has none).
    pub fn extension(&self) -> Option<&str> {
        extension(&self.label)
    }
}

/// The extension of a name for display and sorting (`a.tar.gz` gives `gz`).
pub fn extension(label: &str) -> Option<&str> {
    let (stem, ext) = label.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then_some(ext)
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
