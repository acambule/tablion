//! Reading from disk: what there is to choose from, and the pixels of a picture. Everything in
//! here runs on the thread of the store.

use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use kit_xdg::Dirs;

/// Themes tried for a name the current theme does not have.
const FALLBACK: [&str; 2] = ["breeze", "hicolor"];
/// Larger files are no icons.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SIDE: u32 = 4096;

/// An icon that can be chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// What is shown when the pointer is over it.
    pub name: String,
    /// What is chosen with it.
    pub value: String,
    /// The kind of a theme icon.
    pub category: String,
    /// The name in small letters, for searching.
    pub needle: String,
}

impl Entry {
    pub fn new(name: String, value: String, category: String) -> Self {
        let needle = name.to_lowercase();
        Self {
            name,
            value,
            category,
            needle,
        }
    }
}

/// What to list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Query {
    /// The theme; `None` for the one of the desktop.
    pub theme: Option<String>,
    /// The icons of every installed theme.
    pub all_themes: bool,
    /// Folders below `<data>/icons` with the user's own pictures.
    pub folders: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Listing {
    pub themes: Vec<String>,
    pub theme: Vec<Entry>,
    pub own: Vec<Entry>,
    /// Where "browse" starts.
    pub own_folder: Option<PathBuf>,
}

pub(crate) struct Source {
    dirs: Dirs,
    system: Option<String>,
    /// Name to file, for the current theme with its fallbacks.
    index: Option<HashMap<String, PathBuf>>,
}

impl Source {
    /// `theme` fixes the current theme; `None` asks the desktop when it is first needed.
    pub fn new(dirs: Dirs, theme: Option<String>) -> Self {
        Self {
            dirs,
            system: theme,
            index: None,
        }
    }

    fn system(&mut self) -> String {
        self.system.get_or_insert_with(kit_xdg::icon_theme).clone()
    }

    /// The file behind a value: a path as it is, else a name of the current theme.
    pub fn file_of(&mut self, value: &str) -> Option<PathBuf> {
        if value.starts_with('/') {
            return Some(PathBuf::from(value));
        }
        if self.index.is_none() {
            let system = self.system();
            let mut index = HashMap::new();
            for theme in std::iter::once(system.as_str()).chain(FALLBACK) {
                for icon in kit_xdg::theme_icons(&self.dirs, theme) {
                    index.entry(icon.name).or_insert(icon.file);
                }
            }
            self.index = Some(index);
        }
        self.index.as_ref()?.get(value).cloned()
    }

    pub fn list(&mut self, query: &Query) -> Listing {
        let system = self.system();
        let themes = kit_xdg::icon_themes(&self.dirs);
        let wanted = query.theme.clone().unwrap_or_else(|| system.clone());
        let mut theme = Vec::new();
        if query.all_themes {
            for name in &themes {
                let own = *name == system;
                for icon in kit_xdg::theme_icons(&self.dirs, name) {
                    // Only a name of the current theme can stand for the icon; an icon of
                    // another theme is chosen by its file.
                    let value = if own {
                        icon.name.clone()
                    } else {
                        icon.file.to_string_lossy().into_owned()
                    };
                    let label = format!("{}  [{name}]", icon.name);
                    theme.push(Entry::new(label, value, icon.category));
                }
            }
            theme.sort_by(|a, b| a.needle.cmp(&b.needle));
        } else {
            let own = wanted == system;
            for icon in kit_xdg::theme_icons(&self.dirs, &wanted) {
                let value = if own {
                    icon.name.clone()
                } else {
                    icon.file.to_string_lossy().into_owned()
                };
                theme.push(Entry::new(icon.name, value, icon.category));
            }
        }
        let (own, own_folder) = self.own_files(&query.folders);
        Listing {
            themes,
            theme,
            own,
            own_folder,
        }
    }

    /// The pictures lying directly in `<data>/icons` and those anywhere below the folders.
    fn own_files(&self, folders: &[String]) -> (Vec<Entry>, Option<PathBuf>) {
        let Some(root) = self.dirs.data.first().map(|d| d.join("icons")) else {
            return (Vec::new(), None);
        };
        let mut files = pictures(&root, 0);
        let mut start = root.clone();
        for folder in folders {
            let folder = root.join(folder);
            files.extend(pictures(&folder, 4));
            if folder.is_dir() {
                start = folder;
            }
        }
        files.sort();
        files.dedup();
        let own = files
            .into_iter()
            .map(|file| {
                let name = file
                    .strip_prefix(&root)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .into_owned();
                Entry::new(name, file.to_string_lossy().into_owned(), String::new())
            })
            .collect();
        (own, Some(start))
    }
}

fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("png"))
}

fn pictures(folder: &Path, deeper: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if deeper > 0 {
                found.extend(pictures(&path, deeper - 1));
            }
        } else if is_picture(&path) {
            found.push(path);
        }
    }
    found
}

/// The pixels of a picture, straight RGBA.
#[derive(Debug)]
pub(crate) struct Picture {
    pub size: usize,
    pub rgba: Vec<u8>,
    /// One gray color only: drawn in the color of the text around it.
    pub mono: bool,
}

/// Loads `file` as a square picture of `px` pixels.
pub(crate) fn load(file: &Path, px: u32) -> Option<Picture> {
    if !is_picture(file) || fs::metadata(file).ok()?.len() > MAX_BYTES {
        return None;
    }
    let bytes = fs::read(file).ok()?;
    let png = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    let raster = if png {
        decode_png(&bytes, px)?
    } else {
        kit_icons::render_color(std::str::from_utf8(&bytes).ok()?, px).ok()?
    };
    let mono = is_mono(&raster.rgba);
    Some(Picture {
        size: raster.size,
        rgba: raster.rgba,
        mono,
    })
}

/// Whether every visible pixel has about the same gray.
pub(crate) fn is_mono(rgba: &[u8]) -> bool {
    let (mut visible, mut colored) = (0usize, 0usize);
    let (mut darkest, mut lightest) = (u8::MAX, 0u8);
    for &[r, g, b, a] in rgba.as_chunks::<4>().0 {
        // Half covered pixels at edges carry rounding errors in their color.
        if a < 96 {
            continue;
        }
        visible += 1;
        let (low, high) = (r.min(g).min(b), r.max(g).max(b));
        if high - low > 32 {
            colored += 1;
        }
        darkest = darkest.min(low);
        lightest = lightest.max(high);
    }
    visible > 0 && colored * 100 <= visible && lightest - darkest <= 64
}

/// The PNG `bytes`, scaled to fit a square of `px` pixels (small pictures are enlarged).
fn decode_png(bytes: &[u8], px: u32) -> Option<kit_icons::Raster> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = (reader.info().width, reader.info().height);
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let mut data = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut data).ok()?;
    let channels = frame.color_type.samples();
    let pixels: Vec<[u8; 4]> = data
        .get(..frame.buffer_size())?
        .chunks_exact(channels)
        .map(|p| {
            let at = |i: usize| p.get(i).copied().unwrap_or(0);
            match channels {
                1 => [at(0), at(0), at(0), 255],
                2 => [at(0), at(0), at(0), at(1)],
                3 => [at(0), at(1), at(2), 255],
                _ => [at(0), at(1), at(2), at(3)],
            }
        })
        .collect();
    Some(scale(&pixels, width as usize, height as usize, px))
}

/// Area average into a centered square.
fn scale(pixels: &[[u8; 4]], width: usize, height: usize, px: u32) -> kit_icons::Raster {
    let size = px.clamp(1, 512) as usize;
    let factor = width.max(height) as f32 / size as f32;
    let left = (size as f32 - width as f32 / factor) / 2.0;
    let top = (size as f32 - height as f32 / factor) / 2.0;
    let mut rgba = vec![0u8; size * size * 4];
    for (at, out) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = ((at % size) as f32 - left) * factor;
        let y = ((at / size) as f32 - top) * factor;
        if x + factor <= 0.0 || y + factor <= 0.0 || x >= width as f32 || y >= height as f32 {
            continue;
        }
        let (x0, y0) = (x.max(0.0) as usize, y.max(0.0) as usize);
        let x1 = ((x + factor).ceil() as usize).clamp(x0 + 1, width.max(x0 + 1));
        let y1 = ((y + factor).ceil() as usize).clamp(y0 + 1, height.max(y0 + 1));
        // Colors are weighted by their alpha, so that invisible pixels do not tint the edges.
        let (mut sum, mut alpha, mut count) = ([0u32; 3], 0u32, 0u32);
        for row in y0..y1.min(height) {
            for column in x0..x1.min(width) {
                let Some([r, g, b, a]) = pixels.get(row * width + column).copied() else {
                    continue;
                };
                let weight = u32::from(a);
                for (s, c) in sum.iter_mut().zip([r, g, b]) {
                    *s += u32::from(c) * weight;
                }
                alpha += weight;
                count += 1;
            }
        }
        if alpha == 0 {
            continue;
        }
        let color = sum.map(|s| (s / alpha) as u8);
        let cover = (alpha / count) as u8;
        *out = [color[0], color[1], color[2], cover];
    }
    kit_icons::Raster { size, rgba }
}
