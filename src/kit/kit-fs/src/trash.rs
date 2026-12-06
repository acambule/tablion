//! The trash as the freedesktop specification has it: `Trash/files`, `Trash/info` and a
//! `.trashinfo` file per entry. This module only reads and describes; the entries are put in
//! and taken out by `kit-fileops`.
//!
//! There is one trash in the home folder's data directory and, on other drives, `.Trash/<uid>`
//! or `.Trash-<uid>` in the top folder of the mount.

use std::ffi::OsString;
use std::fmt;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::{Kind, Mounts};

/// The place that stands for the trash in a view: not a folder, but everything in every trash
/// folder, listed together. It is a name for [`crate::Fs::load`] and [`crate::FolderTree`], not
/// a path on disk.
pub fn location() -> PathBuf {
    PathBuf::from("trash:///")
}

/// Whether `path` is [`location`].
pub fn is_location(path: &Path) -> bool {
    path.as_os_str() == "trash:///"
}

/// The user id, for the names of trash folders on other drives.
pub fn uid() -> u32 {
    std::fs::metadata("/proc/self").map_or(0, |m| m.uid())
}

/// `~/.local/share/Trash` (or below `$XDG_DATA_HOME`).
pub fn home_trash() -> Option<PathBuf> {
    let data = match std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => {
            PathBuf::from(std::env::var_os("HOME").filter(|v| !v.is_empty())?).join(".local/share")
        }
    };
    Some(data.join("Trash"))
}

/// The folders of the trash that exist: the home trash, and on every mount `.Trash/<uid>`
/// (only if it is a real folder with the sticky bit, as the specification demands) and
/// `.Trash-<uid>`. Asks the file system, so call it on a worker thread.
pub fn existing_trashes(mounts: &Mounts, home: Option<&Path>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let home = home.map(Path::to_owned).or_else(home_trash);
    if let Some(h) = home.filter(|h| h.join("files").is_dir() || h.join("info").is_dir()) {
        found.push(h);
    }
    let uid = uid();
    for point in mounts.points() {
        let shared = point.join(".Trash");
        if is_valid_shared(&shared) {
            let own = shared.join(uid.to_string());
            if own.is_dir() {
                found.push(own);
            }
        }
        let private = point.join(format!(".Trash-{uid}"));
        if private.is_dir() {
            found.push(private);
        }
    }
    found.dedup();
    found
}

/// `.Trash` must be a folder, not a link, with the sticky bit set.
pub fn is_valid_shared(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink() && m.mode() & 0o1000 != 0)
}

/// The folder a path inside a trash is relative to: the top folder of the drive for
/// `.Trash/<uid>` and `.Trash-<uid>`, none for the home trash (its paths are absolute).
pub fn top_of(trash: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let home = home.map(Path::to_owned).or_else(home_trash);
    if home.as_deref() == Some(trash) {
        return None;
    }
    let parent = trash.parent()?;
    if parent.file_name().is_some_and(|n| n == ".Trash") {
        return parent.parent().map(Path::to_owned);
    }
    Some(parent.to_owned())
}

/// A date and time as the `.trashinfo` file has it (local time, no time zone).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeletionDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl DeletionDate {
    /// `2026-12-06T15:04:05`.
    pub fn parse(text: &str) -> Option<Self> {
        let (date, time) = text.trim().split_once('T')?;
        let mut d = date.split('-');
        let mut t = time.split(':');
        let parsed = Self {
            year: d.next()?.parse().ok()?,
            month: d.next()?.parse().ok()?,
            day: d.next()?.parse().ok()?,
            hour: t.next()?.parse().ok()?,
            minute: t.next()?.parse().ok()?,
            second: t.next()?.split('.').next()?.parse().ok()?,
        };
        let valid = (1..=12).contains(&parsed.month)
            && (1..=31).contains(&parsed.day)
            && parsed.hour < 24
            && parsed.minute < 60
            && parsed.second < 61
            && d.next().is_none()
            && t.next().is_none();
        valid.then_some(parsed)
    }

    /// Now, in local time.
    pub fn now() -> Self {
        let secs = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self::local(i64::try_from(secs).unwrap_or(0))
    }

    /// Seconds since 1970 (UTC) in local time.
    pub fn local(unix: i64) -> Self {
        // SAFETY: `tm` is plain data that `localtime_r` fills in; both pointers are to live
        // locals of this function, and the function does not keep them.
        let tm = unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            let t: libc::time_t = unix;
            if libc::localtime_r(&t, &mut tm).is_null() {
                return Self::from_key(unix);
            }
            tm
        };
        let field = |v: libc::c_int| u8::try_from(v).unwrap_or(0);
        Self {
            year: tm.tm_year + 1900,
            month: field(tm.tm_mon + 1),
            day: field(tm.tm_mday),
            hour: field(tm.tm_hour),
            minute: field(tm.tm_min),
            second: field(tm.tm_sec),
        }
    }

    /// A number that grows with the date, for sorting (the date read as if it were UTC).
    pub fn key(&self) -> i64 {
        let (y, m, d) = (
            i64::from(self.year),
            i64::from(self.month),
            i64::from(self.day),
        );
        // Days from civil (Howard Hinnant).
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        days * 86_400
            + i64::from(self.hour) * 3600
            + i64::from(self.minute) * 60
            + i64::from(self.second)
    }

    fn from_key(key: i64) -> Self {
        let days = key.div_euclid(86_400);
        let rest = key.rem_euclid(86_400);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        let small = |v: i64| u8::try_from(v).unwrap_or(0);
        Self {
            year: i32::try_from(y).unwrap_or(1970),
            month: small(m),
            day: small(d),
            hour: small(rest / 3600),
            minute: small(rest % 3600 / 60),
            second: small(rest % 60),
        }
    }
}

