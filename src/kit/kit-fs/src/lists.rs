//! A few folders read for a moment's look: the menus of a path bar and the completion of a typed
//! path. Unlike [`FolderTree`](crate::FolderTree) there is no tree and no selection, only the
//! content of folders by path.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::entry::{Entry, LoadError};
use crate::service::{End, Fs, FsEvent, Generation};
use crate::sort::sort_entries;
use crate::tree::Status;

/// So many folders are kept; the least recently asked for go first.
const KEEP: usize = 64;

/// What is known of one folder.
#[derive(Debug)]
pub struct Slot {
    generation: Generation,
    /// Folders first, then by name. While the folder is read again the old content stays.
    pub entries: Vec<Entry>,
    incoming: Option<Vec<Entry>>,
    pub status: Status,
    pub error: Option<LoadError>,
    /// For forgetting the oldest.
    used: u64,
}

impl Slot {
    /// The names of the folders in it.
    pub fn folders(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.is_dir())
    }
}

#[derive(Debug, Default)]
pub struct Lists {
    slots: HashMap<PathBuf, Slot>,
    clock: u64,
}

impl Lists {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads a folder if nothing is known of it yet.
    pub fn request(&mut self, fs: &mut Fs, path: &Path) {
        self.clock += 1;
        if let Some(slot) = self.slots.get_mut(path) {
            slot.used = self.clock;
            return;
        }
        self.start(fs, path);
    }

    /// Reads a folder again, whatever is known. What is known stays until the answer is there.
    pub fn reload(&mut self, fs: &mut Fs, path: &Path) {
        self.clock += 1;
        match self.slots.get_mut(path) {
            Some(slot) => {
                slot.generation = fs.load(path);
                slot.incoming = Some(Vec::new());
                slot.used = self.clock;
                if slot.entries.is_empty() {
                    slot.status = Status::Loading;
                }
            }
            None => self.start(fs, path),
        }
    }

    fn start(&mut self, fs: &mut Fs, path: &Path) {
        if self.slots.len() >= KEEP {
            self.forget_oldest();
        }
        self.slots.insert(
            path.to_owned(),
            Slot {
                generation: fs.load(path),
                entries: Vec::new(),
                incoming: None,
                status: Status::Loading,
                error: None,
                used: self.clock,
            },
        );
    }

    fn forget_oldest(&mut self) {
        let oldest = self
            .slots
            .iter()
            .filter(|(_, s)| s.status != Status::Loading)
            .min_by_key(|(_, s)| s.used)
            .map(|(p, _)| p.clone());
        if let Some(path) = oldest {
            self.slots.remove(&path);
        }
    }

    pub fn get(&self, path: &Path) -> Option<&Slot> {
        self.slots.get(path)
    }

    /// Takes in an answer of the [`Fs`] these lists read with; `true` if something changed.
    /// Answers to old requests and to folders nobody asked for are dropped.
    pub fn apply(&mut self, event: FsEvent) -> bool {
        match event {
            FsEvent::Batch {
                path,
                generation,
                entries,
            } => {
                let Some(slot) = self.slots.get_mut(&path) else {
                    return false;
                };
                if slot.generation != generation {
                    return false;
                }
                match slot.incoming.as_mut() {
                    Some(incoming) => incoming.extend(entries),
                    None => {
                        slot.entries.extend(entries);
                        sort_entries(&mut slot.entries);
                    }
                }
                true
            }
            FsEvent::Finished {
                path,
                generation,
                end,
            } => {
                let Some(slot) = self.slots.get_mut(&path) else {
                    return false;
                };
                if slot.generation != generation {
                    return false;
                }
                match end {
                    End::Complete | End::Incomplete(_) => {
                        if let Some(fresh) = slot.incoming.take() {
                            slot.entries = fresh;
                        }
                        sort_entries(&mut slot.entries);
                        match end {
                            End::Incomplete(e) => {
                                slot.status = Status::Incomplete;
                                slot.error = Some(e);
                            }
                            _ => {
                                slot.status = Status::Ready;
                                slot.error = None;
                            }
                        }
                    }
                    End::Failed(e) => {
                        slot.incoming = None;
                        slot.status = Status::Failed;
                        slot.error = Some(e);
                    }
                    End::Cancelled => {
                        slot.incoming = None;
                        slot.status = Status::Incomplete;
                    }
                }
                true
            }
            // Only a service that watches reads again; whoever applies answers has no say.
            FsEvent::Changed { .. } => false,
        }
    }
}
