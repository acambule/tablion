//! Searching names below a folder. No window: the walk reports what it finds in batches and
//! looks at a cancel flag for every entry (rule R10).
//!
//! Links are entries of their own and are never followed (rule R7), so a link that points to a
//! parent folder cannot make the walk run in circles. A folder that cannot be read is counted
//! and named in the [`Summary`]: a search is not complete without it (rule R9).

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The most hits one search reports; a search that finds more says so and stops.
pub const MAX_HITS: usize = 100_000;

/// The most unreadable folders that are named; the rest is only counted.
const MAX_NAMED_ERRORS: usize = 20;

/// How many hits are held back before a batch is reported.
const BATCH: usize = 200;

/// How long hits are held back at most.
const BATCH_WAIT: Duration = Duration::from_millis(120);

/// Pseudo file systems that nobody searches by name when the search starts at `/`.
const SKIPPED_BELOW_ROOT: &[&str] = &["proc", "sys", "dev", "run"];

/// What is searched for, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub root: PathBuf,
    /// A part of the name, or a pattern with `*` and `?` that has to fit the whole name. Upper
    /// and lower case do not matter.
    pub text: String,
    /// Look into hidden folders and report hidden entries.
    pub hidden: bool,
}

/// One entry that fits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    pub is_dir: bool,
}

/// How a search ended when it was not cancelled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    /// Entries looked at.
    pub visited: u64,
    /// Folders that could not be read (the first ones, with the reason).
    pub unreadable: Vec<(PathBuf, String)>,
    /// How many folders could not be read in all.
    pub unreadable_count: u64,
    /// There were more hits than [`MAX_HITS`].
    pub limited: bool,
}

/// The search was cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

/// Decides whether a name fits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matcher {
    pattern: Vec<char>,
    glob: bool,
}

impl Matcher {
    /// `None` for a text without letters (nothing to search for).
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        Some(Self {
            glob: text.contains(['*', '?']),
            pattern: fold(text),
        })
    }

    pub fn is_match(&self, name: &str) -> bool {
        let name = fold(name);
        if self.glob {
            glob(&self.pattern, &name)
        } else {
            contains(&name, &self.pattern)
        }
    }
}

fn fold(text: &str) -> Vec<char> {
    text.chars().flat_map(char::to_lowercase).collect()
}

fn contains(name: &[char], part: &[char]) -> bool {
    part.is_empty() || name.windows(part.len()).any(|w| w == part)
}

/// `*` fits any run of characters (also none), `?` fits one. The whole name has to fit.
fn glob(pattern: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0, 0);
    // Where the last `*` was and how much of the name it has taken so far.
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
            }
            Some(c) if *c == '?' || Some(c) == name.get(n) => {
                p += 1;
                n += 1;
            }
            _ => match star {
                Some((sp, sn)) => {
                    p = sp + 1;
                    n = sn + 1;
                    star = Some((sp, sn + 1));
                }
                None => return false,
            },
        }
    }
    pattern
        .get(p..)
        .is_some_and(|rest| rest.iter().all(|c| *c == '*'))
}

/// Walks the folder of `query` depth first, entries sorted by name within a folder, and hands
/// the hits to `emit` in batches. `cancelled` is asked for every entry.
pub fn run(
    query: &Query,
    cancelled: &dyn Fn() -> bool,
    emit: &mut dyn FnMut(Vec<Hit>),
) -> Result<Summary, Cancelled> {
    let mut summary = Summary::default();
    let Some(matcher) = Matcher::new(&query.text) else {
        return Ok(summary);
    };
    let at_root = query.root == std::path::Path::new("/");
    let mut pending: Vec<Hit> = Vec::new();
    let mut last_emit = Instant::now();
    let mut total = 0usize;
    let mut stack = vec![query.root.clone()];
    while let Some(folder) = stack.pop() {
        if cancelled() {
            return Err(Cancelled);
        }
        let read = match std::fs::read_dir(&folder) {
            Ok(read) => read,
            Err(error) => {
                note_unreadable(&mut summary, folder, &error);
                continue;
            }
        };
        let mut found: Vec<(OsString, bool)> = Vec::new();
        for item in read {
            match item {
                Ok(item) => {
                    let is_dir = item.file_type().is_ok_and(|t| t.is_dir());
                    found.push((item.file_name(), is_dir));
                }
                Err(error) => note_unreadable(&mut summary, folder.clone(), &error),
            }
        }
        found.sort();
        let mut below = Vec::new();
        for (name, is_dir) in found {
            if cancelled() {
                return Err(Cancelled);
            }
            let text = name.to_string_lossy();
            if !query.hidden && text.starts_with('.') {
                continue;
            }
            summary.visited += 1;
            let path = folder.join(&name);
            if matcher.is_match(&text) {
                if total >= MAX_HITS {
                    summary.limited = true;
                    flush(&mut pending, emit);
                    return Ok(summary);
                }
                total += 1;
                pending.push(Hit {
                    path: path.clone(),
                    is_dir,
                });
                if pending.len() >= BATCH || last_emit.elapsed() >= BATCH_WAIT {
                    flush(&mut pending, emit);
                    last_emit = Instant::now();
                }
            }
            let skipped =
                at_root && folder == query.root && SKIPPED_BELOW_ROOT.iter().any(|s| name == *s);
            if is_dir && !skipped {
                below.push(path);
            }
        }
        // The first folder of the list is searched first.
        stack.extend(below.into_iter().rev());
    }
    flush(&mut pending, emit);
    Ok(summary)
}

fn flush(pending: &mut Vec<Hit>, emit: &mut dyn FnMut(Vec<Hit>)) {
    if !pending.is_empty() {
        emit(std::mem::take(pending));
    }
}

fn note_unreadable(summary: &mut Summary, folder: PathBuf, error: &std::io::Error) {
    summary.unreadable_count += 1;
    if summary.unreadable.len() < MAX_NAMED_ERRORS {
        summary.unreadable.push((folder, error.to_string()));
    }
}
