//! All known themes: the built-in ones and those from the `themes` folder of the config directory.

use std::path::{Path, PathBuf};

use crate::theme::{Theme, ThemeKind};

const BUILTIN: &[(&str, &str)] = &[
    ("default-dark", include_str!("../themes/default-dark.json")),
    (
        "default-light",
        include_str!("../themes/default-light.json"),
    ),
];

/// Display name of the default theme (value of `workbench.colorTheme` when unset).
pub const DEFAULT_THEME: &str = "Default Dark";

/// Name of the themes folder inside the config directory.
pub const THEMES_DIR: &str = "themes";

/// The folder for user themes below the config directory (`~/.config/<app>/themes`).
pub fn themes_dir(config_dir: &Path) -> PathBuf {
    config_dir.join(THEMES_DIR)
}

#[derive(Clone, Debug)]
pub struct ThemeRegistry {
    themes: Vec<Theme>,
}

impl ThemeRegistry {
    /// Only the built-in themes.
    pub fn builtin() -> Self {
        let themes = BUILTIN
            .iter()
            .map(|(id, text)| {
                Theme::parse(id, text, &mut |_| None)
                    .map(|(t, _)| t)
                    .expect("built-in themes are valid")
            })
            .collect();
        Self { themes }
    }

    /// Built-in themes plus the files (`*.json`, `*.jsonc`) in `dir`. Also returns the messages
    /// about unreadable files and entries. A theme with the name of a built-in one replaces it.
    pub fn with_user_dir(dir: &Path) -> (Self, Vec<String>) {
        Self::load(Some(dir))
    }

    /// Like [`Self::with_user_dir`], with an optional folder.
    pub fn load(dir: Option<&Path>) -> (Self, Vec<String>) {
        let mut reg = Self::builtin();
        let mut problems = Vec::new();
        if let Some(dir) = dir {
            problems = reg.add_dir(dir);
        }
        (reg, problems)
    }

    fn add_dir(&mut self, dir: &Path) -> Vec<String> {
        let mut problems = Vec::new();
        let Ok(rd) = std::fs::read_dir(dir) else {
            return problems;
        };
        let mut files: Vec<PathBuf> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "json" || e == "jsonc"))
            .collect();
        files.sort();
        for path in files {
            let file = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let id = path
                .file_stem()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => {
                    problems.push(format!("{file}: {e}"));
                    continue;
                }
            };
            let base = path.parent().map(Path::to_owned);
            let mut loader = |rel: &str| {
                let target = base.as_ref()?.join(rel);
                std::fs::read_to_string(target).ok()
            };
            match Theme::parse(&id, &text, &mut loader) {
                Ok((theme, issues)) => {
                    problems.extend(issues.into_iter().map(|i| format!("{file}: {i}")));
                    self.add(theme);
                }
                Err(e) => problems.push(format!("{file}: {e}")),
            }
        }
        problems
    }

    fn add(&mut self, theme: Theme) {
        let same = |t: &Theme| {
            t.name.eq_ignore_ascii_case(&theme.name) || t.id.eq_ignore_ascii_case(&theme.id)
        };
        match self.themes.iter().position(same) {
            Some(i) => self.themes[i] = theme,
            None => self.themes.push(theme),
        }
    }

    pub fn themes(&self) -> &[Theme] {
        &self.themes
    }

    /// The display names of all themes, built-in first.
    pub fn names(&self) -> Vec<&str> {
        self.themes.iter().map(|t| t.name.as_str()).collect()
    }

    /// Looks up by display name or file stem, ignoring case.
    pub fn get(&self, name: &str) -> Option<&Theme> {
        self.themes
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name) || t.id.eq_ignore_ascii_case(name))
    }

    /// The requested theme, otherwise the built-in theme of the same `kind`.
    pub fn get_or_default(&self, name: &str, kind: ThemeKind) -> &Theme {
        self.get(name).unwrap_or_else(|| self.default_for(kind))
    }

    pub fn default_for(&self, kind: ThemeKind) -> &Theme {
        let id = match kind {
            ThemeKind::Dark => "default-dark",
            ThemeKind::Light => "default-light",
        };
        self.get(id).expect("built-in theme present")
    }
}

/// Count and newest modification time of the theme folder entries; when the value changes,
/// something was added, removed or edited.
pub fn dir_stamp(dir: &Path) -> (usize, Option<std::time::SystemTime>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return (0, None);
    };
    let mut count = 0;
    let mut newest = None;
    for e in rd.filter_map(Result::ok) {
        count += 1;
        if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
            newest = newest.max(Some(m));
        }
    }
    (count, newest)
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
