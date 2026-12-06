//! Reading one folder on a worker thread. Nothing here runs on the window thread.

use std::fs::{DirEntry, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use kit_tasks::{Job, Stop};

use crate::entry::{Entry, EntryId, Kind, Link, LoadError, TrashMeta};
use crate::service::End;

/// How many entries go to the window in one piece. The first piece appears long before a huge
/// folder is read completely.
pub(crate) const BATCH: usize = 2_000;

/// What a reading task reports.
#[derive(Debug)]
pub(crate) enum DirMsg {
    Batch(Vec<Entry>),
    /// The last message: how the reading ended (R9: a hole is `Incomplete`, never "complete").
    End(End),
    Mounts(crate::mounts::Mounts),
    /// The trash folders a listing of the trash location was made from.
    Trashes(Vec<std::path::PathBuf>),
}

/// Reads `dir` and reports through `job`. Returns `Err` only when it was cancelled.
pub(crate) fn read_folder(
    job: &Job<DirMsg>,
    dir: &Path,
    ids: &AtomicU64,
    batch: usize,
) -> Result<(), Stop> {
    let iter = match std::fs::read_dir(dir) {
        Ok(iter) => iter,
        Err(e) => {
            job.send(DirMsg::End(End::Failed(LoadError::from_io(&e))));
            return Ok(());
        }
    };
    let mut hole: Option<LoadError> = None;
    let mut pending = Vec::with_capacity(batch.min(BATCH));
    for item in iter {
        job.check()?;
        match item {
            Ok(de) => {
                if let Some(entry) = entry_of(&de, ids) {
                    pending.push(entry);
                }
            }
            Err(e) => {
                // The listing has a hole: say so instead of showing it as complete.
                hole.get_or_insert_with(|| LoadError::from_io(&e));
            }
        }
        if pending.len() >= batch {
            job.send(DirMsg::Batch(std::mem::take(&mut pending)));
        }
    }
    if !pending.is_empty() {
        job.send(DirMsg::Batch(pending));
    }
    job.send(DirMsg::End(match hole {
        None => End::Complete,
        Some(e) => End::Incomplete(e),
    }));
    Ok(())
}

/// Reads the trash location: the entries of every trash folder, as one listing. `trashes` names
/// the folders (tests); without it they are searched on the mounts.
pub(crate) fn read_trash(
    job: &Job<DirMsg>,
    trashes: Option<Vec<std::path::PathBuf>>,
    mounts: &crate::mounts::Mounts,
    ids: &AtomicU64,
    batch: usize,
) -> Result<(), Stop> {
    let home = std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(std::path::PathBuf::from);
    let trashes =
        trashes.unwrap_or_else(|| crate::trash::existing_trashes(mounts, home.as_deref()));
    job.send(DirMsg::Trashes(trashes.clone()));
    job.check()?;
    let listing = crate::trash::list(&trashes, home.as_deref());
    let mut pending = Vec::with_capacity(batch.min(BATCH));
    for item in listing.items {
        job.check()?;
        let stored = item.files_path();
        let label = item.original_name().to_string_lossy().into_owned();
        pending.push(Entry {
            id: EntryId(ids.fetch_add(1, Ordering::Relaxed)),
            name: item.stored_name.clone(),
            label,
            kind: item.kind,
            link: Link::None,
            size: item.size,
            modified: None,
            // Nothing in the trash is hidden: it is a list of what the user threw away.
            hidden: false,
            ident: item.ident,
            trash: Some(std::sync::Arc::new(TrashMeta {
                trash: item.trash,
                stored,
                original: item.original,
                deleted: item.deleted,
            })),
        });
        if pending.len() >= batch {
            job.send(DirMsg::Batch(std::mem::take(&mut pending)));
        }
    }
    if !pending.is_empty() {
        job.send(DirMsg::Batch(pending));
    }
    job.send(DirMsg::End(if listing.complete {
        End::Complete
    } else {
        let why = listing
            .errors
            .first()
            .map(|(path, text)| format!("{}: {text}", path.display()))
            .unwrap_or_default();
        End::Incomplete(LoadError::Failed(why))
    }));
    Ok(())
}

/// `None` for an entry that vanished while the folder was read.
fn entry_of(de: &DirEntry, ids: &AtomicU64) -> Option<Entry> {
    let name = de.file_name();
    let label = name.to_string_lossy().into_owned();
    let hidden = label.starts_with('.');
    let id = EntryId(ids.fetch_add(1, Ordering::Relaxed));
    // `DirEntry::metadata` does not follow links.
    let meta = match de.metadata() {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        // Other errors: the entry is listed, with what the folder itself told.
        Err(_) => None,
    };
    let Some(meta) = meta else {
        let kind = match de.file_type() {
            Ok(t) if t.is_dir() => Kind::Dir,
            Ok(t) if t.is_file() => Kind::File,
            _ => Kind::Other,
        };
        return Some(Entry {
            id,
            name,
            label,
            kind,
            link: Link::None,
            size: None,
            modified: None,
            hidden,
            ident: None,
            trash: None,
        });
    };
    let (kind, link, size_of) = if meta.is_symlink() {
        match std::fs::metadata(de.path()) {
            Ok(target) => (kind_of(&target), Link::Valid, Some(target)),
            Err(_) => (Kind::Other, Link::Broken, None),
        }
    } else {
        (kind_of(&meta), Link::None, Some(meta.clone()))
    };
    let size = size_of.as_ref().filter(|m| m.is_file()).map(Metadata::len);
    Some(Entry {
        id,
        name,
        label,
        kind,
        link,
        size,
        modified: meta.modified().ok(),
        hidden,
        ident: Some((meta.dev(), meta.ino())),
        trash: None,
    })
}

fn kind_of(meta: &Metadata) -> Kind {
    if meta.is_dir() {
        Kind::Dir
    } else if meta.is_file() {
        Kind::File
    } else {
        Kind::Other
    }
}
