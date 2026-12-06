//! The system calls of the engine, relative to open folders (rule R7: nothing is resolved by
//! path once a folder is open, nothing follows a link by accident).

use std::ffi::{OsStr, OsString};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::Path;

use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, RenameFlags, Stat};
use rustix::io::Errno;

use super::protocol::{EntryKind, ErrorKind, Identity, OpError, RawPath};

/// Longest name of an entry in bytes.
pub const MAX_NAME: usize = 255;

/// What one file system has shown it can do. Learned from the answers, per device.
#[derive(Debug, Clone, Copy)]
pub struct Caps {
    pub noreplace: bool,
    pub link: bool,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            noreplace: true,
            link: true,
        }
    }
}

/// The facts about an entry that the engine uses.
#[derive(Debug, Clone, Copy)]
pub struct Meta {
    pub kind: EntryKind,
    pub ident: Identity,
    pub size: u64,
    /// Blocks of 512 bytes the file takes up on disk.
    pub blocks: u64,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub atime: (i64, u32),
    pub mtime: (i64, u32),
}

impl Meta {
    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }
}

#[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
pub fn meta(st: &Stat) -> Meta {
    let kind = match FileType::from_raw_mode(st.st_mode) {
        FileType::RegularFile => EntryKind::File,
        FileType::Directory => EntryKind::Dir,
        FileType::Symlink => EntryKind::Symlink,
        FileType::Fifo => EntryKind::Fifo,
        FileType::Socket => EntryKind::Socket,
        FileType::CharacterDevice => EntryKind::CharDevice,
        FileType::BlockDevice => EntryKind::BlockDevice,
        FileType::Unknown => EntryKind::Other,
    };
    Meta {
        kind,
        ident: Identity {
            dev: st.st_dev as u64,
            ino: st.st_ino as u64,
        },
        size: u64::try_from(st.st_size).unwrap_or(0),
        blocks: u64::try_from(st.st_blocks).unwrap_or(0),
        mode: st.st_mode as u32 & 0o7777,
        uid: st.st_uid as u32,
        gid: st.st_gid as u32,
        atime: (st.st_atime as i64, clamp_nsec(st.st_atime_nsec as i64)),
        mtime: (st.st_mtime as i64, clamp_nsec(st.st_mtime_nsec as i64)),
    }
}

fn clamp_nsec(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(0).min(999_999_999)
}

/// Facts about the entry itself, never about what a link points to.
pub fn lstat(dir: BorrowedFd<'_>, name: &OsStr) -> Result<Meta, Errno> {
    rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map(|st| meta(&st))
}

pub fn fstat(fd: BorrowedFd<'_>) -> Result<Meta, Errno> {
    rustix::fs::fstat(fd).map(|st| meta(&st))
}

/// The folder part and the name of an operand. A path ending in `..` or the root has no name.
pub fn split(path: &Path) -> Result<(&Path, &OsStr), OpError> {
    let Some(name) = path.file_name() else {
        return Err(error(
            ErrorKind::InvalidName,
            path,
            None,
            "the path has no name",
        ));
    };
    let parent = match path.parent() {
        Some(p) if p.as_os_str().is_empty() => Path::new("."),
        Some(p) => p,
        None => Path::new("."),
    };
    Ok((parent, name))
}

/// Opens a folder by path. Links on the way are followed (they are the way to the folder, not
/// an operand).
pub fn open_dir(path: &Path) -> Result<OwnedFd, Errno> {
    rustix::fs::openat(
        CWD,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
}

/// Opens a folder below an open one; a link in its place is refused.
pub fn open_subdir(dir: BorrowedFd<'_>, name: &OsStr) -> Result<OwnedFd, Errno> {
    rustix::fs::openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
}

/// The names in a folder.
pub fn list(dir: BorrowedFd<'_>) -> Result<Vec<OsString>, Errno> {
    let mut names = Vec::new();
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let bytes = entry.file_name().to_bytes();
        if bytes == b"." || bytes == b".." {
            continue;
        }
        names.push(OsString::from_vec(bytes.to_vec()));
    }
    Ok(names)
}

