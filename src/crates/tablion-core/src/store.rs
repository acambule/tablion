use std::fs;
use std::path::{Path, PathBuf};

use kit_session::{keep_unusable, write_text};
use kit_workspaces::LoadError;

use crate::Groups;

/// How many older versions of the file are kept next to it (`.bak1` is the previous one).
const GENERATIONS: usize = 3;

/// What the user has to be told about loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The file was damaged; an older version of it was used. The damaged file was kept.
    Recovered,
    /// No version could be used and a new state was made. The damaged files were kept.
    Fresh,
    /// The file comes from a newer version of Tablion. Nothing is saved over it.
    TooNew,
}

/// A state that was read, and what to do with it.
#[derive(Debug)]
pub struct Loaded {
    pub groups: Groups,
    pub notice: Option<Notice>,
    /// `false` while saving would destroy something that is worth keeping.
    pub may_save: bool,
}

/// The file of the groups: `workspaces.json` in the state folder.
#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn new(state_dir: &Path) -> Self {
        Self {
            path: state_dir.join("workspaces.json"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn generation(&self, n: usize) -> PathBuf {
        if n == 0 {
            return self.path.clone();
        }
        let mut name = self.path.as_os_str().to_owned();
        name.push(format!(".bak{n}"));
        PathBuf::from(name)
    }

    /// Reads the state. A damaged file is kept as it is and the previous version is used; if
    /// there is none, a new state is made. A file of a newer version is never replaced.
    ///
    /// `fresh_state` makes the state for a first start or when nothing is usable.
    pub fn load(&self, fresh_state: impl FnOnce() -> Groups) -> Loaded {
        let mut damaged = false;
        for n in 0..=GENERATIONS {
            let file = self.generation(n);
            let text = match fs::read_to_string(&file) {
                Ok(text) => text,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => {
                    damaged = true;
                    continue;
                }
            };
            match Groups::from_json(&text) {
                Ok(groups) => {
                    return Loaded {
                        groups,
                        notice: damaged.then_some(Notice::Recovered),
                        may_save: true,
                    };
                }
                Err(LoadError::TooNew(_)) => {
                    keep_unusable(&file);
                    return Loaded {
                        groups: fresh_state(),
                        notice: Some(Notice::TooNew),
                        may_save: false,
                    };
                }
                Err(_) => {
                    if n == 0 {
                        keep_unusable(&file);
                    }
                    damaged = true;
                }
            }
        }
        Loaded {
            groups: fresh_state(),
            notice: damaged.then_some(Notice::Fresh),
            may_save: true,
        }
    }

    /// Writes the state (text from [`Groups::to_json`]) so that a crash leaves the old or the
    /// new file, never half of one.
    pub fn write(&self, json: &str) -> std::io::Result<()> {
        write_text(&self.path, json, GENERATIONS)
    }
}
