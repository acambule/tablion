use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::model::{GlobalSession, VERSION, WorkspaceSession};

/// Result of a read: the value (the default on errors) and possibly a warning.
#[derive(Debug, PartialEq)]
pub struct Loaded<T> {
    pub value: T,
    /// `None` if everything went well or the file simply does not exist.
    pub warning: Option<String>,
}

/// Storage of the sessions in a data directory.
#[derive(Clone, Debug)]
pub struct SessionStore {
    dir: PathBuf,
}

/// Stable short name for a workspace (derived from its path). `std::hash` is not stable between
/// versions, hence FNV-1a.
pub fn workspace_key(root: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in root.to_string_lossy().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let name = root.file_name().map_or_else(
        || "workspace".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    // Readable prefix (harmless characters only) and the hash for uniqueness.
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    format!("{slug}-{hash:016x}")
}

/// Moves files (or folders) of an earlier place to `to`. A name that is already there stays as it
/// is, one that is not in `from` is skipped. For sessions that were kept somewhere else before.
pub fn move_missing(from: &Path, to: &Path, names: &[&str]) -> std::io::Result<()> {
    for name in names {
        let (old, new) = (from.join(name), to.join(name));
        if old == new || new.symlink_metadata().is_ok() || old.symlink_metadata().is_err() {
            continue;
        }
        std::fs::create_dir_all(to)?;
        // Another drive cannot be renamed to; a single file can still be copied.
        if let Err(e) = std::fs::rename(&old, &new) {
            if !old.is_file() {
                return Err(e);
            }
            std::fs::copy(&old, &new)?;
            std::fs::remove_file(&old)?;
        }
    }
    Ok(())
}

impl SessionStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn global_path(&self) -> PathBuf {
        self.dir.join("session.json")
    }

    pub fn workspace_path(&self, root: &Path) -> PathBuf {
        self.dir
            .join("workspaces")
            .join(format!("{}.json", workspace_key(root)))
    }

    pub fn load_global(&self) -> Loaded<GlobalSession> {
        load(&self.global_path(), |s: &GlobalSession| s.version)
    }

    pub fn save_global(&self, session: &GlobalSession) -> std::io::Result<()> {
        save(&self.global_path(), session)
    }

    /// The session of a workspace; `None` if there is none yet or it is not readable.
    pub fn load_workspace(&self, root: &Path) -> Loaded<Option<WorkspaceSession>> {
        let path = self.workspace_path(root);
        if !path.exists() {
            return Loaded {
                value: None,
                warning: None,
            };
        }
        let loaded = load(&path, |s: &WorkspaceSession| s.version);
        match loaded.warning {
            Some(w) => Loaded {
                value: None,
                warning: Some(w),
            },
            None => Loaded {
                value: Some(loaded.value),
                warning: None,
            },
        }
    }

    pub fn save_workspace(&self, session: &WorkspaceSession) -> std::io::Result<()> {
        save(&self.workspace_path(&session.root), session)
    }
}

fn load<T: DeserializeOwned + Default>(path: &Path, version: impl Fn(&T) -> u32) -> Loaded<T> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Loaded {
                value: T::default(),
                warning: None,
            };
        }
        Err(e) => {
            return Loaded {
                value: T::default(),
                warning: Some(format!("{}: {e}", path.display())),
            };
        }
    };
    match serde_json::from_str::<T>(&text) {
        Ok(v) if version(&v) > VERSION => Loaded {
            value: T::default(),
            warning: Some(format!(
                "{}: comes from a newer version and is ignored{}",
                path.display(),
                kept_as(path)
            )),
        },
        Ok(v) => Loaded {
            value: v,
            warning: None,
        },
        Err(e) => Loaded {
            value: T::default(),
            warning: Some(format!(
                "{}: not readable ({e}); the session starts fresh{}",
                path.display(),
                kept_as(path)
            )),
        },
    }
}

/// How many copies of unusable files are kept next to a session file.
const KEPT_COPIES: usize = 5;

/// Copies a file that cannot be used, because the next save would overwrite it. Returns the
/// text for the warning.
fn kept_as(path: &Path) -> String {
    match keep_copy(path) {
        Ok(copy) => format!(" (kept as {})", copy.display()),
        Err(e) => format!(" (could not be kept: {e})"),
    }
}

fn keep_copy(path: &Path) -> std::io::Result<PathBuf> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = path.parent().unwrap_or(Path::new("."));
    let marker = format!("{name}.unusable-");
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // A second start within the same second does not replace the first copy.
    let mut copy = dir.join(format!("{marker}{seconds}"));
    let mut n = 1;
    while copy.exists() {
        copy = dir.join(format!("{marker}{seconds}-{n}"));
        n += 1;
    }
    fs::copy(path, &copy)?;
    // Only the newest few stay. The names sort by time because the seconds have the same length
    // for the next centuries.
    let mut copies: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(&marker))
        })
        .collect();
    copies.sort();
    let surplus = copies.len().saturating_sub(KEPT_COPIES);
    for old in copies.into_iter().take(surplus) {
        let _ = fs::remove_file(old);
    }
    Ok(copy)
}

/// Writes atomically: into a temporary file next to the target, then renames it.
fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
    write_text(path, &json, 0)
}

/// Writes a text file so that a crash or a power failure leaves either the old or the new file,
/// never a half: a temporary file next to the target is written and synced, then renamed over
/// the target, then the folder is synced.
///
/// `generations` older versions stay as `<name>.bak1` (the previous one), `<name>.bak2`, and so
/// on, so that a bad write that is a valid file all the same can still be undone by hand.
pub fn write_text(path: &Path, text: &str, generations: usize) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    if generations > 0 && path.exists() {
        rotate(path, generations)?;
    }
    fs::rename(&tmp, path)?;
    // The rename is only certain to survive a power failure once the folder is written too.
    if let Some(dir) = path.parent() {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

fn backup_path(path: &Path, n: usize) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".bak{n}"));
    PathBuf::from(name)
}

/// Shifts `.bak1` to `.bak2` and so on, drops the oldest, and copies the current file to `.bak1`.
fn rotate(path: &Path, generations: usize) -> std::io::Result<()> {
    for n in (1..generations).rev() {
        let from = backup_path(path, n);
        if from.exists() {
            fs::rename(from, backup_path(path, n + 1))?;
        }
    }
    fs::copy(path, backup_path(path, 1))?;
    Ok(())
}

/// Copies a file that cannot be used, because the next save would overwrite it, and returns a
/// text that says where the copy is (for a warning). Only the newest few copies stay.
pub fn keep_unusable(path: &Path) -> String {
    kept_as(path)
}
