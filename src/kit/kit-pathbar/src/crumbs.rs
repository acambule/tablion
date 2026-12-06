//! The pure part of a path bar: splitting a path into crumbs, deciding which of them fit.

use std::path::{Path, PathBuf};

/// One step of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    /// What is shown; the root is shown as `/`.
    pub label: String,
    /// The folder this crumb leads to.
    pub path: PathBuf,
}

/// The crumbs of an absolute path, from the root to the folder itself.
pub fn crumbs(path: &Path) -> Vec<Crumb> {
    let mut out = Vec::new();
    let mut so_far = PathBuf::new();
    for part in path.components() {
        so_far.push(part);
        let label = match part {
            std::path::Component::RootDir => "/".to_owned(),
            other => other.as_os_str().to_string_lossy().into_owned(),
        };
        out.push(Crumb {
            label,
            path: so_far.clone(),
        });
    }
    out
}

/// How many crumbs from the start do not fit and go into the overflow menu. The last crumb is
/// always shown; the others make room from the back, nearest to the end first.
///
/// `widths` are the widths of the crumbs including their separator, `menu` the width of the
/// overflow button, `available` the room for all.
pub fn hidden_count(widths: &[f32], menu: f32, available: f32) -> usize {
    let total: f32 = widths.iter().sum();
    if total <= available || widths.len() <= 1 {
        return 0;
    }
    let mut room = available - menu;
    let mut shown = 0;
    for w in widths.iter().rev() {
        if shown > 0 && *w > room {
            break;
        }
        room -= w;
        shown += 1;
    }
    widths.len() - shown
}

/// What is typed, split at the last slash: the folder to look into and what the name starts with.
/// `None` for text that is not an absolute path.
pub fn split_typed(text: &str) -> Option<(PathBuf, String)> {
    let text = text.trim();
    if !text.starts_with('/') {
        return None;
    }
    let cut = text.rfind('/')?;
    let (dir, rest) = text.split_at(cut + 1);
    Some((PathBuf::from(dir), rest.to_owned()))
}

/// The names that start with `prefix`, ignoring case, in the order given.
pub fn matching<'a>(names: impl Iterator<Item = &'a str>, prefix: &str) -> Vec<&'a str> {
    let prefix = prefix.to_lowercase();
    names
        .filter(|n| n.to_lowercase().starts_with(&prefix))
        .collect()
}

/// The longest start all names share, ignoring case, taken from the first name.
pub fn common_prefix(names: &[&str]) -> String {
    let Some(first) = names.first() else {
        return String::new();
    };
    let mut len = first.len();
    for n in &names[1..] {
        len = first
            .char_indices()
            .zip(n.chars())
            .take_while(|((_, a), b)| a.to_lowercase().eq(b.to_lowercase()))
            .map(|((i, a), _)| i + a.len_utf8())
            .last()
            .unwrap_or(0)
            .min(len);
    }
    first.get(..len).unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_split_into_crumbs_from_the_root() {
        let c = crumbs(Path::new("/home/ann/docs"));
        let labels: Vec<_> = c.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["/", "home", "ann", "docs"]);
        assert_eq!(c[2].path, Path::new("/home/ann"));
        assert_eq!(crumbs(Path::new("/"))[0].path, Path::new("/"));
        assert!(crumbs(Path::new("")).is_empty());
    }

    #[test]
    fn the_overflow_hides_from_the_front_and_keeps_the_last() {
        let w = [10.0, 40.0, 40.0, 40.0];
        assert_eq!(hidden_count(&w, 20.0, 200.0), 0);
        // 130 total, 100 available, 20 for the menu: 80 left, two crumbs fit.
        assert_eq!(hidden_count(&w, 20.0, 100.0), 2);
        // Almost nothing fits: the last crumb stays anyway.
        assert_eq!(hidden_count(&w, 20.0, 10.0), 3);
        assert_eq!(hidden_count(&[500.0], 20.0, 10.0), 0);
        assert_eq!(hidden_count(&[], 20.0, 10.0), 0);
    }

    #[test]
    fn typed_text_is_split_at_the_last_slash() {
        assert_eq!(
            split_typed("/home/an"),
            Some((PathBuf::from("/home/"), "an".to_owned()))
        );
        assert_eq!(
            split_typed(" /home/ann/ "),
            Some((PathBuf::from("/home/ann/"), String::new()))
        );
        assert_eq!(split_typed("/"), Some((PathBuf::from("/"), String::new())));
        assert_eq!(split_typed("home"), None);
        assert_eq!(split_typed(""), None);
    }

    #[test]
    fn names_are_matched_and_shortened_to_what_they_share() {
        let names = ["Docs", "documents", "pics"];
        let m = matching(names.iter().copied(), "do");
        assert_eq!(m, ["Docs", "documents"]);
        assert_eq!(common_prefix(&m), "Doc");
        assert_eq!(common_prefix(&["one"]), "one");
        assert_eq!(common_prefix(&["ab", "xy"]), "");
        assert_eq!(common_prefix(&[]), "");
        // Characters wider than one byte are not cut in the middle.
        assert_eq!(common_prefix(&["äb", "äc"]), "ä");
    }
}
