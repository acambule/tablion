//! The desktop entry of Tablion: the file that makes it show up in menus and lets it be the
//! program for folders. The text is `packaging/tablion.desktop`, the same file the package
//! installs; only the command is changed to the path of the running program when Tablion
//! installs the entry for the user itself.

use std::path::Path;

/// The desktop file ID.
pub const ID: &str = "tablion.desktop";

/// The type of folders, for which Tablion asks to be the default program.
pub const FOLDER_TYPE: &str = "inode/directory";

const TEMPLATE: &str = include_str!("../../../../packaging/tablion.desktop");

/// The text of the entry with the command `exe %U`. A path with a space or a quote is quoted
/// as the desktop entry specification asks.
pub fn entry(exe: &Path) -> String {
    let path = exe.to_string_lossy();
    let command = if path.chars().any(|c| " \t\n\"'\\><~|&;$*?#()`".contains(c)) {
        let escaped: String = path
            .chars()
            .flat_map(|c| match c {
                '"' | '`' | '$' | '\\' => vec!['\\', '\\', c],
                other => vec![other],
            })
            .collect();
        format!("\"{escaped}\"")
    } else {
        path.into_owned()
    };
    TEMPLATE
        .lines()
        .map(|line| {
            if line.starts_with("Exec=") {
                format!("Exec={command} %U")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}
