//! Desktop entries (`*.desktop`) and starting the program of one.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A program that can open files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    /// The desktop file ID (`org.kde.kate.desktop`).
    pub id: String,
    /// The name in the language of the user.
    pub name: String,
    /// The command line with its field codes (`kate -b %U`).
    pub exec: String,
    /// The icon name or path, if the entry has one.
    pub icon: Option<String>,
    /// Runs in a terminal (the application has to provide one).
    pub terminal: bool,
    /// The types the entry says it opens.
    pub mime: Vec<String>,
    /// The entry asks not to be shown in menus.
    pub hidden: bool,
    /// Where the entry was read.
    pub path: PathBuf,
}

/// The `[Desktop Entry]` group as keys and values.
fn entry_keys(text: &str) -> HashMap<String, String> {
    let mut keys = HashMap::new();
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            continue;
        }
        if inside && let Some((k, v)) = line.split_once('=') {
            keys.entry(k.trim().to_owned())
                .or_insert_with(|| v.trim().to_owned());
        }
    }
    keys
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

impl App {
    /// Reads one desktop entry; `None` if it is no application or is switched off.
    pub fn parse(id: &str, path: &Path, text: &str, languages: &[String]) -> Option<Self> {
        let keys = entry_keys(text);
        if keys.get("Type").map(String::as_str) != Some("Application") {
            return None;
        }
        if keys.get("Hidden").is_some_and(|v| v == "true") {
            return None;
        }
        let exec = unescape(keys.get("Exec")?);
        if exec.trim().is_empty() {
            return None;
        }
        let localized = |key: &str| {
            languages
                .iter()
                .find_map(|l| keys.get(&format!("{key}[{l}]")))
                .or_else(|| keys.get(key))
                .map(|v| unescape(v))
        };
        let name = localized("Name").filter(|n| !n.is_empty())?;
        let mime = keys
            .get("MimeType")
            .map(|v| {
                v.split(';')
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Some(Self {
            id: id.to_owned(),
            name,
            exec,
            icon: keys
                .get("Icon")
                .map(|v| unescape(v))
                .filter(|v| !v.is_empty()),
            terminal: keys.get("Terminal").is_some_and(|v| v == "true"),
            mime,
            hidden: keys.get("NoDisplay").is_some_and(|v| v == "true"),
            path: path.to_owned(),
        })
    }
}

/// The words of an `Exec` line: quotes group, a backslash in quotes escapes.
fn split_exec(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => {
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

fn file_url(path: &Path) -> OsString {
    let mut url = b"file://".to_vec();
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            url.push(b);
        } else {
            url.extend_from_slice(format!("%{b:02X}").as_bytes());
        }
    }
    OsString::from_vec(url)
}

/// The command lines that open `paths` with `app`. An entry that takes one file (`%f`, `%u`) is
/// started once per file; one that takes a list (`%F`, `%U`) once for all. Empty if the entry
/// cannot be turned into a command.
pub fn command(app: &App, paths: &[PathBuf]) -> Vec<Vec<OsString>> {
    let words = split_exec(&app.exec);
    let takes_list = words.iter().any(|w| w == "%F" || w == "%U");
    let takes_one = words.iter().any(|w| w.contains("%f") || w.contains("%u"));
    let groups: Vec<&[PathBuf]> = if takes_list || !takes_one {
        vec![paths]
    } else {
        paths.chunks(1).collect()
    };
    let mut lines = Vec::new();
    for group in groups {
        let mut line: Vec<OsString> = Vec::new();
        for word in &words {
            match word.as_str() {
                "%F" => line.extend(group.iter().map(|p| p.as_os_str().to_owned())),
                "%U" => line.extend(group.iter().map(|p| file_url(p))),
                "%i" => {
                    if let Some(icon) = &app.icon {
                        line.push("--icon".into());
                        line.push(icon.into());
                    }
                }
                _ => line.push(expand(word, app, group)),
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}

/// A word with field codes inside it (`--file=%f`).
fn expand(word: &str, app: &App, group: &[PathBuf]) -> OsString {
    let mut out: Vec<u8> = Vec::new();
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        match chars.next() {
            Some('%') => out.push(b'%'),
            Some('f') => {
                if let Some(p) = group.first() {
                    out.extend_from_slice(p.as_os_str().as_bytes());
                }
            }
            Some('u') => {
                if let Some(p) = group.first() {
                    out.extend_from_slice(file_url(p).as_bytes());
                }
            }
            Some('c') => out.extend_from_slice(app.name.as_bytes()),
            Some('k') => out.extend_from_slice(app.path.as_os_str().as_bytes()),
            // Deprecated or without meaning here: dropped.
            Some(_) | None => {}
        }
    }
    OsString::from_vec(out)
}

/// Starts the program and does not wait for it. Fails if no command can be made, an entry runs
/// in a terminal, or the program cannot be started.
pub fn launch(app: &App, paths: &[PathBuf]) -> io::Result<()> {
    if app.terminal {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the program needs a terminal",
        ));
    }
    let lines = command(app, paths);
    if lines.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no command"));
    }
    for line in lines {
        let Some((program, args)) = line.split_first() else {
            continue;
        };
        let mut child = Command::new(OsStr::new(program))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // Collect the process when it ends, without waiting for it here.
        std::thread::spawn(move || child.wait());
    }
    Ok(())
}
