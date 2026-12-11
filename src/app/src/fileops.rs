//! What the user asks of files, before it becomes a job of the engine. A request owns its
//! targets (paths and the identity the listing showed, rule R5): what is selected later does not
//! change it.

use std::path::{Path, PathBuf};

use kit_clipboard::{FileList, Mode};

/// An entry as the user saw it in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    /// Device and inode of the entry when the folder was read.
    pub ident: Option<(u64, u64)>,
    pub is_dir: bool,
    /// The name shown (in the trash it is the original one, not the stored one).
    pub name: String,
}

/// A change of files that the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAction {
    Rename {
        target: Target,
        new_name: String,
    },
    /// The permission bits (`0o777`) of one entry.
    SetMode {
        target: Target,
        mode: u32,
    },
    /// Many entries at once, each with its new name: all or none.
    RenameMany(Vec<(Target, String)>),
    /// Into the trash.
    Trash(Vec<Target>),
    /// For good.
    Delete(Vec<Target>),
    /// Copies next to the originals, under a free name.
    Duplicate {
        folder: PathBuf,
        targets: Vec<Target>,
    },
    /// Symbolic links in `folder`, pointing to the targets.
    Link {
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
    /// Out of the trash, to where the entries came from.
    Restore(Vec<Target>),
    /// Entries of the trash, deleted for good.
    Purge(Vec<Target>),
    /// Everything in these trash folders, deleted for good.
    EmptyTrash(Vec<PathBuf>),
    /// Entries dropped on a folder: moved, or copied.
    Transfer {
        folder: PathBuf,
        targets: Vec<Target>,
        copy: bool,
    },
    /// What the clipboard holds, into a folder: copied, or moved if it was cut.
    Paste {
        folder: PathBuf,
        list: FileList,
    },
}

/// What the user asked of the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipAction {
    Copy(Vec<PathBuf>),
    Cut(Vec<PathBuf>),
    /// Into this folder.
    Paste(PathBuf),
}

impl FileAction {
    /// The key of the text that says what is being done.
    pub fn label_key(&self) -> &'static str {
        match self {
            Self::Rename { .. } => "job.rename",
            Self::RenameMany(_) => "job.rename_many",
            Self::SetMode { .. } => "job.set_mode",
            Self::Trash(_) => "job.trash",
            Self::Delete(_) => "job.delete",
            Self::Duplicate { .. } => "job.duplicate",
            Self::Link { .. } => "job.link",
            Self::NewFolder { .. } => "job.new_folder",
            Self::NewFile { .. } => "job.new_file",
            Self::Restore(_) => "job.restore",
            Self::Purge(_) => "job.delete",
            Self::EmptyTrash(_) => "job.empty_trash",
            Self::Transfer { copy: true, .. } => "job.copy",
            Self::Transfer { .. } => "job.move",
            Self::Paste { list, .. } if list.mode == Mode::Cut => "job.move",
            Self::Paste { .. } => "job.copy",
        }
    }
}

/// Folders where the system cleans up by itself, and where the trash is of little use: Delete
/// removes for good there (after asking).
pub fn is_temporary(folder: &Path) -> bool {
    folder.starts_with("/tmp") || folder.starts_with("/var/tmp")
}
