//! What the user asks of files, before it becomes a job of the engine. A request owns its
//! targets (paths and the identity the listing showed, rule R5): what is selected later does not
//! change it.

use std::path::{Path, PathBuf};

/// An entry as the user saw it in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    /// Device and inode of the entry when the folder was read.
    pub ident: Option<(u64, u64)>,
    pub is_dir: bool,
}

/// A change of files that the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAction {
    Rename {
        target: Target,
        new_name: String,
    },
    /// Into the trash.
    Trash(Vec<Target>),
    /// For good.
    Delete(Vec<Target>),
    /// Copies next to the originals, under a free name.
    Duplicate {
        folder: PathBuf,
        targets: Vec<Target>,
    },
    NewFolder {
        folder: PathBuf,
        name: String,
    },
    NewFile {
        folder: PathBuf,
        name: String,
    },
}

impl FileAction {
    /// The key of the text that says what is being done.
    pub fn label_key(&self) -> &'static str {
        match self {
            Self::Rename { .. } => "job.rename",
            Self::Trash(_) => "job.trash",
            Self::Delete(_) => "job.delete",
            Self::Duplicate { .. } => "job.duplicate",
            Self::NewFolder { .. } => "job.new_folder",
            Self::NewFile { .. } => "job.new_file",
        }
    }
}

/// Folders where the system cleans up by itself, and where the trash is of little use: Delete
/// removes for good there (after asking).
pub fn is_temporary(folder: &Path) -> bool {
    folder.starts_with("/tmp") || folder.starts_with("/var/tmp")
}
