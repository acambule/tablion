//! The tree of folders and files for a sidebar: folders are read in the background, expanded
//! folders and the selection are kept. Nothing here touches the disk; [`Fs`] does.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::entry::{Entry, EntryId, Kind, Link, LoadError, TrashMeta};
use crate::exclude::Excludes;
use crate::service::{End, Fs, FsEvent, Generation};
use crate::sort::{Sort, sort_entries_by};

/// While a big folder streams in, it is sorted again with every piece up to this many entries;
/// beyond that once at the end.
const SORT_WHILE_LOADING: usize = 10_000;

/// So many folders the compact display joins at most (protection against loops).
const MAX_CHAIN: usize = 32;

/// How far the reading of a folder has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Not asked for, or read completely.
    Ready,
    /// Being read. Entries that are there already are shown.
    Loading,
    /// Read, but some entries are missing (R9).
    Incomplete,
    /// Could not be read; `FolderTree::error` says why. Old entries, if any, stay.
    Failed,
}

/// A visible row of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: EntryId,
    /// The path is the key of a row across reloads and sessions.
    pub path: PathBuf,
    /// Level of indentation; the children of the root are at 0.
    pub depth: usize,
    /// The name shown; `a/b/c` for compact folders.
    pub label: String,
    pub kind: Kind,
    pub expanded: bool,
    /// Of the folder this row stands for (`Ready` for files).
    pub status: Status,
    pub link: Link,
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
    pub hidden: bool,
    /// Device and inode of the entry itself; see `Entry::ident`.
    pub ident: Option<(u64, u64)>,
    /// What the trash knows; only in the trash location.
    pub trash: Option<Arc<TrashMeta>>,
}

struct Folder {
    generation: Generation,
    entries: Vec<Entry>,
    /// A reload collects here and replaces `entries` at the end, so the folder does not flicker.
    incoming: Option<Vec<Entry>>,
    status: Status,
    error: Option<LoadError>,
}

pub struct FolderTree {
    root: PathBuf,
    excludes: Excludes,
    compact: bool,
    expanded: BTreeSet<PathBuf>,
    folders: HashMap<PathBuf, Folder>,
    selected: Option<PathBuf>,
    sort: Sort,
    /// Names with a leading dot. A sidebar shows them, a file view usually does not.
    show_hidden: bool,
    /// The rows as last made; dropped with every change of what they depend on.
    cache: Option<Vec<Row>>,
    /// Counts the changes of the rows.
    revision: u64,
    /// The revision the watches were last matched to.
    watched_revision: u64,
}

impl FolderTree {
    /// `compact`: a folder that only holds one folder is shown together with it.
    pub fn new(root: PathBuf, excludes: Excludes, compact: bool) -> Self {
        Self {
            root: crate::path::clean_path(&root),
            excludes,
            compact,
            expanded: BTreeSet::new(),
            folders: HashMap::new(),
            selected: None,
            sort: Sort::default(),
            show_hidden: true,
            cache: None,
            revision: 0,
            watched_revision: u64::MAX,
        }
    }

    fn invalidate(&mut self) {
        self.cache = None;
        self.revision += 1;
    }

    /// Changes whenever the rows may be different. A view compares it with the last one it saw
    /// to know when to look at the rows again.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The rows as last made by [`FolderTree::rows_ref`], without making them.
    pub fn rows_cached(&self) -> &[Row] {
        self.cache.as_deref().unwrap_or_default()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Name of the root for the headline.
    pub fn root_name(&self) -> String {
        self.root.file_name().map_or_else(
            || self.root.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    pub fn selected(&self) -> Option<&Path> {
        self.selected.as_deref()
    }

    pub fn select(&mut self, path: Option<PathBuf>) {
        self.selected = path;
    }

    pub fn sort(&self) -> Sort {
        self.sort
    }

    /// Sorts every folder again.
    pub fn set_sort(&mut self, sort: Sort) {
        if sort != self.sort {
            self.sort = sort;
            for folder in self.folders.values_mut() {
                sort_entries_by(&mut folder.entries, sort);
            }
            self.invalidate();
        }
    }

    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    /// Shows or hides the names with a leading dot. Nothing is read again.
    pub fn set_show_hidden(&mut self, show: bool) {
        if show != self.show_hidden {
            self.show_hidden = show;
            self.invalidate();
        }
    }

    pub fn is_expanded(&self, path: &Path) -> bool {
        self.expanded.contains(path)
    }

    pub fn expand(&mut self, path: &Path) {
        if self.expanded.insert(path.to_owned()) {
            self.invalidate();
        }
    }

    pub fn collapse(&mut self, path: &Path) {
        if self.expanded.remove(path) {
            self.invalidate();
        }
    }

    pub fn toggle(&mut self, path: &Path) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_owned());
        }
        self.invalidate();
    }