impl fmt::Display for DeletionDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// What a `.trashinfo` file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    /// As written: absolute, or relative to the top folder of the drive.
    pub path: PathBuf,
    pub deleted: Option<DeletionDate>,
}

/// Percent-encodes a path as the specification wants it in `Path=`.
pub fn encode_path(path: &Path) -> String {
    let mut out = String::new();
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn decode_path(text: &str) -> PathBuf {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let hex = (b == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b);
                i += 1;
            }
        }
    }
    PathBuf::from(OsString::from_vec(out))
}

/// The text of a `.trashinfo` file.
pub fn format_info(path: &Path, deleted: DeletionDate) -> String {
    format!(
        "[Trash Info]\nPath={}\nDeletionDate={deleted}\n",
        encode_path(path)
    )
}

/// Reads a `.trashinfo` file. `None` if it has no usable `Path`.
pub fn parse_info(text: &str) -> Option<Info> {
    let mut path = None;
    let mut deleted = None;
    let mut in_group = false;
    for line in text.lines() {
        let line = line.trim_end();
        if line.starts_with('[') {
            in_group = line == "[Trash Info]";
        } else if in_group {
            if let Some(v) = line.strip_prefix("Path=") {
                path.get_or_insert_with(|| decode_path(v));
            } else if let Some(v) = line.strip_prefix("DeletionDate=") {
                deleted = deleted.or_else(|| DeletionDate::parse(v));
            }
        }
    }
    path.filter(|p| !p.as_os_str().is_empty())
        .map(|path| Info { path, deleted })
}

/// An entry of the trash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashItem {
    /// The trash folder it is in (the one that holds `files` and `info`).
    pub trash: PathBuf,
    /// The name in `files`; may differ from the original name.
    pub stored_name: OsString,
    pub kind: Kind,
    pub size: Option<u64>,
    /// Device and inode of the stored entry itself, as the listing saw it (R5).
    pub ident: Option<(u64, u64)>,
    /// The original place as an absolute path; `None` if the info file is missing or broken.
    pub original: Option<PathBuf>,
    pub deleted: Option<DeletionDate>,
}

impl TrashItem {
    pub fn files_path(&self) -> PathBuf {
        self.trash.join("files").join(&self.stored_name)
    }

    pub fn info_path(&self) -> PathBuf {
        info_path(&self.trash, &self.stored_name)
    }

    /// The name it had before.
    pub fn original_name(&self) -> OsString {
        self.original
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(|| self.stored_name.clone(), ToOwned::to_owned)
    }
}

pub fn info_path(trash: &Path, stored_name: &std::ffi::OsStr) -> PathBuf {
    let mut name = stored_name.to_owned();
    name.push(".trashinfo");
    trash.join("info").join(name)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrashListing {
    pub items: Vec<TrashItem>,
    /// Info files without an entry in `files`.
    pub orphan_infos: Vec<PathBuf>,
    /// `false` if a trash could not be read completely; then nothing may be emptied on the
    /// strength of this listing (R9).
    pub complete: bool,
    pub errors: Vec<(PathBuf, String)>,
}

/// Reads the trash folders. A folder that does not exist is empty, any other failure makes the
/// listing incomplete. Call it on a worker thread.
pub fn list(trashes: &[PathBuf], home: Option<&Path>) -> TrashListing {
    let mut out = TrashListing {
        complete: true,
        ..TrashListing::default()
    };
    for trash in trashes {
        let top = top_of(trash, home);
        let files = trash.join("files");
        let mut stored = std::collections::HashSet::new();
        match std::fs::read_dir(&files) {
            Ok(rd) => {
                for entry in rd {
                    let entry = match entry {
                        Ok(e) => e,
                        Err(e) => {
                            out.complete = false;
                            out.errors.push((files.clone(), e.to_string()));
                            continue;
                        }
                    };
                    let name = entry.file_name();
                    stored.insert(name.clone());
                    let meta = std::fs::symlink_metadata(entry.path()).ok();
                    let kind = match &meta {
                        Some(m) if m.is_dir() => Kind::Dir,
                        Some(m) if m.is_file() => Kind::File,
                        _ => Kind::Other,
                    };
                    let ident = meta.as_ref().map(|m| (m.dev(), m.ino()));
                    let size = meta.filter(|m| m.is_file()).map(|m| m.len());
                    let info = std::fs::read(info_path(trash, &name))
                        .ok()
                        .and_then(|b| parse_info(&String::from_utf8_lossy(&b)));
                    let original = info.as_ref().map(|i| match &top {
                        Some(top) if i.path.is_relative() => top.join(&i.path),
                        _ => i.path.clone(),
                    });
                    out.items.push(TrashItem {
                        trash: trash.clone(),
                        stored_name: name,
                        kind,
                        size,
                        ident,
                        original,
                        deleted: info.and_then(|i| i.deleted),
                    });
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                out.complete = false;
                out.errors.push((files.clone(), e.to_string()));
            }
        }
        let info_dir = trash.join("info");
        match std::fs::read_dir(&info_dir) {
            Ok(rd) => {
                for entry in rd.flatten() {
                    let name = entry.file_name();
                    let bytes = name.as_bytes();
                    let orphan = bytes
                        .strip_suffix(b".trashinfo")
                        .is_some_and(|stem| !stored.contains(&OsString::from_vec(stem.to_vec())));
                    if orphan {
                        out.orphan_infos.push(entry.path());
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                out.complete = false;
                out.errors.push((info_dir, e.to_string()));
            }
        }
    }
    out
}
