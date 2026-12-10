//! The command line: paths and `file://` addresses.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

/// The paths the arguments name, absolute (relative ones are taken from `cwd`) and without
/// `.` and `..`. Options (`-x`, and everything that begins with `-` before a `--`) and empty
/// arguments are skipped. `file://` addresses are decoded.
pub fn paths_from_args<I>(args: I, cwd: &Path) -> Vec<PathBuf>
where
    I: IntoIterator<Item = OsString>,
{
    let mut out = Vec::new();
    let mut options_end = false;
    for arg in args {
        let bytes = arg.as_bytes();
        if bytes.is_empty() {
            continue;
        }
        if !options_end {
            if bytes == b"--" {
                options_end = true;
                continue;
            }
            if bytes.starts_with(b"-") {
                continue;
            }
        }
        let path = match bytes.strip_prefix(b"file://") {
            Some(rest) => match from_url(rest) {
                Some(p) => p,
                None => continue,
            },
            None => PathBuf::from(&arg),
        };
        out.push(clean(&cwd.join(path)));
    }
    out
}

/// `/a%20b` or `localhost/a%20b` (the part after `file://`).
fn from_url(rest: &[u8]) -> Option<PathBuf> {
    let at = rest.iter().position(|b| *b == b'/')?;
    let (host, path) = rest.split_at(at);
    if !host.is_empty() && host != b"localhost" {
        return None;
    }
    let mut out = Vec::with_capacity(path.len());
    let mut i = 0;
    while let Some(&b) = path.get(i) {
        let hex = (b == b'%')
            .then(|| path.get(i + 1..i + 3))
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
    Some(PathBuf::from(OsString::from_vec(out)))
}

/// Takes out `.` and `..` by the text of the path (no link is followed).
fn clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The folder to show for a path: the folder itself, the folder of a file, or for something
/// that does not exist the nearest folder above it. Asks the file system.
pub fn folder_of(path: &Path) -> PathBuf {
    path.ancestors()
        .find(|p| std::fs::metadata(p).is_ok_and(|m| m.is_dir()))
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(OsStr::new("/")))
}
