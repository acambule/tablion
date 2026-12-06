//! Keeping the crates in `kit/` in step with a central crate library: a copy of this template
//! where the crates are developed. Every crate has its own version; `kit.lock` in the project
//! notes what was copied, so that changes made in the project are noticed and not overwritten.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::{USAGE, copy, read, write};

/// Notes which version of each crate was copied (committed with the project).
pub const LOCK: &str = "kit.lock";
/// Where the library lies on this computer (not committed).
pub const PLACE: &str = ".kit-library";

/// A crate as it lies in a `kit/` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crate {
    pub version: String,
    /// Fingerprint of all files.
    pub hash: u64,
    /// Other crates of `kit/` it needs.
    pub needs: Vec<String>,
}

pub type Crates = BTreeMap<String, Crate>;

/// What was copied: name to version and fingerprint.
pub type Lock = BTreeMap<String, (String, u64)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Same,
    /// Only in the library; `add` copies it.
    Available,
    /// Only in the project.
    OnlyHere,
    /// The library has a higher version.
    Newer,
    /// The project has a higher version than the library.
    Older,
    /// The same version, but the library's files differ: someone forgot to raise it.
    ChangedWithoutVersion,
    /// The same version, changed in the project.
    ChangedHere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub here: Option<String>,
    pub library: Option<String>,
    pub state: State,
    /// The project's files are not the ones that were copied.
    pub modified: bool,
}

fn version_number(version: &str) -> Vec<u64> {
    version
        .split(['.', '-', '+'])
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// The version in `[package]` and the neighbor crates named by path.
fn manifest_facts(manifest: &str) -> (Option<String>, Vec<String>) {
    let mut section = "";
    let mut version = None;
    let mut needs = BTreeSet::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
            continue;
        }
        if section == "[package]"
            && let Some(rest) = line.strip_prefix("version")
            && rest.trim_start().starts_with('=')
        {
            version = rest.split('"').nth(1).map(str::to_owned);
        }
        if let Some((_, rest)) = line.split_once("path = \"../")
            && let Some((name, _)) = rest.split_once('"')
        {
            needs.insert(name.to_owned());
        }
    }
    (version, needs.into_iter().collect())
}

/// All files below `dir`, relative to `base`, in a fixed order.
fn files(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            files(base, &path, out)?;
        } else if let Ok(relative) = path.strip_prefix(base) {
            out.push(relative.to_owned());
        }
    }
    out.sort();
    Ok(())
}