    pub fn collapse_all(&mut self) {
        self.expanded.clear();
        self.invalidate();
    }

    /// Changes hidden names and the compact display. `true` if something changed. Hidden names
    /// are filtered when the rows are made, so nothing is read again.
    pub fn configure(&mut self, excludes: Excludes, compact: bool) -> bool {
        if excludes == self.excludes && compact == self.compact {
            return false;
        }
        self.excludes = excludes;
        self.compact = compact;
        self.invalidate();
        true
    }

    /// How far the reading of a folder has got; `Ready` for one that was never asked for.
    pub fn status(&self, dir: &Path) -> Status {
        self.folders.get(dir).map_or(Status::Ready, |f| f.status)
    }

    /// Whether a reading is still under way for some folder.
    pub fn busy(&self) -> bool {
        self.folders
            .values()
            .any(|f| f.status == Status::Loading || f.incoming.is_some())
    }

    /// Why a folder could not be read (completely).
    pub fn error(&self, dir: &Path) -> Option<&LoadError> {
        self.folders.get(dir).and_then(|f| f.error.as_ref())
    }

    /// Starts reading a folder that nobody has asked for yet.
    fn ensure(&mut self, fs: &mut Fs, dir: &Path) {
        if !self.folders.contains_key(dir) {
            let generation = fs.load(dir);
            self.folders.insert(
                dir.to_owned(),
                Folder {
                    generation,
                    entries: Vec::new(),
                    incoming: None,
                    status: Status::Loading,
                    error: None,
                },
            );
        }
    }

    /// All visible rows from top to bottom. Starts reading the folders that are needed; they
    /// show up as `Status::Loading` until the answer is applied.
    pub fn rows(&mut self, fs: &mut Fs) -> Vec<Row> {
        self.rows_ref(fs).to_vec()
    }

    /// Like [`FolderTree::rows`], without a copy: the rows are made once and kept until
    /// something they depend on changes. Meant for views that draw only what is visible.
    pub fn rows_ref(&mut self, fs: &mut Fs) -> &[Row] {
        if self.cache.is_none() {
            let mut out = Vec::new();
            let root = self.root.clone();
            self.push_children(fs, &root, 0, &mut out);
            self.cache = Some(out);
        }
        self.cache.as_deref().unwrap_or_default()
    }

    fn visible(&self, entry: &Entry) -> bool {
        (self.show_hidden || !entry.hidden) && !self.excludes.matches(&entry.label)
    }

