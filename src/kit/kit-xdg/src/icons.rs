//! Icons of the desktop's icon theme (freedesktop). Only SVG files are looked for.

use std::path::PathBuf;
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
}
