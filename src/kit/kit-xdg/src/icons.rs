//! Icons of the desktop's icon theme (freedesktop). Application icons ([`icon_file`]) are only
//! looked for as SVG; the listing of a theme ([`theme_icons`]) takes PNG files too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Dirs;

/// Where themes keep large application icons, the best first (both layouts in use).
const FOLDERS: [&str; 8] = [
    "scalable/apps",
    "apps/scalable",
    "apps/256",
    "256x256/apps",
    "apps/64",
    "64x64/apps",
    "apps/48",
    "48x48/apps",
];

/// The icon theme of the KDE settings, `breeze` if they say nothing.
pub fn icon_theme() -> String {
    Command::new("kreadconfig6")
        .args(["--file", "kdeglobals", "--group", "Icons", "--key", "Theme"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "breeze".to_owned())
}

/// The file of the application icon `name` in the theme, else in `breeze` or `hicolor`.
pub fn icon_file(dirs: &Dirs, theme: &str, name: &str) -> Option<PathBuf> {
    let file = format!("{name}.svg");
    for theme in [theme, "breeze", "hicolor"] {
        for folder in FOLDERS {
            for data in &dirs.data {
                let path = data.join("icons").join(theme).join(folder).join(&file);
                if path.is_file() {
                    return Some(path);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_wins_over_the_fallback() {
        let base = std::env::temp_dir().join(format!("kit-xdg-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dirs = Dirs {
            data: vec![base.clone()],
            ..Dirs::default()
        };
        let put = |theme: &str| {
            let folder = base.join("icons").join(theme).join("apps/48");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("x.svg"), "<svg/>").unwrap();
            folder.join("x.svg")
        };
        assert_eq!(icon_file(&dirs, "mine", "x"), None);
        let fallback = put("hicolor");
        assert_eq!(icon_file(&dirs, "mine", "x"), Some(fallback));
        let mine = put("mine");
        assert_eq!(icon_file(&dirs, "mine", "x"), Some(mine));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_theme_is_listed_with_each_icon_once_in_its_best_size() {
        let base = std::env::temp_dir().join(format!("kit-xdg-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dirs = Dirs {
            data: vec![base.clone()],
            ..Dirs::default()
        };
        let put = |path: &str| {
            let file = base.join("icons/t").join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, "x").unwrap();
            file
        };
        put("index.theme");
        put("places/64/folder.svg");
        let small = put("places/22/folder.svg");
        put("places/22@2x/folder.svg");
        put("48x48/apps/tool.png");
        let drawn = put("scalable/apps/tool.svg");
        let listed = theme_icons(&dirs, "t");
        assert!(icon_themes(&dirs).contains(&"t".to_owned()));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(
            listed,
            vec![
                ThemeIcon {
                    name: "folder".to_owned(),
                    category: "places".to_owned(),
                    file: small,
                },
                ThemeIcon {
                    name: "tool".to_owned(),
                    category: "apps".to_owned(),
                    file: drawn,
                },
            ]
        );
    }
}

/// Folders below `<data>` and the home directory that hold icon themes.
fn theme_roots(dirs: &Dirs) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = dirs.data.iter().map(|d| d.join("icons")).collect();
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join(".icons"));
    }
    roots
}

/// The installed icon themes that have icons (cursor themes have none), sorted.
pub fn icon_themes(dirs: &Dirs) -> Vec<String> {
    let mut names = BTreeSet::new();
    for root in theme_roots(dirs) {
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let folder = entry.path();
            let has_icons = std::fs::read_dir(&folder)
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| e.file_name() != "cursors" && e.path().is_dir());
            if has_icons && folder.join("index.theme").is_file() {
                names.insert(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names.into_iter().collect()
}

/// An icon of a theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeIcon {
    pub name: String,
    /// The kind of icon as the theme sorts it (`actions`, `places`, ...); empty if it does
    /// not say.
    pub category: String,
    /// The file that fits best for a small icon.
    pub file: PathBuf,
}

/// The icons of `theme`, each name once, sorted by name. Only SVG and PNG files count; of
/// several the one drawn for about 22 points wins, SVG before PNG. Empty if there is no such
/// theme.
pub fn theme_icons(dirs: &Dirs, theme: &str) -> Vec<ThemeIcon> {
    let mut best: BTreeMap<String, (u32, ThemeIcon)> = BTreeMap::new();
    for root in theme_roots(dirs) {
        walk(&root.join(theme), &mut Vec::new(), &mut best);
    }
    best.into_values().map(|(_, icon)| icon).collect()
}

/// Themes are `size/category` or `category/size`, sometimes with a scale on top.
const DEPTH: usize = 3;

fn walk(folder: &Path, above: &mut Vec<String>, best: &mut BTreeMap<String, (u32, ThemeIcon)>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            // Double resolution copies (`22@2x`) add nothing for vector icons.
            if above.len() < DEPTH && !name.contains('@') && name != "cursors" {
                above.push(name);
                walk(&path, above, best);
                above.pop();
            }
            continue;
        }
        let (stem, vector) = if let Some(stem) = name.strip_suffix(".svg") {
            (stem, true)
        } else if let Some(stem) = name.strip_suffix(".png") {
            (stem, false)
        } else {
            continue;
        };
        if above.is_empty() {
            continue;
        }
        let rank = rank(above, vector);
        if best.get(stem).is_some_and(|(known, _)| *known <= rank) {
            continue;
        }
        let icon = ThemeIcon {
            name: stem.to_owned(),
            category: category(above),
            file: path,
        };
        best.insert(stem.to_owned(), (rank, icon));
    }
}

/// The size a folder name stands for: `22`, `22x22`, `scalable`, `symbolic`.
fn size_of(part: &str) -> Option<u32> {
    if part == "scalable" || part == "symbolic" {
        return Some(32);
    }
    part.split('x').next()?.parse().ok()
}

/// The smaller, the better.
fn rank(above: &[String], vector: bool) -> u32 {
    let size = above.iter().find_map(|p| size_of(p)).unwrap_or(32);
    let distance = match size {
        22 => 0,
        24 => 1,
        16 => 2,
        32 => 3,
        other => 4 + other.abs_diff(22),
    };
    // Raster images only where there is no vector one of a usable size.
    if vector { distance } else { 1000 + distance }
}

fn category(above: &[String]) -> String {
    above
        .iter()
        .find(|p| size_of(p).is_none())
        .cloned()
        .unwrap_or_default()
}