    fn push_children(&mut self, fs: &mut Fs, dir: &Path, depth: usize, out: &mut Vec<Row>) {
        self.ensure(fs, dir);
        // The folder is taken out while its entries are walked, so the walk may read others.
        let Some(folder) = self.folders.remove(dir) else {
            return;
        };
        let (excludes, show_hidden) = (self.excludes.clone(), self.show_hidden);
        for e in folder
            .entries
            .iter()
            .filter(|e| (show_hidden || !e.hidden) && !excludes.matches(&e.label))
        {
            let path = match &e.trash {
                Some(meta) => meta.stored.clone(),
                None => dir.join(&e.name),
            };
            if e.kind != Kind::Dir {
                out.push(Row {
                    id: e.id,
                    path,
                    depth,
                    label: e.label.clone(),
                    kind: e.kind,
                    expanded: false,
                    status: Status::Ready,
                    link: e.link,
                    size: e.size,
                    modified: e.modified,
                    hidden: e.hidden,
                    ident: e.ident,
                    trash: e.trash.clone(),
                });
                continue;
            }
            let (path, label) = if self.compact {
                self.chain(fs, path, e.label.clone())
            } else {
                (path, e.label.clone())
            };
            let expanded = self.expanded.contains(&path);
            if expanded {
                self.ensure(fs, &path);
            }
            out.push(Row {
                id: e.id,
                path: path.clone(),
                depth,
                label,
                kind: Kind::Dir,
                expanded,
                status: self.status(&path),
                link: e.link,
                size: e.size,
                modified: e.modified,
                hidden: e.hidden,
                ident: e.ident,
                trash: e.trash.clone(),
            });
            if expanded {
                self.push_children(fs, &path, depth + 1, out);
            }
        }
        self.folders.insert(dir.to_owned(), folder);
    }

    /// Follows folders that only hold one folder and returns the last one with the joined name.
    /// A folder that is not read yet ends the chain (and is asked for).
    fn chain(&mut self, fs: &mut Fs, start: PathBuf, label: String) -> (PathBuf, String) {
        let (mut path, mut label) = (start, label);
        for _ in 0..MAX_CHAIN {
            self.ensure(fs, &path);
            let only_dir = self.folders.get(&path).and_then(|f| {
                let mut visible = f.entries.iter().filter(|e| self.visible(e));
                match (visible.next(), visible.next()) {
                    (Some(only), None) if only.is_dir() && f.status != Status::Loading => {
                        Some((only.name.clone(), only.label.clone()))
                    }
                    _ => None,
                }
            });
            let Some((name, child_label)) = only_dir else {
                break;
            };
            label.push('/');
            label.push_str(&child_label);
            path.push(name);
        }
        (path, label)
    }

