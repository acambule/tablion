//! The type of a file: by name from `mime/globs2`, for directories `inode/directory`, and
//! otherwise by a look at the start of the content.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use crate::Dirs;

const SNIFF: usize = 512;

struct Glob {
    weight: u32,
    mime: String,
    pattern: String,
    case_sensitive: bool,
}

/// The names and parents of MIME types, read once from the database.
#[derive(Default)]
pub struct Database {
    globs: Vec<Glob>,
    /// Parent types by type (`text/x-rust` → `text/plain`).
    parents: HashMap<String, Vec<String>>,
    aliases: HashMap<String, String>,
}

impl Database {
    /// Reads `globs2`, `subclasses` and `aliases` of all data directories.
    pub fn load(dirs: &Dirs) -> Self {
        let mut db = Self::default();
        // Weaker directories first, so that a stronger one can only add.
        for data in dirs.data.iter().rev() {
            let mime = data.join("mime");
            if let Ok(text) = fs::read_to_string(mime.join("globs2")) {
                for line in text.lines().filter(|l| !l.starts_with('#')) {
                    let mut f = line.splitn(4, ':');
                    let (Some(w), Some(m), Some(p)) = (f.next(), f.next(), f.next()) else {
                        continue;
                    };
                    if p == "__NOGLOBS__" {
                        continue;
                    }
                    db.globs.push(Glob {
                        weight: w.parse().unwrap_or(50),
                        mime: m.to_owned(),
                        pattern: p.to_owned(),
                        case_sensitive: f.next().is_some_and(|x| x.contains("cs")),
                    });
                }
            }
            if let Ok(text) = fs::read_to_string(mime.join("subclasses")) {
                for line in text.lines().filter(|l| !l.starts_with('#')) {
                    let mut f = line.split_whitespace();
                    if let (Some(child), Some(parent)) = (f.next(), f.next()) {
                        db.parents
                            .entry(child.to_owned())
                            .or_default()
                            .push(parent.to_owned());
                    }
                }
            }
            if let Ok(text) = fs::read_to_string(mime.join("aliases")) {
                for line in text.lines().filter(|l| !l.starts_with('#')) {
                    let mut f = line.split_whitespace();
                    if let (Some(alias), Some(real)) = (f.next(), f.next()) {
                        db.aliases.insert(alias.to_owned(), real.to_owned());
                    }
                }
            }
        }
        db
    }

    /// The type that the name alone gives, if the database knows it.
    pub fn by_name(&self, name: &str) -> Option<&str> {
        let lower = name.to_lowercase();
        let mut best: Option<(&Glob, usize)> = None;
        for glob in &self.globs {
            let matched = if glob.case_sensitive {
                wildcard(&glob.pattern, name)
            } else {
                wildcard(&glob.pattern.to_lowercase(), &lower)
            };
            if !matched {
                continue;
            }
            let length = glob.pattern.chars().count();
            let better = match best {
                None => true,
                Some((b, l)) => (glob.weight, length) > (b.weight, l),
            };
            if better {
                best = Some((glob, length));
            }
        }
        best.map(|(g, _)| g.mime.as_str())
    }

    /// This type, then its parents, then (for text) `text/plain`, nearest first, without repeats.
    pub fn lineage(&self, mime: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut queue = vec![
            self.aliases
                .get(mime)
                .map_or(mime, String::as_str)
                .to_owned(),
        ];
        while let Some(next) = (!queue.is_empty()).then(|| queue.remove(0)) {
            if out.contains(&next) {
                continue;
            }
            if let Some(parents) = self.parents.get(&next) {
                queue.extend(parents.iter().cloned());
            }
            out.push(next);
        }
        if out.iter().any(|m| m.starts_with("text/")) && !out.iter().any(|m| m == "text/plain") {
            out.push("text/plain".to_owned());
        }
        if !out.iter().any(|m| m == "application/octet-stream") {
            out.push("application/octet-stream".to_owned());
        }
        out
    }
}

/// `*` and `?` as in a file name pattern; `[…]` is not used in the database.
fn wildcard(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        match p.get(pi) {
            Some('*') => {
                star = Some((pi, ti));
                pi += 1;
            }
            Some(c) if *c == '?' || Some(c) == t.get(ti) => {
                pi += 1;
                ti += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    pi = sp + 1;
                    ti = st + 1;
                    star = Some((sp, st + 1));
                }
                None => return false,
            },
        }
    }
    while p.get(pi) == Some(&'*') {
        pi += 1;
    }
    pi == p.len()
}

/// The type of the file or folder at `path`.
pub fn mime_type(db: &Database, path: &Path) -> String {
    let meta = fs::metadata(path);
    if meta.as_ref().is_ok_and(|m| m.is_dir()) {
        return "inode/directory".to_owned();
    }
    let name = path.file_name().map(|n| n.to_string_lossy());
    if let Some(mime) = name.as_deref().and_then(|n| db.by_name(n)) {
        return mime.to_owned();
    }
    sniff(path)
}

/// Without a name that tells: text if the start has no NUL byte and is UTF-8.
fn sniff(path: &Path) -> String {
    let mut buf = [0u8; SNIFF];
    let n = File::open(path)
        .and_then(|mut f| f.read(&mut buf))
        .unwrap_or(0);
    let head = buf.get(..n).unwrap_or(&[]);
    if head.is_empty() {
        return "application/x-zerosize".to_owned();
    }
    let text = !head.contains(&0)
        && match std::str::from_utf8(head) {
            Ok(_) => true,
            // A multi-byte character cut at the end is fine.
            Err(e) => e.error_len().is_none(),
        };
    if text {
        "text/plain".to_owned()
    } else {
        "application/octet-stream".to_owned()
    }
}
