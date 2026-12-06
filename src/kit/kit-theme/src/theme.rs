//! A theme in the VS Code color theme format: the `colors` map for the UI. Files with comments and
//! trailing commas are read; `include` pulls in another theme as a base.

use std::collections::BTreeMap;

use egui::Color32;
use serde_json::Value;

use crate::color::{luminance, parse_color};

/// Light or dark; determines the egui base visuals and the fallbacks for missing colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeKind {
    Dark,
    Light,
}

#[derive(Clone, Debug)]
pub struct Theme {
    /// Short name (file stem); selectable in the settings next to the display name.
    pub id: String,
    pub name: String,
    pub kind: ThemeKind,
    colors: BTreeMap<String, Color32>,
}

/// Maximum nesting depth of `include`.
const MAX_INCLUDE_DEPTH: usize = 4;

/// Returns the text of an included file (relative path from `include`).
pub type IncludeLoader<'a> = &'a mut dyn FnMut(&str) -> Option<String>;

impl Theme {
    /// Reads a theme. Invalid single entries are skipped and reported in the messages; an error is
    /// returned only if the file is unusable as a whole.
    pub fn parse(
        id: &str,
        text: &str,
        include: IncludeLoader<'_>,
    ) -> Result<(Self, Vec<String>), String> {
        let mut problems = Vec::new();
        let raw = parse_raw(text, include, 0, &mut problems)?;
        let kind = raw.kind.unwrap_or_else(|| {
            match raw
                .colors
                .get("panel.background")
                .or_else(|| raw.colors.get("editor.background"))
            {
                Some(bg) if luminance(*bg) > 0.5 => ThemeKind::Light,
                _ => ThemeKind::Dark,
            }
        });
        let theme = Self {
            id: id.to_owned(),
            name: raw.name.unwrap_or_else(|| id.to_owned()),
            kind,
            colors: raw.colors,
        };
        Ok((theme, problems))
    }

    /// A UI color by key, e.g. `statusBar.background`.
    pub fn color(&self, key: &str) -> Option<Color32> {
        self.colors.get(key).copied()
    }

    /// The first present color from the list.
    pub fn first_color(&self, keys: &[&str]) -> Option<Color32> {
        keys.iter().find_map(|k| self.color(k))
    }

    /// Default text color.
    pub fn foreground(&self) -> Color32 {
        self.color("foreground").unwrap_or(match self.kind {
            ThemeKind::Dark => Color32::from_rgb(0xCC, 0xCC, 0xCC),
            ThemeKind::Light => Color32::from_rgb(0x33, 0x33, 0x33),
        })
    }

    /// Default body background.
    pub fn background(&self) -> Color32 {
        self.first_color(&["panel.background", "editor.background"])
            .unwrap_or(match self.kind {
                ThemeKind::Dark => Color32::from_rgb(0x1E, 0x1E, 0x1E),
                ThemeKind::Light => Color32::WHITE,
            })
    }
}

/// The intermediate result while reading (before merging with `include`).
struct Raw {
    name: Option<String>,
    kind: Option<ThemeKind>,
    colors: BTreeMap<String, Color32>,
}

fn parse_raw(
    text: &str,
    include: IncludeLoader<'_>,
    depth: usize,
    problems: &mut Vec<String>,
) -> Result<Raw, String> {
    let json: Value = serde_json::from_str(&kit_jsonc::to_json(text))
        .map_err(|e| format!("not valid JSON: {e}"))?;
    let Value::Object(obj) = json else {
        return Err("expected a JSON object".to_owned());
    };

    // Base from `include`
    let mut raw = Raw {
        name: None,
        kind: None,
        colors: BTreeMap::new(),
    };
    if let Some(Value::String(path)) = obj.get("include") {
        if depth >= MAX_INCLUDE_DEPTH {
            problems.push(format!("include \"{path}\": nested too deeply"));
        } else if let Some(parent_text) = include(path) {
            match parse_raw(&parent_text, include, depth + 1, problems) {
                Ok(parent) => raw = parent,
                Err(e) => problems.push(format!("include \"{path}\": {e}")),
            }
        } else {
            problems.push(format!("include \"{path}\" not found"));
        }
    }

    if let Some(Value::String(name)) = obj.get("name") {
        raw.name = Some(name.clone());
    }
    match obj.get("type").and_then(Value::as_str) {
        Some("dark" | "hc" | "hc-black") => raw.kind = Some(ThemeKind::Dark),
        Some("light" | "hcLight" | "hc-light") => raw.kind = Some(ThemeKind::Light),
        Some(other) => problems.push(format!("type \"{other}\" unknown (dark or light)")),
        None => {}
    }

    if let Some(Value::Object(colors)) = obj.get("colors") {
        for (key, value) in colors {
            match value.as_str().and_then(parse_color) {
                Some(c) => {
                    raw.colors.insert(key.clone(), c);
                }
                None => problems.push(format!("colors.{key}: not a valid color ({value})")),
            }
        }
    }
    Ok(raw)
}

#[cfg(test)]
#[path = "theme_tests.rs"]
mod tests;
