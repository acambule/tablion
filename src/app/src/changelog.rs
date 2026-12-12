//! Reads the change log that is built into the program (`CHANGELOG.md` and `CHANGELOG.en.md`):
//! a `##` line starts a version, a `###` line a part of it, a `-` line is a change.

use kit_app::kit_i18n::{Language, language};

const GERMAN: &str = include_str!("../../../CHANGELOG.md");
const ENGLISH: &str = include_str!("../../../CHANGELOG.en.md");

#[derive(Debug, PartialEq, Eq)]
pub enum Line<'a> {
    Heading(&'a str),
    Change(&'a str),
    Text(&'a str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Version<'a> {
    /// The number, and the date if it is released.
    pub title: &'a str,
    pub lines: Vec<Line<'a>>,
}

/// The versions in the language of the interface, the newest first.
pub fn versions() -> Vec<Version<'static>> {
    parse(match language() {
        Language::De => GERMAN,
        Language::En => ENGLISH,
    })
}

/// What stands before the first version is for the reader of the file.
fn parse(text: &str) -> Vec<Version<'_>> {
    let mut versions: Vec<Version<'_>> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(title) = line.strip_prefix("## ") {
            versions.push(Version {
                title,
                lines: Vec::new(),
            });
        } else if let Some(version) = versions.last_mut() {
            version
                .lines
                .push(if let Some(t) = line.strip_prefix("### ") {
                    Line::Heading(t)
                } else if let Some(t) = line.strip_prefix("- ") {
                    Line::Change(t)
                } else {
                    Line::Text(line)
                });
        }
    }
    versions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(text: &str) -> Vec<&str> {
        parse(text)
            .iter()
            .filter_map(|v| v.title.split(' ').next())
            .collect()
    }

    #[test]
    fn a_change_log_is_read_version_by_version() {
        let all =
            parse("# Title\nfor readers\n\n## 2.0\n\n### Part\n\n- one\ntext\n## 1.0\n- two\n");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].title, "2.0");
        assert_eq!(
            all[0].lines,
            [
                Line::Heading("Part"),
                Line::Change("one"),
                Line::Text("text")
            ]
        );
        assert_eq!(all[1].lines, [Line::Change("two")]);
    }

    /// A new version needs its section in both languages.
    #[test]
    fn both_change_logs_begin_with_the_version_of_the_program() {
        assert_eq!(numbers(GERMAN), numbers(ENGLISH));
        assert_eq!(numbers(GERMAN).first(), Some(&env!("CARGO_PKG_VERSION")));
        for version in parse(GERMAN).iter().chain(&parse(ENGLISH)) {
            assert!(!version.lines.is_empty(), "{}", version.title);
        }
    }
}
