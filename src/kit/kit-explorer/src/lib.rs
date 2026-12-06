//! The core of the file explorer: reading folders, hiding names, sorting, expanding and
//! collapsing, and the file operations. No user interface and no display texts, so everything is
//! testable; errors are values that the view puts into words.

mod exclude;
mod icons;
mod ops;
mod path;
mod sort;
mod tree;

pub use exclude::{DEFAULT_EXCLUDES, Excludes};
pub use icons::{FileIcon, IconRule, Tone, file_icon, register_icon_rule};
pub use ops::{
    Created, FsError, can_trash, copy_name, create, duplicate, move_entry, relative_to, remove,
    rename, reveal, trash, validate_name,
};
pub use path::clean_path;
pub use sort::natural_cmp;
pub use tree::{Entry, FolderTree, Kind, Row, read_dir};

#[cfg(test)]
mod tests;
