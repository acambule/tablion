//! Sorting as a file manager does: case does not matter, numbers count by their value
//! ("a2" before "a10").

use std::cmp::Ordering;

use crate::entry::Entry;

/// Compares two names "naturally".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let na = take_number(&mut x);
                let nb = take_number(&mut y);
                // By value first, then by length (leading zeros).
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
                let ord = na.len().cmp(&nb.len());
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(c), Some(d)) => {
                let (lc, ld) = (fold(c), fold(d));
                if lc != ld {
                    return lc.cmp(&ld);
                }
                x.next();
                y.next();
            }
        }
    }
}

/// What a listing is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SortKey {
    #[default]
    Name,
    Size,
    /// The extension, then the name.
    Kind,
    Modified,
    /// Where an entry of the trash came from.
    Original,
    /// When an entry was put in the trash.
    Deleted,
}

/// How a listing is sorted. Folders always come first; `descending` turns each group around.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

impl Sort {
    /// Clicking a column: the same key turns the order around, another key starts ascending.
    pub fn toggled(self, key: SortKey) -> Self {
        if self.key == key {
            Self {
                key,
                descending: !self.descending,
            }
        } else {
            Self {
                key,
                descending: false,
            }
        }
    }
}

/// Folders first, then everything else, each group sorted as `sort` says. Equal entries keep the
/// natural order of their names, so the result does not jump around.
pub fn sort_entries_by(entries: &mut [Entry], sort: Sort) {
    entries.sort_by(|a, b| {
        let by_name = || natural_cmp(&a.label, &b.label).then_with(|| a.name.cmp(&b.name));
        let main = match sort.key {
            SortKey::Name => by_name(),
            SortKey::Size => a.size.cmp(&b.size).then_with(by_name),
            SortKey::Kind => a
                .extension()
                .map(str::to_lowercase)
                .cmp(&b.extension().map(str::to_lowercase))
                .then_with(by_name),
            SortKey::Modified => a.modified.cmp(&b.modified).then_with(by_name),
            SortKey::Original => {
                let origin = |e: &Entry| e.trash.as_ref().and_then(|t| t.original.clone());
                origin(a).cmp(&origin(b)).then_with(by_name)
            }
            SortKey::Deleted => {
                let when = |e: &Entry| e.trash.as_ref().and_then(|t| t.deleted);
                when(a).cmp(&when(b)).then_with(by_name)
            }
        };
        let main = if sort.descending {
            main.reverse()
        } else {
            main
        };
        b.is_dir().cmp(&a.is_dir()).then(main)
    });
}

/// Folders first, then by name.
pub fn sort_entries(entries: &mut [Entry]) {
    sort_entries_by(entries, Sort::default());
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut v: Vec<&str>) -> Vec<&str> {
        v.sort_by(|a, b| natural_cmp(a, b));
        v
    }

    #[test]
    fn case_is_ignored() {
        assert_eq!(sorted(vec!["b", "A", "a", "B"]), ["A", "a", "B", "b"]);
        assert_eq!(natural_cmp("Äpfel", "äpfel"), "Äpfel".cmp("äpfel"));
    }

    #[test]
    fn numbers_compare_by_value() {
        assert_eq!(
            sorted(vec!["a10", "a2", "a1", "a20"]),
            ["a1", "a2", "a10", "a20"]
        );
        assert_eq!(sorted(vec!["x007", "x7", "x08"]), ["x7", "x007", "x08"]);
        assert_eq!(
            sorted(vec!["file10.txt", "file9.txt"]),
            ["file9.txt", "file10.txt"]
        );
    }

    #[test]
    fn prefixes_come_first_and_equal_names_are_equal() {
        assert_eq!(sorted(vec!["ab", "a"]), ["a", "ab"]);
        assert_eq!(natural_cmp("abc", "abc"), Ordering::Equal);
        assert_eq!(natural_cmp("", "a"), Ordering::Less);
    }

    #[test]
    fn it_is_a_total_order_on_samples() {
        let names = [
            "a", "A", "a1", "a01", "a10", "b", "B2", "b02", "", "1", "01", "10", "ä", "Z",
        ];
        for a in names {
            assert_eq!(natural_cmp(a, a), Ordering::Equal);
            for b in names {
                assert_eq!(natural_cmp(a, b), natural_cmp(b, a).reverse(), "{a} {b}");
                for c in names {
                    if natural_cmp(a, b) != Ordering::Greater
                        && natural_cmp(b, c) != Ordering::Greater
                    {
                        assert_ne!(natural_cmp(a, c), Ordering::Greater, "{a} {b} {c}");
                    }
                }
            }
        }
    }
}