/// Whether `dir` is `ancestor` or lies below it: walks up with `..` and compares the objects,
/// so links and mounts cannot fool it.
pub fn is_inside(dir: BorrowedFd<'_>, ancestor: Identity) -> Result<bool, Errno> {
    let mut current = rustix::fs::openat(
        dir,
        ".",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    // The depth of a path is bounded; the limit only guards against a file system that lies.
    for _ in 0..8192 {
        let here = fstat(current.as_fd())?.ident;
        if here == ancestor {
            return Ok(true);
        }
        let up = rustix::fs::openat(
            current.as_fd(),
            "..",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        if fstat(up.as_fd())?.ident == here {
            return Ok(false);
        }
        current = up;
    }
    Ok(false)
}

fn unsupported(e: Errno) -> bool {
    matches!(
        e,
        Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP | Errno::PERM
    )
}

/// Moves `from` to `to` without replacing anything. Returns `true` when the file system could
/// only do it with a check first (a weaker guarantee, to be reported).
///
/// The way down: `renameat2(RENAME_NOREPLACE)`, then a hard link followed by removal of the old
/// name (also atomic about the target), then check and plain rename.
pub fn rename_new(
    caps: &mut Caps,
    from_dir: BorrowedFd<'_>,
    from: &OsStr,
    to_dir: BorrowedFd<'_>,
    to: &OsStr,
    linkable: bool,
) -> Result<bool, Errno> {
    if caps.noreplace {
        match rustix::fs::renameat_with(from_dir, from, to_dir, to, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(false),
            Err(e) if e == Errno::NOTSUP || unsupported(e) => caps.noreplace = false,
            Err(e) => return Err(e),
        }
    }
    if linkable && caps.link {
        match rustix::fs::linkat(from_dir, from, to_dir, to, AtFlags::empty()) {
            Ok(()) => {
                // The new name exists; failing to remove the old one leaves a temporary name
                // behind, which the cleanup after a crash removes.
                let _ = rustix::fs::unlinkat(from_dir, from, AtFlags::empty());
                return Ok(false);
            }
            Err(Errno::EXIST) => return Err(Errno::EXIST),
            Err(e) if e == Errno::NOTSUP || e == Errno::MLINK || unsupported(e) => {
                caps.link = false;
            }
            Err(e) => return Err(e),
        }
    }
    match rustix::fs::statat(to_dir, to, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Err(Errno::EXIST),
        Err(Errno::NOENT) => {
            rustix::fs::renameat(from_dir, from, to_dir, to)?;
            Ok(true)
        }
        Err(e) => Err(e),
    }
}

/// Checks a single name (rule R7: names are bytes). Spaces, line breaks and other odd
/// characters are fine; what cannot be a name is rejected.
pub fn check_name(name: &OsStr, at: &Path) -> Result<(), OpError> {
    let bytes = name.as_bytes();
    let bad = |why: &str| Err(error(ErrorKind::InvalidName, at, None, why));
    if bytes.is_empty() {
        return bad("empty name");
    }
    if bytes == b"." || bytes == b".." {
        return bad("reserved name");
    }
    if bytes.contains(&b'/') {
        return bad("separator in name");
    }
    if bytes.contains(&0) {
        return bad("NUL in name");
    }
    if bytes.len() > MAX_NAME {
        return Err(error(ErrorKind::NameTooLong, at, None, "name too long"));
    }
    Ok(())
}

pub fn error(kind: ErrorKind, path: &Path, errno: Option<i32>, detail: &str) -> OpError {
    OpError {
        kind,
        path: RawPath::new(path),
        errno,
        detail: detail.to_owned(),
    }
}

/// An error of the system, attached to the path it happened at.
pub fn from_errno(e: Errno, path: &Path) -> OpError {
    let kind = match e {
        Errno::NOENT => ErrorKind::NotFound,
        Errno::ACCESS | Errno::PERM => ErrorKind::PermissionDenied,
        Errno::EXIST => ErrorKind::Exists,
        Errno::NOSPC | Errno::DQUOT | Errno::FBIG => ErrorKind::NoSpace,
        Errno::ROFS => ErrorKind::ReadOnly,
        Errno::XDEV => ErrorKind::CrossDevice,
        Errno::NAMETOOLONG => ErrorKind::NameTooLong,
        Errno::NOTEMPTY => ErrorKind::NotEmpty,
        _ => ErrorKind::Io,
    };
    OpError {
        kind,
        path: RawPath::new(path),
        errno: Some(e.raw_os_error()),
        detail: std::io::Error::from(e).to_string(),
    }
}

/// A name for "keep both": `name (2).ext`, `name (3).ext`, … Folders and names that start with
/// a dot have no extension. `n` counts from 2.
pub fn numbered_name(name: &OsStr, n: u32, is_dir: bool) -> OsString {
    let bytes = name.as_bytes();
    let split = match bytes.iter().rposition(|&b| b == b'.') {
        Some(i) if i > 0 && !is_dir => i,
        _ => bytes.len(),
    };
    let (stem, ext) = bytes.split_at(split);
    let suffix = format!(" ({n})");
    // A name that would grow beyond the limit loses the end of its stem.
    let room = MAX_NAME.saturating_sub(suffix.len() + ext.len());
    let mut out = stem.get(..room.min(stem.len())).unwrap_or(&[]).to_vec();
    out.extend_from_slice(suffix.as_bytes());
    out.extend_from_slice(ext);
    OsString::from_vec(out)
}

/// Creates a folder and the missing ones above it, with `mode` (no error if it exists).
pub fn mkdir_p(path: &Path, mode: u32) -> Result<(), Errno> {
    let mut built = std::path::PathBuf::new();
    for part in path.components() {
        built.push(part);
        if matches!(
            part,
            std::path::Component::RootDir | std::path::Component::Prefix(_)
        ) {
            continue;
        }
        match rustix::fs::mkdirat(CWD, &built, Mode::from_bits_truncate(mode)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
