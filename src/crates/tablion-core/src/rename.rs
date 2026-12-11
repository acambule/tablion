//! Names for renaming many files at once. No window and no file access: the rule, the names as
//! they are now and the names that exist in the folder go in, a plan with the new names and what
//! is wrong with them comes out. The files are changed by the operations engine, not here.
//!
//! Two kinds of rule:
//!
//! * **Pattern** (`Rechnung`, `{stem}_{0n}{ext}`): `{name}` is the whole name, `{stem}` the name
//!   without the ending, `{ext}` the ending with its dot, `{n}` the running number and `{0n}`,
//!   `{00n}` … the number padded with zeros. Text without any `{` is a base name: `Text.ext` for
//!   the first file, `Text 2.ext`, `Text 3.ext` … for the others. `{{` and `}}` are braces.
//! * **Regex** (`(.*) (\d{2}) (\d{4}) => {g1} {g3} {g2} {month_name_de:g2}{ext}`): the part
//!   before `=>` has to fit the whole stem, the part after it is the new name, in which `{g1}`
//!   … are the groups of the match, and `{month_name_de:g2}` turns `07` into `Juli`. The syntax
//!   of the regex is the one of the `regex` crate (no look-around, no back references).

use std::collections::{HashMap, HashSet};

use regex::Regex;

/// What is wrong with a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The rule cannot be read: unknown or unclosed `{…}`.
    BadRule,
    /// The regex rule is not `pattern => name`, or the pattern is no regex.
    BadRegex,
    /// The name does not fit the regex.
    NoMatch,
    /// `{month_name_de:gN}` found no month in the group.
    UnknownMonth,
    /// The new name would be empty.
    Empty,
    /// The new name has a `/` or is `.` or `..`.
    NotAName,
    /// Another file of the job gets the same name.
    Duplicate,
    /// A file that is not part of the job has this name.
    Exists,
}

/// One file of the plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub old: String,
    pub new: String,
    pub problem: Option<Problem>,
}

impl Row {
    pub fn changes(&self) -> bool {
        self.old != self.new
    }
}

/// The names of a whole job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub rows: Vec<Row>,
}

impl Plan {
    /// The first problem of any row.
    pub fn problem(&self) -> Option<Problem> {
        self.rows.iter().find_map(|r| r.problem)
    }

    /// How many files get another name.
    pub fn changes(&self) -> usize {
        self.rows.iter().filter(|r| r.changes()).count()
    }

    /// Whether the job may start: no problem anywhere, and something to do.
    pub fn can_apply(&self) -> bool {
        self.problem().is_none() && self.changes() > 0
    }
}

const MONTHS_DE: [&str; 12] = [
    "Januar",
    "Februar",
    "Maerz",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

/// The name split like the usual rule: the ending is what follows the last dot, unless the dot is
/// the first or the last character.
pub fn split_name(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name.split_at(i),
        _ => (name, ""),
    }
}

/// A rule that has been read.
enum Rule {
    /// The text of the pattern rule.
    Pattern(String),
    Regex {
        re: Regex,
        replacement: String,
    },
}

impl Rule {
    fn parse(text: &str, regex: bool) -> Result<Self, Problem> {
        let text = text.trim();
        if !regex {
            return Ok(Self::Pattern(text.to_owned()));
        }
        let (pattern, replacement) = text.split_once("=>").ok_or(Problem::BadRegex)?;
        let (pattern, replacement) = (pattern.trim(), replacement.trim());
        if pattern.is_empty() || replacement.is_empty() {
            return Err(Problem::BadRegex);
        }
        // The pattern has to fit the whole stem.
        let re = Regex::new(&format!("^(?:{pattern})$")).map_err(|_| Problem::BadRegex)?;
        Ok(Self::Regex {
            re,
            replacement: replacement.to_owned(),
        })
    }

    fn render(&self, name: &str, number: usize) -> Result<String, Problem> {
        let (stem, ext) = split_name(name);
        let new = match self {
            Self::Pattern(text) if text.is_empty() => return Ok(name.to_owned()),
            Self::Pattern(text) if !text.contains('{') => {
                if number > 1 {
                    format!("{text} {number}{ext}")
                } else {
                    format!("{text}{ext}")
                }
            }
            Self::Pattern(text) => fill(text, name, stem, ext, number, None)?,
            Self::Regex { re, replacement } => {
                let groups = re.captures(stem).ok_or(Problem::NoMatch)?;
                let groups: Vec<&str> = groups
                    .iter()
                    .skip(1)
                    .map(|g| g.map_or("", |m| m.as_str()))
                    .collect();
                fill(replacement, name, stem, ext, number, Some(&groups))?
            }
        };
        let new = new.trim().to_owned();
        if new.is_empty() {
            return Err(Problem::Empty);
        }
        Ok(new)
    }
}

