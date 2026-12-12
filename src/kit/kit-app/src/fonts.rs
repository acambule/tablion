//! The fonts of the window: which ones and how large, and fallbacks for the scripts the
//! built-in ones do not have (Japanese, Chinese, Korean, Arabic and more; without them file names
//! show as boxes).
//!
//! The system knows its fonts (fontconfig) and what the desktop uses (KDE). A background thread
//! asks both after the window has opened, so that the window never waits.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use eframe::egui;
use kit_settings::{Layer, resolve_value};

/// The size egui's own spacing fits; other sizes scale the spacing with them.
const SPACING_BASE: f32 = 13.5;
/// The room around the text of a button (egui's own 4 by 1 looks cramped).
const BUTTON_PADDING: egui::Vec2 = egui::vec2(10.0, 4.0);

/// The fonts of the desktop; sizes in typographic points (as the desktop counts them).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SystemFonts {
    pub family: Option<String>,
    pub mono_family: Option<String>,
    pub size: f32,
    pub small: f32,
    pub mono: f32,
}

impl Default for SystemFonts {
    fn default() -> Self {
        Self {
            family: None,
            mono_family: None,
            size: 10.0,
            small: 8.0,
            mono: 10.0,
        }
    }
}

/// The sizes of the text styles, in egui points (logical pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FontSizes {
    pub body: f32,
    pub small: f32,
    pub heading: f32,
    pub monospace: f32,
}

/// Which fonts the window uses. A family of `None` is egui's built-in one.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FontChoice {
    pub family: Option<String>,
    pub mono_family: Option<String>,
    pub sizes: FontSizes,
}

/// Typographic points at 96 dots per inch in logical pixels, to one decimal.
fn pixels(points: f32) -> f32 {
    (points * 96.0 / 72.0 * 10.0).round() / 10.0
}

/// What the settings and the desktop together mean.
pub(crate) fn choose(user: &Layer, system: &SystemFonts) -> FontChoice {
    let value = |key: &str| resolve_value(&[user], key);
    if value("workbench.systemFont").as_bool().unwrap_or(true) {
        return FontChoice {
            family: system.family.clone(),
            mono_family: system.mono_family.clone(),
            sizes: FontSizes {
                body: pixels(system.size),
                small: pixels(system.small),
                // The desktop has no font for headings.
                heading: pixels(system.size * 1.2),
                monospace: pixels(system.mono),
            },
        };
    }
    let family = |key: &str, fallback: &Option<String>| {
        value(key)
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| fallback.clone())
    };
    let size = |key: &str, fallback: f32| value(key).as_f64().map_or(fallback, |v| v as f32);
    FontChoice {
        family: family("workbench.fontFamily", &system.family),
        mono_family: family("workbench.monospaceFontFamily", &system.mono_family),
        sizes: FontSizes {
            body: size("workbench.fontSize", 13.5),
            small: size("workbench.smallFontSize", 11.0),
            heading: size("workbench.headingFontSize", 16.0),
            monospace: size("workbench.monospaceFontSize", 13.5),
        },
    }
}

/// Sets the text styles of egui, and the spacing that goes with the body size.
pub(crate) fn apply_sizes(ctx: &egui::Context, sizes: FontSizes) {
    use egui::{FontFamily, FontId, TextStyle};
    let k = sizes.body / SPACING_BASE;
    // Close to the base size the spacing of egui stays as it is (whole pixels).
    let k = if (k - 1.0).abs() < 0.05 { 1.0 } else { k };
    ctx.all_styles_mut(|style| {
        let text = |size| FontId::new(size, FontFamily::Proportional);
        style
            .text_styles
            .insert(TextStyle::Small, text(sizes.small));
        style.text_styles.insert(TextStyle::Body, text(sizes.body));
        style
            .text_styles
            .insert(TextStyle::Button, text(sizes.body));
        style
            .text_styles
            .insert(TextStyle::Heading, text(sizes.heading));
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(sizes.monospace, FontFamily::Monospace),
        );
        let base = egui::style::Spacing::default();
        let s = &mut style.spacing;
        s.item_spacing = base.item_spacing * k;
        s.button_padding = BUTTON_PADDING * k;
        s.interact_size = base.interact_size * k;
        s.indent = base.indent * k;
        s.icon_width = base.icon_width * k;
        s.icon_width_inner = base.icon_width_inner * k;
        s.icon_spacing = base.icon_spacing * k;
    });
}

