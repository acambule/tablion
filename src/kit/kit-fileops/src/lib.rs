//! File operations: create, rename, copy, move, delete, and what only the system can do (trash,
//! file manager).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub mod engine;

/// Longest name of a file or folder in bytes.
const MAX_NAME: usize = 255;

/// Why an operation was not carried out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsError {
    EmptyName,
    /// `.` or `..`.
    ReservedName(String),
    Separator,
    ControlCharacter,
    TooLong,
    OuterSpace,
    /// There is already an entry of this name.
    Exists(String),
    Missing(PathBuf),
    IntoItself,
    /// The system refused; the text is the one of the system.
    System(PathBuf, String),
}

fn system(path: &Path) -> impl Fn(std::io::Error) -> FsError + '_ {
    move |e| FsError::System(path.to_owned(), e.to_string())
}

/// Checks the name of a single entry (without separators).
pub fn validate_name(name: &str) -> Result<(), FsError> {
    if name.trim().is_empty() {
        return Err(FsError::EmptyName);
    }
    if name == "." || name == ".." {
        return Err(FsError::ReservedName(name.to_owned()));
    }
    if name.contains(['/', '\\']) {
        return Err(FsError::Separator);
    }
    if name.chars().any(char::is_control) {
        return Err(FsError::ControlCharacter);
    }
    if name.len() > MAX_NAME {
        return Err(FsError::TooLong);
    }
    if name != name.trim() {
        return Err(FsError::OuterSpace);
    }
    Ok(())
}

/// What was created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    pub path: PathBuf,
    pub is_dir: bool,
}

/// Creates a file or folder below `parent`. `input` may name subfolders (`a/b/c.txt`; missing
/// folders are created) and ends with `/` for a folder; `as_dir` makes the last part a folder.
pub fn create(parent: &Path, input: &str, as_dir: bool) -> Result<Created, FsError> {
    let input = input.trim().replace('\\', "/");
    let is_dir = as_dir || input.ends_with('/');
    let parts: Vec<&str> = input.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err(FsError::EmptyName);
    }
    for p in &parts {
        validate_name(p)?;
    }
    let mut target = parent.to_owned();
    target.extend(&parts);
    if target.exists() {
        return Err(FsError::Exists(parts.join("/")));
    }
    if is_dir {
        std::fs::create_dir_all(&target).map_err(system(&target))?;
    } else {
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir).map_err(system(&target))?;
        }
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(system(&target))?;
    }
    Ok(Created {
        path: target,
        is_dir,
    })
}

/// Renames `path` within its folder. `Ok(None)` if nothing changes.
pub fn rename(path: &Path, new_name: &str) -> Result<Option<PathBuf>, FsError> {
    let new_name = new_name.trim_end_matches('/');
    validate_name(new_name)?;
    if path.file_name().is_some_and(|n| n == new_name) {
        return Ok(None);
    }
    let target = path.with_file_name(new_name);
    if target.exists() {
        return Err(FsError::Exists(new_name.to_owned()));
    }
    std::fs::rename(path, &target).map_err(system(path))?;
    Ok(Some(target))
}

/// A free name for a copy of `path`: "name - <word>.ext", then "name - <word> (2).ext", …
pub fn copy_name(path: &Path, word: &str) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // The extension begins at the last dot, but not for names like ".gitignore" and not for
    // folders.
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !path.is_dir() => (&name[..i], &name[i..]),
        _ => (name.as_str(), ""),
    };
    let mut n = 1;
    loop {
        let suffix = if n == 1 {
            format!(" - {word}")
        } else {
            format!(" - {word} ({n})")
        };
        let candidate = path.with_file_name(format!("{stem}{suffix}{ext}"));
        if !candidate.exists() {
            return candidate;
        }
        n += 1;
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if kind.is_symlink() {
            copy_link(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// A symbolic link is copied as a link, so that a link to a folder does not fail or multiply.
#[cfg(unix)]
fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(from)?, to)
}

#[cfg(not(unix))]
fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::copy(from, to).map(|_| ())
}

fn copy_entry(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_symlink() {
        copy_link(from, to)
    } else if from.is_dir() {
        copy_dir(from, to)
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

/// Copies a file or folder next to the original and returns the path of the copy.
pub fn duplicate(path: &Path, word: &str) -> Result<PathBuf, FsError> {
    if !path.exists() {
        return Err(FsError::Missing(path.to_owned()));
    }
    let to = copy_name(path, word);
    copy_entry(path, &to).map_err(system(path))?;
    Ok(to)
}

/// Moves a file or folder to a new path (the parent must exist, the target must not). Across
/// file systems it is copied and then deleted.
pub fn move_entry(from: &Path, to: &Path) -> Result<(), FsError> {
    if !from.exists() {
        return Err(FsError::Missing(from.to_owned()));
    }
    if to.exists() {
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        return Err(FsError::Exists(name.into_owned()));
    }
    if to.starts_with(from) {
        return Err(FsError::IntoItself);
    }
    match std::fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
            copy_entry(from, to).map_err(system(from))?;
            remove(from)
        }
        Err(e) => Err(system(from)(e)),
    }
}

/// Deletes for good. A symbolic link is removed, not what it points to.
pub fn remove(path: &Path) -> Result<(), FsError> {
    let result = if path.is_dir() && !path.is_symlink() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    result.map_err(system(path))
}

/// Whether there is a trash (the program `gio`).
pub fn can_trash() -> bool {
    Command::new("gio")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// Moves an entry into the trash.
pub fn trash(path: &Path) -> Result<(), FsError> {
    let out = Command::new("gio")
        .arg("trash")
        .arg("--")
        .arg(path)
        .output()
        .map_err(system(path))?;
    if out.status.success() {
        Ok(())
    } else {
        let text = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        Err(FsError::System(path.to_owned(), text))
    }
}

/// Shows the folder of an entry in the file manager.
pub fn reveal(path: &Path) -> Result<(), FsError> {
    let dir = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    let program = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(program)
        .arg(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(system(path))?;
    // Collect the process when it ends, without waiting for it here.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Opens a file or folder with the program the system has chosen for it. Waits until the
/// program that hands the file over has finished, so call it from a background task, never from
/// the window thread.
pub fn open(path: &Path) -> Result<(), FsError> {
    let program = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let status = Command::new(program)
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(system(path))?;
    if status.success() {
        Ok(())
    } else {
        Err(FsError::System(
            path.to_owned(),
            format!("{program}: {status}"),
        ))
    }
}

/// The path relative to `base`, with `/`; outside of `base` the full path.
pub fn relative_to(path: &Path, base: &Path) -> String {
    match path.strip_prefix(base) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests;
