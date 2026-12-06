//! Fonts for the scripts the built-in ones do not have: Japanese, Chinese, Korean, Arabic and
//! more. File names come in every language, and without these fonts they show as boxes.
//!
//! The system knows which font has which script (fontconfig). A background thread asks it once
//! after the window has opened, loads the fonts it names and adds them behind the built-in ones
//! as fallbacks, so that the window never waits and text in Latin script is not touched.

use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Command;

use eframe::egui;

/// Languages whose scripts get a fallback font, in the order of the answer. The Han characters
/// of Japanese, Chinese and Korean look different; the first font that has a character draws it.
const LANGUAGES: [&str; 8] = ["ja", "zh-cn", "ko", "zh-tw", "ar", "he", "th", "hi"];

/// Larger font files are not read (memory).
const MAX_FILE_SIZE: u64 = 80 * 1024 * 1024;

/// A font the system named.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Candidate {
    pub file: PathBuf,
    /// Which face of a collection (`.ttc`).
    pub index: u32,
}

/// Reads the answer of `fc-match -f "%{file}\n%{index}\n"`.
///
/// The index of a variable font carries the number of its named instance in the upper 16 bits;
/// the face is in the lower ones.
pub(crate) fn parse_match(output: &str) -> Option<Candidate> {
    let mut lines = output.lines();
    let file = lines.next()?.trim();
    if file.is_empty() {
        return None;
    }
    let index: u32 = lines.next()?.trim().parse().ok()?;
    Some(Candidate {
        file: PathBuf::from(file),
        index: index & 0xFFFF,
    })
}

/// The languages in the order they are asked for: the one of the user first, so that the Han
/// characters look as the user is used to.
pub(crate) fn language_order(locale: &str) -> Vec<&'static str> {
    let first = if locale.starts_with("zh_TW") || locale.starts_with("zh_HK") {
        "zh-tw"
    } else if locale.starts_with("zh") {
        "zh-cn"
    } else if locale.starts_with("ko") {
        "ko"
    } else {
        "ja"
    };
    let mut order = vec![first];
    order.extend(LANGUAGES.iter().copied().filter(|l| *l != first));
    order
}

/// Asks the system for the font of a language. `None` without fontconfig.
fn ask(language: &str) -> Option<Candidate> {
    let output = Command::new("fc-match")
        .args(["-f", "%{file}\n%{index}\n", &format!(":lang={language}")])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_match(&String::from_utf8_lossy(&output.stdout))
}

/// The fonts to add, without doubles.
fn candidates(locale: &str) -> Vec<Candidate> {
    let mut seen = HashSet::new();
    language_order(locale)
        .into_iter()
        .filter_map(ask)
        .filter(|c| seen.insert(c.clone()))
        .collect()
}

/// The content of a font file, unless it is too big or cannot be read.
fn read_font(file: &std::path::Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(file).ok()?.len();
    if size > MAX_FILE_SIZE {
        return None;
    }
    std::fs::read(file).ok()
}

/// Starts looking for the fallback fonts. Returns at once; the fonts arrive when they are
/// loaded.
pub(crate) fn install(ctx: &egui::Context) {
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new()
        .name("kit-fonts".to_owned())
        .spawn(move || {
            let locale = std::env::var("LC_ALL")
                .or_else(|_| std::env::var("LANG"))
                .unwrap_or_default();
            let found = candidates(&locale);
            if found.is_empty() {
                tracing::debug!("no fallback fonts: fontconfig did not answer");
                return;
            }
            let mut fonts = egui::FontDefinitions::default();
            let mut loaded = std::collections::HashMap::<PathBuf, &'static [u8]>::new();
            let mut added = 0;
            for (n, c) in found.iter().enumerate() {
                let bytes = match loaded.get(&c.file) {
                    Some(bytes) => *bytes,
                    None => {
                        let Some(data) = read_font(&c.file) else {
                            tracing::warn!("fallback font {} not loaded", c.file.display());
                            continue;
                        };
                        // The faces of one collection share the bytes; fonts live as long as
                        // the program does.
                        let bytes: &'static [u8] = Box::leak(data.into_boxed_slice());
                        loaded.insert(c.file.clone(), bytes);
                        bytes
                    }
                };
                let name = format!("kit-fallback-{n}");
                let mut data = egui::FontData::from_static(bytes);
                data.index = c.index;
                fonts
                    .font_data
                    .insert(name.clone(), std::sync::Arc::new(data));
                for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    fonts.families.entry(family).or_default().push(name.clone());
                }
                added += 1;
            }
            if added > 0 {
                ctx.set_fonts(fonts);
                ctx.request_repaint();
                tracing::info!("{added} fallback fonts added");
            }
        });
    if let Err(e) = spawned {
        tracing::warn!("fallback fonts not started: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_of_fontconfig_is_read_with_the_face_only() {
        let c = parse_match("/usr/share/fonts/NotoSansCJK-VF.ttc\n262146\n").expect("an answer");
        assert_eq!(c.file, PathBuf::from("/usr/share/fonts/NotoSansCJK-VF.ttc"));
        assert_eq!(c.index, 2);
        assert_eq!(
            parse_match("/f/DejaVuSans.ttf\n0\n").map(|c| c.index),
            Some(0)
        );
        assert_eq!(parse_match(""), None);
        assert_eq!(parse_match("\n0\n"), None);
        assert_eq!(parse_match("/f/x.ttf\nnot-a-number\n"), None);
        assert_eq!(parse_match("/f/x.ttf"), None);
    }

    #[test]
    fn the_language_of_the_user_comes_first() {
        assert_eq!(language_order("de_DE.UTF-8")[0], "ja");
        assert_eq!(language_order("zh_CN.UTF-8")[0], "zh-cn");
        assert_eq!(language_order("zh_TW.UTF-8")[0], "zh-tw");
        assert_eq!(language_order("ko_KR.UTF-8")[0], "ko");
        let order = language_order("zh_CN.UTF-8");
        assert_eq!(order.len(), LANGUAGES.len());
        let unique: HashSet<_> = order.iter().collect();
        assert_eq!(unique.len(), LANGUAGES.len());
    }
}
