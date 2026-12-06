//! The tree of folders and files: read lazily, with expanded folders and a selection.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::exclude::Excludes;
use crate::sort::natural_cmp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
}

/// The content of a folder without hidden names: folders first, then files, each sorted
/// naturally. A folder that cannot be read is empty.
pub fn read_dir(dir: &Path, excludes: &Excludes) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = rd
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if excludes.matches(&name) {
                return None;
            }
            let path = e.path();
            let kind = if path.is_dir() { Kind::Dir } else { Kind::File };
            Some(Entry { name, path, kind })
        })
        .collect();
    entries.sort_by(|a, b| match (a.kind, b.kind) {
        (Kind::Dir, Kind::File) => std::cmp::Ordering::Less,
        (Kind::File, Kind::Dir) => std::cmp::Ordering::Greater,
        _ => natural_cmp(&a.name, &b.name),
    });
    entries
}

/// A visible row of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    /// Level of indentation; the children of the root are at 0.
    pub depth: usize,
    /// The name shown; `a/b/c` for compact folders.
    pub label: String,
    pub kind: Kind,
    pub expanded: bool,
}

/// So many folders the compact display joins at most (protection against loops).
const MAX_CHAIN: usize = 32;

pub struct FolderTree {
    root: PathBuf,
    excludes: Excludes,
    compact: bool,
    expanded: BTreeSet<PathBuf>,
    listings: HashMap<PathBuf, Vec<Entry>>,
    selected: Option<PathBuf>,
}

impl FolderTree {
    /// `compact`: a folder that only holds one folder is shown together with it.
    pub fn new(root: PathBuf, excludes: Excludes, compact: bool) -> Self {
        Self {
            root: crate::path::clean_path(&root),
            excludes,
            compact,
            expanded: BTreeSet::new(),
            listings: HashMap::new(),
            selected: None,
        }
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

    pub fn is_expanded(&self, path: &Path) -> bool {
        self.expanded.contains(path)
    }

    pub fn expand(&mut self, path: &Path) {
        self.expanded.insert(path.to_owned());
    }

    pub fn collapse(&mut self, path: &Path) {
        self.expanded.remove(path);
    }

    pub fn toggle(&mut self, path: &Path) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_owned());
        }
    }

    pub fn collapse_all(&mut self) {
        self.expanded.clear();
    }

    /// Changes hidden names and the compact display. `true` if something changed.
    pub fn configure(&mut self, excludes: Excludes, compact: bool) -> bool {
        if excludes == self.excludes && compact == self.compact {
            return false;
        }
        self.excludes = excludes;
        self.compact = compact;
        self.listings.clear();
        true
    }

    fn listing(&mut self, dir: &Path) -> &[Entry] {
        if !self.listings.contains_key(dir) {
            let entries = read_dir(dir, &self.excludes);
            self.listings.insert(dir.to_owned(), entries);
        }
        &self.listings[dir]
    }

    /// All visible rows from top to bottom. Reads folders as needed.
    pub fn rows(&mut self) -> Vec<Row> {
        let mut out = Vec::new();
        let root = self.root.clone();
        self.push_children(&root, 0, &mut out);
        out
    }

    fn push_children(&mut self, dir: &Path, depth: usize, out: &mut Vec<Row>) {
        for e in self.listing(dir).to_vec() {
            match e.kind {
                Kind::File => out.push(Row {
                    path: e.path,
                    depth,
                    label: e.name,
                    kind: Kind::File,
                    expanded: false,
                }),
                Kind::Dir => {
                    let (path, label) = if self.compact {
                        self.chain(&e)
                    } else {
                        (e.path.clone(), e.name.clone())
                    };
                    let expanded = self.expanded.contains(&path);
                    out.push(Row {
                        path: path.clone(),
                        depth,
                        label,
                        kind: Kind::Dir,
                        expanded,
                    });
                    if expanded {
                        self.push_children(&path, depth + 1, out);
                    }
                }
            }
        }
    }

    /// Follows folders that only hold one folder and returns the last one with the joined name.
    fn chain(&mut self, start: &Entry) -> (PathBuf, String) {
        let mut path = start.path.clone();
        let mut label = start.name.clone();
        for _ in 0..MAX_CHAIN {
            let only_dir = match self.listing(&path) {
                [only] if only.kind == Kind::Dir => Some(only.clone()),
                _ => None,
            };
            let Some(child) = only_dir else { break };
            label.push('/');
            label.push_str(&child.name);
            path = child.path;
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
        self.selected = Some(path.to_owned());
        true
    }

    /// Reads the loaded folders again and drops what is gone. `true` if the tree changed.
    pub fn refresh(&mut self) -> bool {
        let mut changed = false;
        let dirs: Vec<PathBuf> = self.listings.keys().cloned().collect();
        for dir in dirs {
            if !dir.is_dir() {
                self.listings.remove(&dir);
                changed = true;
                continue;
            }
            let fresh = read_dir(&dir, &self.excludes);
            if self.listings.get(&dir) != Some(&fresh) {
                self.listings.insert(dir, fresh);
                changed = true;
            }
        }
        let before = self.expanded.len();
        self.expanded.retain(|p| p.is_dir());
        changed |= self.expanded.len() != before;
        if self.selected.as_ref().is_some_and(|p| !p.exists()) {
            self.selected = None;
            changed = true;
        }
        changed
    }

    /// The expanded folders (for the session).
    pub fn expanded_paths(&self) -> Vec<PathBuf> {
        self.expanded.iter().cloned().collect()
    }

    /// Expands the named folders as far as they still exist below the root.
    pub fn restore_expanded(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for p in paths {
            if p.starts_with(&self.root) && p.is_dir() {
                self.expanded.insert(p);
            }
        }
    }
}