/// Fills in `{…}`. `groups` is `Some` in the regex mode only.
fn fill(
    text: &str,
    name: &str,
    stem: &str,
    ext: &str,
    number: usize,
    groups: Option<&[&str]>,
) -> Result<String, Problem> {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '}' => return Err(Problem::BadRule),
            '{' => {
                let mut token = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => token.push(c),
                        None => return Err(Problem::BadRule),
                    }
                }
                out.push_str(&token_value(&token, name, stem, ext, number, groups)?);
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

fn group<'a>(groups: Option<&[&'a str]>, digits: &str) -> Result<&'a str, Problem> {
    let index: usize = digits.parse().map_err(|_| Problem::BadRule)?;
    groups
        .ok_or(Problem::BadRule)?
        .get(index.checked_sub(1).ok_or(Problem::BadRule)?)
        .copied()
        .ok_or(Problem::BadRule)
}

fn token_value(
    token: &str,
    name: &str,
    stem: &str,
    ext: &str,
    number: usize,
    groups: Option<&[&str]>,
) -> Result<String, Problem> {
    match token {
        "name" => return Ok(name.to_owned()),
        "stem" => return Ok(stem.to_owned()),
        "ext" => return Ok(ext.to_owned()),
        "n" => return Ok(number.to_string()),
        _ => {}
    }
    if let Some(zeros) = token.strip_suffix('n')
        && !zeros.is_empty()
        && zeros.chars().all(|c| c == '0')
    {
        return Ok(format!("{number:0width$}", width = zeros.len() + 1));
    }
    if let Some(digits) = token.strip_prefix("month_name_de:g") {
        let value = group(groups, digits)?.trim();
        let month: usize = value.parse().map_err(|_| Problem::UnknownMonth)?;
        return month
            .checked_sub(1)
            .and_then(|i| MONTHS_DE.get(i))
            .map(|m| (*m).to_owned())
            .ok_or(Problem::UnknownMonth);
    }
    if let Some(digits) = token.strip_prefix('g') {
        return group(groups, digits).map(str::to_owned);
    }
    Err(Problem::BadRule)
}

/// A file of the job: its name and the folder it lies in (as text, only compared).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub dir: String,
}

/// The names for `items` (in the order of the list, which is the order of the numbers). Two files
/// only clash in the same folder. `existing` are the names in the folder `root`; a new name that
/// is one of them is only allowed if that file is part of the job.
pub fn plan(
    items: &[Item],
    rule: &str,
    regex: bool,
    root: &str,
    existing: &HashSet<String>,
) -> Plan {
    let parsed = Rule::parse(rule, regex);
    let mut rows: Vec<Row> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let old = &item.name;
            let result = match &parsed {
                Ok(rule) => rule.render(old, i + 1),
                Err(problem) => Err(*problem),
            };
            match result {
                Ok(new) => Row {
                    old: old.clone(),
                    new,
                    problem: None,
                },
                Err(problem) => Row {
                    old: old.clone(),
                    new: old.clone(),
                    problem: Some(problem),
                },
            }
        })
        .collect();
    let mut taken: HashMap<(&str, &str), usize> = HashMap::new();
    for (item, row) in items.iter().zip(&rows) {
        if row.problem.is_none() {
            *taken.entry((&item.dir, &row.new)).or_default() += 1;
        }
    }
    let duplicates: Vec<bool> = items
        .iter()
        .zip(&rows)
        .map(|(item, row)| {
            taken
                .get(&(item.dir.as_str(), row.new.as_str()))
                .copied()
                .unwrap_or(0)
                > 1
        })
        .collect();
    let olds: HashSet<&str> = items
        .iter()
        .filter(|i| i.dir == root)
        .map(|i| i.name.as_str())
        .collect();
    for ((item, row), duplicate) in items.iter().zip(&mut rows).zip(duplicates) {
        if row.problem.is_some() {
            continue;
        }
        row.problem = if row.new.contains(['/', '\0']) || row.new == "." || row.new == ".." {
            Some(Problem::NotAName)
        } else if duplicate {
            Some(Problem::Duplicate)
        } else if row.changes()
            && item.dir == root
            && existing.contains(&row.new)
            && !olds.contains(row.new.as_str())
        {
            Some(Problem::Exists)
        } else {
            None
        };
    }
    Plan { rows }
}
