//! `cargo xtask sweep [--dry-run]`: removes outdated build output from `dist/`.
//!
//! Cargo never deletes the output of earlier builds. Every change of features, dependencies or
//! toolchain adds a new set of files with a new hash, so `dist/` grows without bound. This task
//! keeps, per crate and kind (library or executable), only the newest variant and removes the
//! rest, together with its fingerprint folders; of the incremental caches the newest few stay. Debug information stays
//! untouched; only what no build would use any more goes away.
//!
//! What was removed is rebuilt on demand. Switching between two variants that differ in
//! features (for example `--features explorer,terminal`) rebuilds the one that is not newest.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Entries of one build variant: everything cargo wrote under the same hash.
#[derive(Default)]
struct Variant {
    paths: Vec<PathBuf>,
    newest: Option<SystemTime>,
}

impl Variant {
    fn add(&mut self, path: PathBuf) {
        let modified = fs::metadata(&path).and_then(|m| m.modified()).ok();
        self.newest = self.newest.max(modified);
        self.paths.push(path);
    }
}

pub fn run(root: &Path, args: &[String]) -> Result<String, String> {
    let mut dry = false;
    for arg in args {
        match arg.as_str() {
            "--dry-run" => dry = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if !dry && let Some(subcommand) = busy() {
        return Ok(format!(
            "Skipped: `cargo {subcommand}` is running. Run `cargo xtask sweep` again later."
        ));
    }
    sweep(root, dry)
}

/// Removes (or, with `dry`, only counts) the outdated entries below `root/dist`.
fn sweep(root: &Path, dry: bool) -> Result<String, String> {
    let dist = root.join("dist");
    if !dist.is_dir() {
        return Ok("Nothing to do: there is no dist/ folder.".into());
    }
    let mut freed = 0;
    let mut seen = HashSet::new();
    let mut removed = 0;
    for profile in profiles(&dist) {
        let (mut stale, hashes) = stale_in_deps(&profile.join("deps"));
        stale.extend(stale_fingerprints(&profile.join(".fingerprint"), &hashes));
        stale.extend(stale_incremental(&profile.join("incremental")));
        for path in stale {
            freed += size(&path, &mut seen);
            removed += 1;
            if !dry {
                remove(&path)?;
            }
        }
    }
    let verb = if dry { "Would remove" } else { "Removed" };
    Ok(format!(
        "{verb} {removed} outdated entries, {} freed.",
        human(freed)
    ))
}

/// The subcommand of a running `cargo` that builds into `dist/`, if there is one. `check` and
/// `clippy` (rust-analyzer starts them on its own) and the `cargo run` that started this very
/// task do not count: at worst they build a little again. Without `/proc` nothing is detected.
fn busy() -> Option<String> {
    let mut own = HashSet::new();
    let mut pid = std::process::id();
    while pid > 1 && own.insert(pid) {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The name in the second field may contain spaces; the parent follows the last ")".
        let rest = stat.rsplit_once(')')?.1;
        pid = rest.split_whitespace().nth(1)?.parse().ok()?;
    }
    for path in read_dir(Path::new("/proc")) {
        let Some(other) = path
            .file_name()
            .and_then(|f| f.to_str()?.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(line) = fs::read(path.join("cmdline")) else {
            continue;
        };
        let mut words = line
            .split(|b| *b == 0)
            .map(|w| String::from_utf8_lossy(w).into_owned());
        let program = words.next().unwrap_or_default();
        let program = program.rsplit('/').next().unwrap_or_default().to_owned();
        let subcommand = words.next().unwrap_or_default();
        let builds = ["build", "test", "run", "bench", "doc", "install", "nextest"];
        if program == "cargo" && builds.contains(&subcommand.as_str()) && !own.contains(&other) {
            return Some(subcommand);
        }
    }
    None
}

/// `dist/debug`, `dist/release` and the same below a target triple.
fn profiles(dist: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in read_dir(dist) {
        if entry.join("deps").is_dir() {
            found.push(entry);
        } else {
            found.extend(
                read_dir(&entry)
                    .into_iter()
                    .filter(|p| p.join("deps").is_dir()),
            );
        }
    }
    found
}

/// `libfoo-<hash>.rlib`, `foo-<hash>`, `foo-<hash>.d` … split into the key (kind and crate
/// name) and the hash. Anything else is left alone.
fn split(file: &str) -> Option<(String, &str)> {
    let stem = file.split('.').next()?;
    let (name, hash) = stem.rsplit_once('-')?;
    if hash.len() != 16 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    // A library has the prefix `lib` and an extension; an executable has neither.
    let library = name.starts_with("lib") && file.contains('.');
    Some((
        format!("{}:{name}", if library { "lib" } else { "bin" }),
        hash,
    ))
}

/// The outdated files in `deps/` and the hashes they carry.
fn stale_in_deps(deps: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let mut groups: HashMap<String, HashMap<String, Variant>> = HashMap::new();
    for path in read_dir(deps) {
        let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
            continue;
        };
        if let Some((key, hash)) = split(file) {
            groups
                .entry(key)
                .or_default()
                .entry(hash.to_owned())
                .or_default()
                .add(path);
        }
    }
    let mut paths = Vec::new();
    let mut hashes = Vec::new();
    for variants in groups.into_values() {
        for (hash, variant) in all_but_newest(variants) {
            hashes.push(hash);
            paths.extend(variant.paths);
        }
    }
    (paths, hashes)
}

/// Fingerprint folders (`<crate>-<hash>`) of the variants removed from `deps/`.
fn stale_fingerprints(folder: &Path, hashes: &[String]) -> Vec<PathBuf> {
    read_dir(folder)
        .into_iter()
        .filter(|path| {
            let name = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
            name.rsplit_once('-')
                .is_some_and(|(_, hash)| hashes.iter().any(|h| h == hash))
        })
        .collect()
}

/// Incremental folders (`<crate>-<hash>`) use another hash than `deps/`. A crate has a few of
/// them at the same time (library, tests, check), so the newest ones stay.
fn stale_incremental(folder: &Path) -> Vec<PathBuf> {
    const KEEP: usize = 3;
    let mut groups: HashMap<String, Vec<Variant>> = HashMap::new();
    for path in read_dir(folder) {
        let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
            continue;
        };
        if let Some((name, _)) = file.rsplit_once('-') {
            let mut variant = Variant::default();
            variant.add(path.clone());
            groups.entry(name.to_owned()).or_default().push(variant);
        }
    }
    let mut stale = Vec::new();
    for mut variants in groups.into_values() {
        variants.sort_by_key(|v| std::cmp::Reverse(v.newest));
        stale.extend(variants.into_iter().skip(KEEP).flat_map(|v| v.paths));
    }
    stale
}

/// Every variant except the one that was touched last.
fn all_but_newest(variants: HashMap<String, Variant>) -> Vec<(String, Variant)> {
    let Some(keep) = variants
        .iter()
        .max_by_key(|(hash, v)| (v.newest, (*hash).clone()))
        .map(|(hash, _)| hash.clone())
    else {
        return Vec::new();
    };
    variants
        .into_iter()
        .filter(|(hash, _)| *hash != keep)
        .collect()
}

fn read_dir(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// Bytes below `path`. Hard links (cargo uses them a lot) count once.
fn size(path: &Path, seen: &mut HashSet<(u64, u64)>) -> u64 {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => read_dir(path).iter().map(|p| size(p, seen)).sum(),
        Ok(meta) if seen.insert((meta.dev(), meta.ino())) => meta.blocks() * 512,
        _ => 0,
    }
}

fn remove(path: &Path) -> Result<(), String> {
    let result = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    result.map_err(|e| format!("cannot remove {}: {e}", path.display()))
}

fn human(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-sweep-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn touch(path: &Path, age: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
        let time = SystemTime::now() - Duration::from_secs(age);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    #[test]
    fn only_the_newest_variant_of_each_kind_stays() {
        let root = temp("keep");
        let deps = root.join("dist/debug/deps");
        // Library: old and new variant.
        touch(&deps.join("libkit_a-aaaaaaaaaaaaaaaa.rlib"), 1000);
        touch(&deps.join("libkit_a-aaaaaaaaaaaaaaaa.rmeta"), 1000);
        touch(&deps.join("libkit_a-bbbbbbbbbbbbbbbb.rlib"), 10);
        // Test executable: old and new variant, independent of the library.
        touch(&deps.join("kit_a-cccccccccccccccc"), 2000);
        touch(&deps.join("kit_a-cccccccccccccccc.d"), 2000);
        touch(&deps.join("kit_a-dddddddddddddddd"), 20);
        touch(
            &root.join("dist/debug/.fingerprint/kit_a-aaaaaaaaaaaaaaaa/x"),
            1000,
        );
        touch(
            &root.join("dist/debug/.fingerprint/kit_a-bbbbbbbbbbbbbbbb/x"),
            10,
        );

        let message = sweep(&root, false).unwrap();

        assert!(message.starts_with("Removed 5 "), "{message}");
        assert!(deps.join("libkit_a-bbbbbbbbbbbbbbbb.rlib").exists());
        assert!(deps.join("kit_a-dddddddddddddddd").exists());
        assert!(!deps.join("libkit_a-aaaaaaaaaaaaaaaa.rlib").exists());
        assert!(!deps.join("libkit_a-aaaaaaaaaaaaaaaa.rmeta").exists());
        assert!(!deps.join("kit_a-cccccccccccccccc").exists());
        assert!(!deps.join("kit_a-cccccccccccccccc.d").exists());
        assert!(
            root.join("dist/debug/.fingerprint/kit_a-bbbbbbbbbbbbbbbb")
                .exists()
        );
        assert!(
            !root
                .join("dist/debug/.fingerprint/kit_a-aaaaaaaaaaaaaaaa")
                .exists()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_dry_run_removes_nothing() {
        let root = temp("dry");
        let deps = root.join("dist/debug/deps");
        touch(&deps.join("kit_a-aaaaaaaaaaaaaaaa"), 1000);
        touch(&deps.join("kit_a-bbbbbbbbbbbbbbbb"), 10);

        let message = sweep(&root, true).unwrap();

        assert!(message.starts_with("Would remove 1 "), "{message}");
        assert!(deps.join("kit_a-aaaaaaaaaaaaaaaa").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