    /// Expands all folders down to `path` and selects it. `false` if it is not below the root
    /// (then nothing changes).
    pub fn reveal(&mut self, path: &Path) -> bool {
        let path = &crate::path::clean_path(path);
        let Ok(rel) = path.strip_prefix(&self.root) else {
            return false;
        };
        let mut dir = self.root.clone();
        let parts: Vec<_> = rel.components().collect();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            dir.push(part);
            self.expanded.insert(dir.clone());
        }
        self.invalidate();
        self.selected = Some(path.to_owned());
        true
    }

    /// Reads all loaded folders again. What is shown stays until the new content is complete.
    pub fn refresh(&mut self, fs: &mut Fs) {
        self.invalidate();
        for (dir, folder) in &mut self.folders {
            folder.generation = fs.load(dir);
            folder.incoming = Some(Vec::new());
            if folder.entries.is_empty() {
                folder.status = Status::Loading;
            }
        }
    }

    /// The folders that are loaded: the ones worth watching.
    pub fn folders(&self) -> impl Iterator<Item = &Path> {
        self.folders.keys().map(PathBuf::as_path)
    }

    /// Takes in what [`Fs::poll`] brought, reads the folders again that changed, and keeps the
    /// watches on exactly the folders that are loaded. This is what a view calls once per frame.
    pub fn handle(&mut self, fs: &mut Fs, events: Vec<FsEvent>) {
        for event in events {
            match event {
                FsEvent::Changed { path } => self.reload(fs, &path),
                other => {
                    self.apply(other);
                }
            }
        }
        if self.watched_revision != self.revision {
            self.watched_revision = self.revision;
            let folders: HashSet<PathBuf> = self.folders().map(Path::to_owned).collect();
            fs.watch_only(&folders);
        }
    }

    /// Whether every loaded folder is watched. If not, the view has to read it again from time
    /// to time (a drive without inotify, or no room left for watches).
    pub fn all_watched(&self, fs: &Fs) -> bool {
        self.folders().all(|p| fs.is_watched(p))
    }

    /// Reads one loaded folder again (it changed). What is shown stays until the new content is
    /// complete. Does nothing for a folder that is not loaded.
    pub fn reload(&mut self, fs: &mut Fs, dir: &Path) {
        let Some(folder) = self.folders.get_mut(dir) else {
            return;
        };
        folder.generation = fs.load(dir);
        folder.incoming = Some(Vec::new());
        if folder.entries.is_empty() {
            folder.status = Status::Loading;
        }
        self.invalidate();
    }

    /// Takes in what [`Fs::poll`] brought. Answers to old requests are dropped (R3). `true` if
    /// the tree changed.
    pub fn apply(&mut self, event: FsEvent) -> bool {
        match event {
            FsEvent::Batch {
                path,
                generation,
                entries,
            } => {
                let Some(folder) = self.folders.get_mut(&path) else {
                    return false;
                };
                if folder.generation != generation {
                    return false;
                }
                match folder.incoming.as_mut() {
                    Some(incoming) => incoming.extend(entries),
                    None => {
                        folder.entries.extend(entries);
                        if folder.entries.len() <= SORT_WHILE_LOADING {
                            sort_entries_by(&mut folder.entries, self.sort);
                        }
                    }
                }
                self.invalidate();
                true
            }
            FsEvent::Finished {
                path,
                generation,
                end,
            } => self.finish(&path, generation, end),
            // Only a service that watches reads again; whoever applies answers has no say.
            FsEvent::Changed { .. } => false,
        }
    }

    fn finish(&mut self, path: &Path, generation: Generation, end: End) -> bool {
        let sort = self.sort;
        let Some(folder) = self.folders.get_mut(path) else {
            return false;
        };
        if folder.generation != generation {
            return false;
        }
        match end {
            End::Failed(LoadError::NotFound) => {
                self.forget(path);
                return true;
            }
            End::Failed(error) => {
                folder.incoming = None;
                folder.status = Status::Failed;
                folder.error = Some(error);
                self.invalidate();
                return true;
            }
            End::Cancelled => {
                folder.incoming = None;
                folder.status = Status::Incomplete;
                self.invalidate();
                return true;
            }
            End::Complete => {
                folder.status = Status::Ready;
                folder.error = None;
            }
            End::Incomplete(error) => {
                folder.status = Status::Incomplete;
                folder.error = Some(error);
            }
        }
        if let Some(mut fresh) = folder.incoming.take() {
            // Entries that stay keep their identity.
            let old: HashMap<&OsString, EntryId> =
                folder.entries.iter().map(|e| (&e.name, e.id)).collect();
            for e in &mut fresh {
                if let Some(id) = old.get(&e.name) {
                    e.id = *id;
                }
            }
            folder.entries = fresh;
        }
        sort_entries_by(&mut folder.entries, sort);
        self.invalidate();
        self.prune_below(path);
        true
    }

    /// Drops what the disk no longer has below a folder that was read: selection and expanded
    /// subfolders.
    fn prune_below(&mut self, dir: &Path) {
        let Some(folder) = self.folders.get(dir) else {
            return;
        };
        let gone: Vec<PathBuf> = self
            .expanded
            .iter()
            .chain(self.selected.iter())
            .filter(|p| p.parent() == Some(dir))
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| !folder.entries.iter().any(|e| e.name == n))
            })
            .cloned()
            .collect();
        for p in gone {
            self.forget(&p);
        }
    }

    /// Forgets a folder, everything below it and the selection in it.
    fn forget(&mut self, path: &Path) {
        self.invalidate();
        self.folders.retain(|p, _| !p.starts_with(path));
        self.expanded.retain(|p| !p.starts_with(path));
        if self.selected.as_ref().is_some_and(|s| s.starts_with(path)) {
            self.selected = None;
        }
    }

    /// The expanded folders (for the session).
    pub fn expanded_paths(&self) -> Vec<PathBuf> {
        self.expanded.iter().cloned().collect()
    }

    /// Expands the named folders. Those that are gone are dropped when their reading reports it.
    pub fn restore_expanded(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for p in paths {
            if p.starts_with(&self.root) {
                self.expanded.insert(p);
            }
        }
        self.invalidate();
    }
}
