//! Folders as numbered snapshots, read on worker threads: the core of every file view. No user
//! interface and no display texts, so everything is testable; errors are values that the view
//! puts into words.
//!
//! * [`Fs`] reads folders in the background ([`Fs::load`]) and hands over [`FsEvent`]s. Every
//!   request has a [`Generation`], a lane per mount point and a deadline.
//! * [`Entry`] has an [`EntryId`], the name as bytes, size, date and the kind of link.
//! * [`trash`] knows the trash of the freedesktop specification: where it is, how its entries are
//!   described, and what it holds.
//! * [`FolderTree`] is the model of a sidebar tree on top of it.
//!
//! Files are changed by `kit-fileops` only.

mod entry;
mod exclude;
mod icons;
mod lists;
mod mounts;
mod path;
mod read;
mod service;
mod sort;
pub mod trash;
mod tree;
mod watch;

pub use entry::{Entry, EntryId, Kind, Link, LoadError, TrashMeta, extension};
pub use exclude::{DEFAULT_EXCLUDES, Excludes};
pub use icons::{FileIcon, IconRule, Tone, file_icon, register_icon_rule};
pub use lists::{Lists, Slot};
pub use mounts::Mounts;
pub use path::{clean_path, device};
pub use service::{End, Fs, FsEvent, Generation};
pub use sort::{Sort, SortKey, natural_cmp, sort_entries, sort_entries_by};
pub use tree::{FolderTree, Row, Status};

#[cfg(test)]
mod tests;