/// What the background thread has found out.
#[derive(Debug, Default)]
struct Found {
    system: SystemFonts,
    families: Vec<String>,
    mono_families: Vec<String>,
}

/// The family of the interface and the one of fixed width text.
type Families = (Option<String>, Option<String>);

/// The fonts of one window.
#[derive(Debug, Default)]
pub(crate) struct Fonts {
    found: Arc<Mutex<Found>>,
    /// The thread that loads families; `None` in tests, which keep egui's built-in fonts.
    loader: Option<Sender<Families>>,
    sizes: Option<FontSizes>,
    families: Option<Families>,
}

fn lock(found: &Mutex<Found>) -> MutexGuard<'_, Found> {
    found.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Fonts {
    pub fn system(&self) -> SystemFonts {
        lock(&self.found).system.clone()
    }

    /// The installed families, for the settings dialog; `monospace`: only fixed width ones.
    pub fn installed(&self, monospace: bool) -> Vec<String> {
        let found = lock(&self.found);
        if monospace {
            found.mono_families.clone()
        } else {
            found.families.clone()
        }
    }

    /// Brings the window in line with the settings and the desktop; cheap when nothing changed.
    pub fn sync(&mut self, ctx: &egui::Context, user: &Layer) {
        let choice = choose(user, &self.system());
        if self.sizes != Some(choice.sizes) {
            apply_sizes(ctx, choice.sizes);
            self.sizes = Some(choice.sizes);
            ctx.request_repaint();
        }
        let families = (choice.family, choice.mono_family);
        if let Some(loader) = &self.loader
            && self.families.as_ref() != Some(&families)
        {
            if loader.send(families.clone()).is_err() {
                tracing::warn!("fonts: the loading thread is gone");
            }
            self.families = Some(families);
        }
    }

    /// Starts the background thread. Returns at once; what it finds arrives with later frames.
    pub fn start(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        let found = self.found.clone();
        let (sender, requests) = channel::<Families>();
        let spawned = std::thread::Builder::new()
            .name("kit-fonts".to_owned())
            .spawn(move || {
                let system = read_system_fonts();
                lock(&found).system = system;
                ctx.request_repaint();
                let families = list_families(":scalable=true");
                let mono = list_families(":scalable=true:spacing=mono");
                {
                    let mut found = lock(&found);
                    found.families = families;
                    found.mono_families = mono;
                }
                ctx.request_repaint();
                let fallbacks = load_fallbacks();
                while let Ok(mut wanted) = requests.recv() {
                    // Only the newest wish counts.
                    while let Ok(newer) = requests.try_recv() {
                        wanted = newer;
                    }
                    ctx.set_fonts(definitions(&wanted, &fallbacks));
                    ctx.request_repaint();
                }
            });
        match spawned {
            Ok(_) => self.loader = Some(sender),
            Err(e) => tracing::warn!("fonts not loaded: {e}"),
        }
    }
}

/// Reads a font of the KDE settings: `Noto Sans,10,-1,5,50,0,0,0,0,0`.
fn parse_desktop_font(line: &str) -> Option<(String, f32)> {
    let mut parts = line.trim().split(',');
    let family = parts.next()?.trim();
    let points: f32 = parts.next()?.trim().parse().ok()?;
    // A font set in pixels has -1 points and the pixels next.
    let points = if points > 0.0 {
        points
    } else {
        parts.next()?.trim().parse::<f32>().ok()? * 72.0 / 96.0
    };
    (!family.is_empty() && (4.0..=72.0).contains(&points)).then(|| (family.to_owned(), points))
}

fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The fonts of the desktop; what cannot be read keeps its default.
fn read_system_fonts() -> SystemFonts {
    let read = |key: &str| {
        let args = ["--file", "kdeglobals", "--group", "General", "--key", key];
        output_of("kreadconfig6", &args)
            .or_else(|| output_of("kreadconfig5", &args))
            .and_then(|line| parse_desktop_font(&line))
    };
    let mut fonts = SystemFonts::default();
    if let Some((family, size)) = read("font") {
        fonts.family = Some(family);
        fonts.size = size;
    }
    if let Some((_, size)) = read("smallestReadableFont") {
        fonts.small = size;
    }
    if let Some((family, size)) = read("fixed") {
        fonts.mono_family = Some(family);
        fonts.mono = size;
    }
    fonts
}

/// The names of the installed families that match a fontconfig pattern, sorted.
fn list_families(pattern: &str) -> Vec<String> {
    output_of("fc-list", &["--format", "%{family}\n", pattern])
        .map_or_else(Vec::new, |output| parse_families(&output))
}

/// The first name of every line, without doubles.
fn parse_families(output: &str) -> Vec<String> {
    let names: BTreeSet<&str> = output
        .lines()
        .filter_map(|line| line.split(',').next())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    names.into_iter().map(str::to_owned).collect()
}

/// A family name as part of a fontconfig pattern.
fn escape(family: &str) -> String {
    let mut out = String::with_capacity(family.len());
    for c in family.chars() {
        if matches!(c, '\\' | '-' | ':' | ',') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The regular face of a family; `None` if the system only offers another family instead.
fn family_font(family: &str) -> Option<egui::FontData> {
    let pattern = format!("{}:weight=80:slant=0", escape(family));
    let output = output_of(
        "fc-match",
        &["-f", "%{file}\n%{index}\n%{family}\n", &pattern],
    )?;
    let offered = output.lines().nth(2)?;
    if !offered
        .split(',')
        .any(|name| name.trim().eq_ignore_ascii_case(family))
    {
        return None;
    }
    font_data(&parse_match(&output)?)
}

/// The font data of a candidate. egui stops the program on data it cannot read, so only files
/// that start like a TrueType or OpenType font are taken.
fn font_data(candidate: &Candidate) -> Option<egui::FontData> {
    let bytes = read_font(&candidate.file)?;
    if !is_outline_font(&bytes) {
        return None;
    }
    let mut data = egui::FontData::from_owned(bytes);
    data.index = candidate.index;
    Some(data)
}

fn is_outline_font(bytes: &[u8]) -> bool {
    matches!(
        bytes.get(..4),
        Some([0, 1, 0, 0] | b"OTTO" | b"ttcf" | b"true")
    )
}

/// egui's fonts, with the wanted families in front and the fallbacks behind.
fn definitions(
    (family, mono_family): &Families,
    fallbacks: &[Arc<egui::FontData>],
) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    for (name, family, list) in [
        ("kit-ui", family, egui::FontFamily::Proportional),
        ("kit-mono", mono_family, egui::FontFamily::Monospace),
    ] {
        let Some(data) = family.as_deref().and_then(family_font) else {
            continue;
        };
        fonts.font_data.insert(name.to_owned(), Arc::new(data));
        fonts
            .families
            .entry(list)
            .or_default()
            .insert(0, name.to_owned());
    }
    for (n, data) in fallbacks.iter().enumerate() {
        let name = format!("kit-fallback-{n}");
        fonts.font_data.insert(name.clone(), data.clone());
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push(name.clone());
        }
    }
    fonts
}

