//! Opening a file in the editor of the user: which files count as text to edit, which as
//! programs to start, and the command of the editor as the user wrote it.

use std::ffi::OsString;
use std::path::Path;

/// File name endings (lower case) of what is edited as text when the user wants the editor.
const EDITABLE: &[&str] = &[
    "desktop", "sh", "txt", "md", "py", "js", "ts", "css", "json", "xml", "html", "yaml", "yml",
    "cfg", "ini", "log",
];

/// File name endings (lower case) of what is a program to start even without the execute bit.
const LAUNCHABLE: &[&str] = &["desktop", "sh", "appimage", "run"];

fn ending(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Whether the editor is meant for this file when the user asked for it with a double click on
/// a program.
pub fn is_editable(path: &Path) -> bool {
    EDITABLE.contains(&ending(path).as_str())
}

/// Whether the name says it is a program to start; `executable` tells if the file has an
/// execute bit (found by the caller, on a task).
pub fn is_program(path: &Path, executable: bool) -> bool {
    executable || LAUNCHABLE.contains(&ending(path).as_str())
}

/// Splits the command of an editor into its words like a shell does for quotes and backslashes
/// (`code --wait "my dir"`), without running a shell. `None` for an empty command or an
/// unclosed quote.
pub fn split_command(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => match chars.next() {
                Some(n @ ('"' | '\\' | '$' | '`')) => word.push(n),
                Some(n) => {
                    word.push('\\');
                    word.push(n);
                }
                None => return None,
            },
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (None, '\\') => word.push(chars.next()?),
            (None, c) if c.is_whitespace() => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, c) => word.push(c),
        }
    }
    if quote.is_some() {
        return None;
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    (!words.is_empty()).then_some(words)
}

/// The command that opens `path` in the editor written as `editor`: the program and its
/// arguments, the file last.
pub fn command(editor: &str, path: &Path) -> Option<(OsString, Vec<OsString>)> {
    let mut words = split_command(editor)?.into_iter();
    let program = words.next()?;
    let mut args: Vec<OsString> = words.map(OsString::from).collect();
    args.push(path.as_os_str().to_owned());
    Some((OsString::from(program), args))
}

/// The editor to use: the environment variable `TABLION_EDITOR` wins over the setting; empty
/// means none.
pub fn preferred<'a>(env: Option<&'a str>, setting: &'a str) -> Option<&'a str> {
    [env.unwrap_or(""), setting]
        .into_iter()
        .map(str::trim)
        .find(|s| !s.is_empty())
}

/// Whether the file has an execute bit (a folder or a missing file has none). Reads the disk.
pub fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Starts the editor with the file and does not wait for it. The reason is the text of the
/// system's error, for the status bar.
pub fn spawn(editor: &str, path: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let (program, args) = command(editor, path).ok_or_else(|| editor.to_owned())?;
    let mut child = Command::new(&program)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", program.to_string_lossy()))?;
    // Collect the process when it ends, without waiting for it here.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn the_command_is_split_like_a_shell_would_without_running_one() {
        assert_eq!(
            split_command(r#"code --wait "my dir" 'a b' c\ d"#).unwrap(),
            ["code", "--wait", "my dir", "a b", "c d"]
        );
        assert_eq!(split_command(r#"x "" y"#).unwrap(), ["x", "", "y"]);
        assert_eq!(split_command("  ").as_deref(), None);
        assert_eq!(split_command("x 'open").as_deref(), None);
    }

    #[test]
    fn the_file_comes_last_and_stays_one_argument() {
        let (program, args) = command("kate -n", &PathBuf::from("/a b/$x;y.txt")).unwrap();
        assert_eq!(program, "kate");
        assert_eq!(args, ["-n", "/a b/$x;y.txt"]);
    }

    #[test]
    fn the_environment_wins_over_the_setting_and_blanks_count_as_nothing() {
        assert_eq!(preferred(Some(" vim "), "kate"), Some("vim"));
        assert_eq!(preferred(Some("  "), "kate"), Some("kate"));
        assert_eq!(preferred(None, " "), None);
    }

    #[test]
    fn scripts_and_programs_are_recognised() {
        assert!(is_program(Path::new("/a/run.SH"), false));
        assert!(is_program(Path::new("/a/tool"), true));
        assert!(!is_program(Path::new("/a/x.txt"), false));
        assert!(is_editable(Path::new("/a/run.sh")));
        assert!(!is_editable(Path::new("/a/tool")));
    }
}
