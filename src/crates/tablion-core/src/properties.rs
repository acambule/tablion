//! What the "Properties" dialog shows about an entry. It reads the entry itself and never what a
//! link points to (rule R7). Reading is file access: call [`read`] from a task.

use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// What kind of entry it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    Link,
    /// Socket, device, pipe.
    Other,
}

/// What is known about one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Properties {
    pub path: PathBuf,
    pub kind: Kind,
    /// Where a link points to, as it is written in the link.
    pub link_target: Option<PathBuf>,
    /// Bytes of a file (of the link itself for a link).
    pub size: u64,
    /// How many entries a folder has directly in it; `None` if it cannot be read.
    pub entries: Option<u64>,
    pub modified: Option<SystemTime>,
    pub accessed: Option<SystemTime>,
    /// The time of creation, where the file system keeps one.
    pub created: Option<SystemTime>,
    /// The permission bits and the special bits (`0o7777`).
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub owner: String,
    pub group: String,
    /// Device and inode: what a change is checked against (rule R5).
    pub ident: (u64, u64),
}

impl Properties {
    pub fn name(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    }

    pub fn folder(&self) -> Option<&Path> {
        self.path.parent()
    }
}

fn time(secs: i64, nanos: i64) -> Option<SystemTime> {
    let nanos = u32::try_from(nanos).ok()?;
    match u64::try_from(secs) {
        Ok(s) => SystemTime::UNIX_EPOCH.checked_add(Duration::new(s, nanos)),
        Err(_) => SystemTime::UNIX_EPOCH.checked_sub(Duration::new(secs.unsigned_abs(), 0)),
    }
}

/// The name for a number from a file like `/etc/passwd` (`name:x:number:…`); the number itself if
/// the file has none.
pub fn name_in(table: &str, number: u32) -> Option<String> {
    table.lines().find_map(|line| {
        let mut parts = line.split(':');
        let name = parts.next()?;
        let _password = parts.next()?;
        (parts.next()?.parse::<u32>().ok()? == number).then(|| name.to_owned())
    })
}

fn lookup(file: &str, number: u32) -> String {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|t| name_in(&t, number))
        .unwrap_or_else(|| number.to_string())
}

/// Reads the entry at `path`.
pub fn read(path: &Path) -> io::Result<Properties> {
    let meta = std::fs::symlink_metadata(path)?;
    let file_type = meta.file_type();
    let kind = if file_type.is_symlink() {
        Kind::Link
    } else if file_type.is_dir() {
        Kind::Dir
    } else if file_type.is_file() {
        Kind::File
    } else {
        Kind::Other
    };
    let link_target = (kind == Kind::Link)
        .then(|| std::fs::read_link(path).ok())
        .flatten();
    let entries = (kind == Kind::Dir)
        .then(|| std::fs::read_dir(path).ok().map(|d| d.count() as u64))
        .flatten();
    Ok(Properties {
        path: path.to_owned(),
        kind,
        link_target,
        size: meta.len(),
        entries,
        modified: time(meta.mtime(), meta.mtime_nsec()),
        accessed: time(meta.atime(), meta.atime_nsec()),
        created: meta.created().ok(),
        mode: meta.mode() & 0o7777,
        uid: meta.uid(),
        gid: meta.gid(),
        owner: lookup("/etc/passwd", meta.uid()),
        group: lookup("/etc/group", meta.gid()),
        ident: (meta.dev(), meta.ino()),
    })
}