/// FNV-1a over names and contents of all files.
fn fingerprint(dir: &Path) -> Result<u64, String> {
    let mut list = Vec::new();
    files(dir, dir, &mut list)?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut add = |bytes: &[u8]| {
        for b in bytes.len().to_le_bytes().iter().chain(bytes) {
            hash = (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for relative in list {
        add(relative.to_string_lossy().as_bytes());
        let path = dir.join(&relative);
        add(&std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    Ok(hash)
}

/// The crates in the `kit/` folder of a project or of the library.
pub fn scan(root: &Path) -> Result<Crates, String> {
    let kit = root.join("kit");
    let entries = std::fs::read_dir(&kit).map_err(|e| format!("{}: {e}", kit.display()))?;
    let mut out = Crates::new();
    for entry in entries {
        let dir = entry.map_err(|e| e.to_string())?.path();
        if !dir.join("Cargo.toml").is_file() {
            continue;
        }
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (version, needs) = manifest_facts(&read(&dir.join("Cargo.toml"))?);
        let version = version.ok_or(format!(
            "{name}: Cargo.toml has no version of its own in [package]"
        ))?;
        let hash = fingerprint(&dir)?;
        out.insert(
            name,
            Crate {
                version,
                hash,
                needs,
            },
        );
    }
    Ok(out)
}

pub fn read_lock(root: &Path) -> Lock {
    let text = std::fs::read_to_string(root.join(LOCK)).unwrap_or_default();
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let name = parts.next()?.to_owned();
            let version = parts.next()?.to_owned();
            let hash = u64::from_str_radix(parts.next()?, 16).ok()?;
            Some((name, (version, hash)))
        })
        .collect()
}

fn write_lock(root: &Path, lock: &Lock) -> Result<(), String> {
    let mut text = String::from(
        "# The crates in kit/ as they were copied from the crate library: name, version,\n# fingerprint. Written by `cargo xtask`; do not edit.\n",
    );
    for (name, (version, hash)) in lock {
        text.push_str(&format!("{name} {version} {hash:016x}\n"));
    }
    write(&root.join(LOCK), &text)
}

/// Notes the crates of a fresh copy.
pub fn note_all(root: &Path) -> Result<(), String> {
    let lock = scan(root)?
        .into_iter()
        .map(|(name, c)| (name, (c.version, c.hash)))
        .collect();
    write_lock(root, &lock)
}

pub fn compare(here: &Crates, library: &Crates, lock: &Lock) -> Vec<Row> {
    let names: BTreeSet<&String> = here.keys().chain(library.keys()).collect();
    names
        .into_iter()
        .map(|name| {
            let (mine, theirs) = (here.get(name), library.get(name));
            // Without a note it is unknown whether the files were changed: assume they were.
            let modified = mine.is_some_and(|c| lock.get(name).is_none_or(|(_, h)| *h != c.hash));
            let state = match (mine, theirs) {
                (None, _) => State::Available,
                (_, None) => State::OnlyHere,
                (Some(a), Some(b)) if a.hash == b.hash => State::Same,
                (Some(a), Some(b)) => {
                    match version_number(&b.version).cmp(&version_number(&a.version)) {
                        std::cmp::Ordering::Greater => State::Newer,
                        std::cmp::Ordering::Less => State::Older,
                        std::cmp::Ordering::Equal if modified => State::ChangedHere,
                        std::cmp::Ordering::Equal => State::ChangedWithoutVersion,
                    }
                }
            };
            Row {
                name: name.clone(),
                here: mine.map(|c| c.version.clone()),
                library: theirs.map(|c| c.version.clone()),
                state,
                modified: modified && state != State::Same,
            }
        })
        .collect()
}

fn table(rows: &[Row]) -> String {
    let mut out = format!("{:<20} {:<10} {:<10} state\n", "crate", "here", "library");
    for row in rows {
        let state = match row.state {
            State::Same => "up to date",
            State::Available => "not in this project (kit add)",
            State::OnlyHere => "only in this project (kit remove, if it is obsolete)",
            State::Newer => "newer version in the library",
            State::Older => "this project has a newer version",
            State::ChangedWithoutVersion => "differs although the version is the same",
            State::ChangedHere => "changed in this project",
        };
        let note = if row.modified && matches!(row.state, State::Newer | State::Older) {
            ", changed in this project"
        } else {
            ""
        };
        out.push_str(&format!(
            "{:<20} {:<10} {:<10} {state}{note}\n",
            row.name,
            row.here.as_deref().unwrap_or("-"),
            row.library.as_deref().unwrap_or("-"),
        ));
    }
    out
}

/// The named crates and everything of `kit/` they need.
fn with_needs(library: &Crates, names: &[String]) -> Result<BTreeSet<String>, String> {
    let mut out = BTreeSet::new();
    let mut open: Vec<String> = names.to_vec();
    while let Some(name) = open.pop() {
        let found = library
            .get(&name)
            .ok_or(format!("the library has no crate \"{name}\""))?;
        if out.insert(name) {
            open.extend(found.needs.iter().cloned());
        }
    }
    Ok(out)
}

/// Replaces the project's crate with the one of the library.
fn take(root: &Path, library: &Path, name: &str) -> Result<(), String> {
    let target = root.join("kit").join(name);
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    copy(&library.join("kit").join(name), &target)
}

fn copy_crates(root: &Path, library: &Path, names: &BTreeSet<String>) -> Result<String, String> {
    let source = scan(library)?;
    let mut lock = read_lock(root);
    let mut done = String::new();
    for name in names {
        take(root, library, name)?;
        let c = &source[name];
        lock.insert(name.clone(), (c.version.clone(), c.hash));
        done.push_str(&format!("copied {name} {}\n", c.version));
    }
    write_lock(root, &lock)?;
    Ok(done)
}

/// Copies crates the project does not have yet, with what they need.
fn add(root: &Path, library: &Path, names: &[String]) -> Result<String, String> {
    if names.is_empty() {
        return Err(format!("name the crates to add\n{USAGE}"));
    }
    let (here, theirs) = (scan(root)?, scan(library)?);
    let wanted = with_needs(&theirs, names)?;
    let missing: BTreeSet<String> = wanted
        .iter()
        .filter(|n| !here.contains_key(*n))
        .cloned()
        .collect();
    let mut out = copy_crates(root, library, &missing)?;
    for row in compare(&scan(root)?, &theirs, &read_lock(root)) {
        if wanted.contains(&row.name) && row.state != State::Same {
            out.push_str(&format!(
                "note: {} differs from the library; if it does not build, run `cargo xtask kit update {}`\n",
                row.name, row.name
            ));
        }
    }
    if missing.is_empty() {
        out.push_str("nothing to add\n");
    } else {
        out.push_str("Add the crate to app/Cargo.toml to use it.\n");
    }
    Ok(out)
}

/// Brings crates up to the state of the library. Without names: all that the library has in a
/// newer or different state. Changes made in the project are only overwritten with `force`.
fn update(root: &Path, library: &Path, names: &[String], force: bool) -> Result<String, String> {
    let (here, theirs) = (scan(root)?, scan(library)?);
    let rows = compare(&here, &theirs, &read_lock(root));
    let row = |name: &str| rows.iter().find(|r| r.name == name);
    let protected = |r: &Row| r.modified || r.state == State::Older;
    let mut skipped = String::new();
    let selected: Vec<String> = if names.is_empty() {
        rows.iter()
            .filter(|r| r.here.is_some() && r.library.is_some() && r.state != State::Same)
            .filter(|r| {
                let skip = protected(r) && !force;
                if skip {
                    skipped.push_str(&format!(
                        "skipped {}: changed or newer in this project (see status, or use --force)\n",
                        r.name
                    ));
                }
                !skip
            })
            .map(|r| r.name.clone())
            .collect()
    } else {
        names.to_vec()
    };
    let wanted: BTreeSet<String> = with_needs(&theirs, &selected)?
        .into_iter()
        .filter(|n| row(n).is_some_and(|r| r.state != State::Same))
        .collect();
    let blocked: Vec<&str> = wanted
        .iter()
        .filter(|n| row(n).is_some_and(|r| r.here.is_some() && protected(r)))
        .map(String::as_str)
        .collect();
    if !blocked.is_empty() && !force {
        return Err(format!(
            "{skipped}nothing was copied: {} changed or newer in this project. Move the changes into the library, or use --force to overwrite them.",
            blocked.join(", ")
        ));
    }
    let mut out = copy_crates(root, library, &wanted)?;
    out.push_str(&skipped);
    if wanted.is_empty() {
        out.push_str("nothing to update\n");
    } else {
        out.push_str("Now run `cargo test --workspace`.\n");
    }
    Ok(out)
}

/// Takes crates out of the project that it no longer wants, for example one that the library
/// has renamed. Only a crate that was copied from the library and was not changed since goes,
/// and only if no other crate and no manifest of the project still uses it.
fn remove(root: &Path, names: &[String], force: bool) -> Result<String, String> {
    if names.is_empty() {
        return Err(format!("name the crates to remove\n{USAGE}"));
    }
    if !root.join(LOCK).is_file() {
        return Err(format!(
            "{LOCK} is missing: this is not a project made from the crate library"
        ));
    }
    let (here, mut lock) = (scan(root)?, read_lock(root));
    let gone: BTreeSet<&String> = names.iter().collect();
    let mut problems = Vec::new();
    for name in &gone {
        let Some(found) = here.get(*name) else {
            problems.push(format!("{name}: no such crate in kit/"));
            continue;
        };
        if !force && lock.get(*name).is_none_or(|(_, hash)| *hash != found.hash) {
            problems.push(format!(
                "{name}: changed in this project, or not copied from the library (use --force)"
            ));
        }
        for (other, c) in &here {
            if !gone.contains(other) && c.needs.contains(name) {
                problems.push(format!("{name}: {other} needs it"));
            }
        }
        for manifest in ["app/Cargo.toml", "xtask/Cargo.toml"] {
            let text = std::fs::read_to_string(root.join(manifest)).unwrap_or_default();
            if text.contains(&format!("kit/{name}\"")) {
                problems.push(format!("{name}: {manifest} uses it"));
            }
        }
    }
    if !problems.is_empty() {
        return Err(format!("nothing was removed:\n{}", problems.join("\n")));
    }
    let mut out = String::new();
    for name in gone {
        let dir = root.join("kit").join(name);
        std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        lock.remove(name);
        out.push_str(&format!("removed {name}\n"));
    }
    write_lock(root, &lock)?;
    Ok(out)
}

/// Where the library lies: the argument, else `KIT_LIBRARY`, else what was noted.
fn locate(root: &Path, given: Option<String>) -> Result<PathBuf, String> {
    let noted = || {
        let text = std::fs::read_to_string(root.join(PLACE)).ok()?;
        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
    };
    let from_argument = given.is_some();
    let place = given
        .or_else(|| std::env::var("KIT_LIBRARY").ok().filter(|v| !v.is_empty()))
        .or_else(noted)
        .ok_or("where is the crate library? Give --library <folder> (it is remembered)")?;
    let place = std::path::absolute(&place).map_err(|e| e.to_string())?;
    if !place.join("kit").is_dir() {
        return Err(format!(
            "{} is no crate library: it has no folder kit/",
            place.display()
        ));
    }
    let same = |a: &Path, b: &Path| a.canonicalize().ok() == b.canonicalize().ok();
    if same(&place, root) {
        return Err("this project is the library itself".into());
    }
    if from_argument {
        remember(root, &place)?;
    }
    Ok(place)
}

pub fn remember(root: &Path, library: &Path) -> Result<(), String> {
    write(&root.join(PLACE), &format!("{}\n", library.display()))
}

/// `cargo xtask kit status|add|update|remove`.
pub fn run(root: &Path, args: &[String]) -> Result<String, String> {
    let mut library = None;
    let mut force = false;
    let mut words = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--library" => library = Some(rest.next().ok_or(USAGE)?.clone()),
            "--force" => force = true,
            flag if flag.starts_with('-') => {
                return Err(format!("unknown argument {flag}\n{USAGE}"));
            }
            // A crate name is a single folder name.
            word if word.contains(['/', '\\', '.']) => {
                return Err(format!("\"{word}\" is no crate name"));
            }
            word => words.push(word.to_owned()),
        }
    }
    let Some((action, names)) = words.split_first() else {
        return Err(USAGE.to_owned());
    };
    // Removing needs no library: it only looks at the project.
    if action == "remove" {
        return remove(root, names, force);
    }
    let library = locate(root, library)?;
    match action.as_str() {
        "status" => Ok(format!(
            "library: {}\n\n{}",
            library.display(),
            table(&compare(&scan(root)?, &scan(&library)?, &read_lock(root)))
        )),
        "add" => add(root, &library, names),
        "update" => update(root, &library, names, force),
        _ => Err(USAGE.to_owned()),
    }
}

#[cfg(test)]
mod tests;
