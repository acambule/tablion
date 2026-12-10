//! Changing the user's choices: which program opens a type (`mimeapps.list`) and putting a
//! desktop entry where the desktop finds it. Reads and writes files: background task only.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::Dirs;

const DEFAULTS: &str = "[Default Applications]";
const REMOVED: &str = "[Removed Associations]";

/// The text of `mimeapps.list` with `id` as the program for `mime`: first in the list of the
/// section `[Default Applications]` (the programs that were there stay behind it), and no
/// longer under `[Removed Associations]`. Everything else, also comments and unknown
/// sections, stays as it was.
pub fn with_default(text: &str, mime: &str, id: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut section = String::new();
    let mut defaults_at: Option<usize> = None; // the line of the header
    let mut entry_at: Option<usize> = None;
    let mut removed: Vec<usize> = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed.to_owned();
            if section == DEFAULTS && defaults_at.is_none() {
                defaults_at = Some(n);
            }
            continue;
        }
        let Some((key, _)) = trimmed.split_once('=') else {
            continue;
        };
        if key.trim() != mime || trimmed.starts_with('#') {
            continue;
        }
        if section == DEFAULTS && entry_at.is_none() {
            entry_at = Some(n);
        } else if section == REMOVED {
            removed.push(n);
        }
    }
    let ids_of = |line: &str| -> Vec<String> {
        line.split_once('=')
            .map(|(_, v)| v)
            .unwrap_or("")
            .split(';')
            .filter(|i| !i.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let join = |ids: &[String]| ids.iter().map(|i| format!("{i};")).collect::<String>();

    // Not removed any more: take the id out of the list that blocks it.
    for &n in removed.iter().rev() {
        let kept: Vec<String> = ids_of(&lines[n]).into_iter().filter(|i| i != id).collect();
        if kept.is_empty() {
            lines.remove(n);
            // The lines after it moved up.
            if let Some(e) = entry_at.as_mut().filter(|e| **e > n) {
                *e -= 1;
            }
            if let Some(d) = defaults_at.as_mut().filter(|d| **d > n) {
                *d -= 1;
            }
        } else {
            lines[n] = format!("{mime}={}", join(&kept));
        }
    }

    match (entry_at, defaults_at) {
        (Some(n), _) => {
            let mut ids = vec![id.to_owned()];
            ids.extend(ids_of(&lines[n]).into_iter().filter(|i| i != id));
            lines[n] = format!("{mime}={}", join(&ids));
        }
        (None, Some(d)) => lines.insert(d + 1, format!("{mime}={id};")),
        (None, None) => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(DEFAULTS.to_owned());
            lines.push(format!("{mime}={id};"));
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Makes `id` (a desktop file ID such as `tablion.desktop`) the program for `mime`, in the
/// `mimeapps.list` of the user. Returns the file that was written.
pub fn set_default(dirs: &Dirs, mime: &str, id: &str) -> io::Result<PathBuf> {
    let dir = dirs
        .config
        .first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no configuration folder"))?;
    let file = dir.join("mimeapps.list");
    let old = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    write_whole(&file, &with_default(&old, mime, id))?;
    Ok(file)
}

/// Writes a desktop entry as `<data home>/applications/<file_name>` (for example
/// `tablion.desktop`), unless the file already has exactly this text. Returns whether it
/// wrote.
pub fn install_entry(dirs: &Dirs, file_name: &str, text: &str) -> io::Result<bool> {
    let dir = dirs
        .data
        .first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no data folder"))?
        .join("applications");
    let file = dir.join(file_name);
    if fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    fs::create_dir_all(&dir)?;
    write_whole(&file, text)?;
    Ok(true)
}

/// A crash leaves the old file or the new one, not half of one.
fn write_whole(file: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut name = file.as_os_str().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(name);
    fs::write(&tmp, text)?;
    fs::rename(&tmp, file).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}