/// The fallback fonts for the other scripts.
fn load_fallbacks() -> Vec<Arc<egui::FontData>> {
    let locale = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    let fallbacks: Vec<_> = candidates(&locale)
        .iter()
        .filter_map(|c| {
            let data = font_data(c);
            if data.is_none() {
                tracing::warn!("fallback font {} not loaded", c.file.display());
            }
            data.map(Arc::new)
        })
        .collect();
    tracing::info!("{} fallback fonts", fallbacks.len());
    fallbacks
}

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
fn read_font(file: &Path) -> Option<Vec<u8>> {
    let size = std::fs::metadata(file).ok()?.len();
    if size > MAX_FILE_SIZE {
        return None;
    }
    std::fs::read(file).ok()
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

    #[test]
    fn the_desktop_font_wins_until_it_is_switched_off() {
        let system = SystemFonts {
            family: Some("Noto Sans".to_owned()),
            ..SystemFonts::default()
        };
        let user = Layer::from_values([("workbench.fontSize", 20.0.into())]);
        let choice = choose(&user, &system);
        assert_eq!(choice.family.as_deref(), Some("Noto Sans"));
        assert_eq!(
            choice.sizes,
            FontSizes {
                body: 13.3,
                small: 10.7,
                heading: 16.0,
                monospace: 13.3
            }
        );

        let user = Layer::from_values([
            ("workbench.systemFont", false.into()),
            ("workbench.fontSize", 20.0.into()),
            ("workbench.fontFamily", "Hack".into()),
        ]);
        let choice = choose(&user, &system);
        assert_eq!(choice.family.as_deref(), Some("Hack"));
        assert_eq!(choice.sizes.body, 20.0);
        assert_eq!(choice.sizes.small, 11.0);
    }

    #[test]
    fn the_sizes_reach_the_styles_and_the_spacing_follows() {
        let ctx = egui::Context::default();
        apply_sizes(
            &ctx,
            FontSizes {
                body: 27.0,
                small: 11.0,
                heading: 30.0,
                monospace: 12.0,
            },
        );
        let style = ctx.global_style();
        assert_eq!(style.text_styles[&egui::TextStyle::Button].size, 27.0);
        assert_eq!(style.text_styles[&egui::TextStyle::Heading].size, 30.0);
        assert_eq!(
            style.spacing.indent,
            egui::style::Spacing::default().indent * 2.0
        );
    }

    #[test]
    fn desktop_fonts_and_family_lists_are_read() {
        assert_eq!(
            parse_desktop_font("Noto Sans,10,-1,5,50,0,0,0,0,0\n"),
            Some(("Noto Sans".to_owned(), 10.0))
        );
        assert_eq!(
            parse_desktop_font("Hack,-1,16,5"),
            Some(("Hack".to_owned(), 12.0))
        );
        assert_eq!(parse_desktop_font(""), None);
        assert_eq!(
            parse_families("Hack\nNoto Sans,Noto Sans Light\nHack\n\n"),
            ["Hack", "Noto Sans"]
        );
        assert_eq!(escape("Source Han-Sans"), "Source Han\\-Sans");
        assert!(is_outline_font(b"OTTO...."));
        assert!(!is_outline_font(b"\x01fcp"));
    }

    /// Every installed family has to load: egui stops the program on a font it cannot read.
    #[test]
    #[ignore = "reads the fonts of this machine"]
    fn every_installed_font_can_be_drawn() {
        let system = read_system_fonts();
        println!("desktop: {system:?}");
        let fallbacks = load_fallbacks();
        let families = list_families(":scalable=true");
        let mono = list_families(":scalable=true:spacing=mono");
        let mut loaded = 0;
        for family in families.iter().chain(&mono) {
            let wanted = (Some(family.clone()), Some(family.clone()));
            let fonts = definitions(&wanted, &fallbacks);
            loaded += usize::from(fonts.font_data.contains_key("kit-ui"));
            println!("{family}");
            let ctx = egui::Context::default();
            ctx.set_fonts(fonts);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.label("Ablage ÄÖÜß 0123 日本語");
                ui.monospace("fn main()");
            });
            output.textures_delta.clear();
        }
        println!("{loaded} of {} loaded", families.len() + mono.len());
        assert!(loaded > 0);
    }
}
