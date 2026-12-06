//! Which icon and tone an entry gets. The table knows the common formats; an application adds
//! rules for its own kinds of files.

use std::sync::RwLock;

/// Rough kind of an entry; the view turns it into a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Folder,
    /// Source texts.
    Code,
    /// Files that describe a project.
    Project,
    /// XML-like: html, svg, css.
    Markup,
    /// json, yaml, toml, ini.
    Data,
    /// md, txt.
    Doc,
    Image,
    Binary,
    Plain,
}

/// Icon name (see `kit-icons`) and tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileIcon {
    pub icon: &'static str,
    pub tone: Tone,
}

const fn icon(icon: &'static str, tone: Tone) -> FileIcon {
    FileIcon { icon, tone }
}

/// A rule for the icon of a file: gets name and extension (both lower case) and answers with an
/// icon or `None`. Rules apply before the table here.
pub type IconRule = fn(name: &str, ext: &str) -> Option<FileIcon>;

static RULES: RwLock<Vec<IconRule>> = RwLock::new(Vec::new());

/// Adds a rule for file icons.
pub fn register_icon_rule(rule: IconRule) {
    let mut all = RULES.write().expect("rules");
    if !all.iter().any(|r| std::ptr::fn_addr_eq(*r, rule)) {
        all.push(rule);
    }
}

/// Icon of a folder (collapsed or expanded) or of a file by its name.
pub fn file_icon(name: &str, is_dir: bool, expanded: bool) -> FileIcon {
    if is_dir {
        return icon(
            if expanded {
                "tree.folderOpen"
            } else {
                "tree.folder"
            },
            Tone::Folder,
        );
    }
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    if let Some(found) = RULES
        .read()
        .expect("rules")
        .iter()
        .find_map(|rule| rule(&lower, ext))
    {
        return found;
    }
    // Whole names before extensions.
    match lower.as_str() {
        "package.json" => return icon("tree.json", Tone::Data),
        ".gitignore" | ".gitattributes" | ".editorconfig" | "dockerfile" => {
            return icon("tree.text", Tone::Plain);
        }
        "license" | "readme" => return icon("tree.text", Tone::Doc),
        _ => {}
    }
    match ext {
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "hpp" | "java" | "kt"
        | "go" | "sh" | "ps1" | "sql" | "cs" => icon("tree.code", Tone::Code),
        "xml" | "html" | "htm" | "svg" | "css" | "scss" => icon("tree.code", Tone::Markup),
        "json" | "jsonc" | "yaml" | "yml" | "toml" | "ini" | "config" | "editorconfig" => {
            icon("tree.json", Tone::Data)
        }
        "md" | "markdown" => icon("tree.markdown", Tone::Doc),
        "txt" | "log" | "csv" => icon("tree.text", Tone::Doc),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "ico" | "webp" | "tiff" => {
            icon("tree.media", Tone::Image)
        }
        "pdf" => icon("tree.pdf", Tone::Doc),
        "zip" | "tar" | "gz" | "7z" | "rar" | "xz" | "bz2" => icon("tree.zip", Tone::Binary),
        "dll" | "exe" | "so" | "pdb" | "bin" | "o" | "a" | "class" | "wasm" => {
            icon("tree.binary", Tone::Binary)
        }
        _ => icon("tree.file", Tone::Plain),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(name: &str) -> (&'static str, Tone) {
        let i = file_icon(name, false, false);
        (i.icon, i.tone)
    }

    #[test]
    fn folders_open_and_closed() {
        assert_eq!(file_icon("src", true, false).icon, "tree.folder");
        assert_eq!(file_icon("src", true, true).icon, "tree.folderOpen");
        assert_eq!(file_icon("x.rs", true, false).tone, Tone::Folder);
    }

    #[test]
    fn rules_come_first_and_case_does_not_matter() {
        fn rule(name: &str, ext: &str) -> Option<FileIcon> {
            (ext == "toy" || name == "toyfile").then(|| icon("tree.file", Tone::Project))
        }
        register_icon_rule(rule);
        register_icon_rule(rule);
        assert_eq!(RULES.read().unwrap().len(), 1);
        assert_eq!(of("a.toy"), ("tree.file", Tone::Project));
        assert_eq!(of("ToyFile"), ("tree.file", Tone::Project));
        assert_eq!(of("MAIN.RS"), ("tree.code", Tone::Code));
        assert_eq!(of("README.MD"), ("tree.markdown", Tone::Doc));
        assert_eq!(of("archive.weird"), ("tree.file", Tone::Plain));
    }
}
