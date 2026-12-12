use std::sync::{OnceLock, RwLock};

use serde_json::{Value, json};

/// Kind and range of values of a setting.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bool,
    Int {
        min: i64,
        max: i64,
    },
    Float {
        min: f64,
        max: f64,
    },
    /// Any non-empty text (e.g. a theme name).
    Text,
    /// A path or other text that may also be empty (empty: not set).
    Path,
    /// One of a fixed set of texts.
    Choice(&'static [&'static str]),
}

#[derive(Clone, Debug)]
pub struct SettingDef {
    pub key: &'static str,
    pub kind: Kind,
    pub default: Value,
    /// Description (also appears in the template file).
    pub description: &'static str,
    /// Short name for lists and dialogs.
    pub title: &'static str,
    /// Group in dialogs ("Window", "Appearance", ...).
    pub category: &'static str,
}

impl SettingDef {
    /// Checks a value against kind and range; the error message says what is expected.
    pub fn validate(&self, value: &Value) -> Result<(), String> {
        match (&self.kind, value) {
            (Kind::Bool, Value::Bool(_)) => Ok(()),
            (Kind::Bool, _) => Err("expected true or false".into()),
            (Kind::Int { min, max }, v) => {
                // 4.0 counts as an integer, 4.5 does not.
                let whole = v.as_i64().or_else(|| {
                    v.as_f64()
                        .filter(|f| f.is_finite() && f.fract() == 0.0)
                        .map(|f| f as i64)
                });
                match whole {
                    Some(n) if (*min..=*max).contains(&n) => Ok(()),
                    Some(n) => Err(format!("{n} is outside the range {min} to {max}")),
                    None => Err(format!("expected an integer from {min} to {max}")),
                }
            }
            (Kind::Float { min, max }, v) => match v.as_f64() {
                Some(n) if (*min..=*max).contains(&n) => Ok(()),
                Some(n) => Err(format!("{n} is outside the range {min} to {max}")),
                None => Err(format!("expected a number from {min} to {max}")),
            },
            (Kind::Text, Value::String(s)) if !s.trim().is_empty() => Ok(()),
            (Kind::Text, _) => Err("expected non-empty text".into()),
            (Kind::Path, Value::String(_)) => Ok(()),
            (Kind::Path, _) => Err("expected text".into()),
            (Kind::Choice(options), Value::String(s)) if options.contains(&s.as_str()) => Ok(()),
            (Kind::Choice(options), _) => Err(format!("expected one of {}", quoted(options))),
        }
    }
}

/// `"a", "b", "c"` for messages and templates.
fn quoted(options: &[&str]) -> String {
    options
        .iter()
        .map(|o| format!("\"{o}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Short name of a core setting.
fn core_title(key: &str) -> &str {
    match key {
        "workbench.colorTheme" => "Color theme",
        "workbench.systemFont" => "Use the system font",
        "workbench.fontFamily" => "Font",
        "workbench.monospaceFontFamily" => "Fixed width font",
        "workbench.fontSize" => "Font size of the interface",
        "workbench.smallFontSize" => "Font size of small text",
        "workbench.headingFontSize" => "Font size of headings",
        "workbench.monospaceFontSize" => "Font size of fixed width text",
        "keybindings.layout" => "Keyboard layout",
        "window.titleBarStyle" => "Title bar",
        "window.menuBar" => "Show menu bar",
        "window.burgerMenu" => "Show burger menu",
        "window.statusBar" => "Show status bar",
        "window.activityBarPosition" => "Activity bar side",
        "window.navigation" => "Navigation style",
        "window.language" => "Language",
        other => other,
    }
}

/// Group of a core setting (by the start of the key).
fn core_category(key: &str) -> &'static str {
    match key.split('.').next().unwrap_or("") {
        "window" => "Window",
        "workbench" => "Appearance",
        "keybindings" => "Keyboard shortcuts",
        _ => "Other",
    }
}

/// The core settings with default and description.
fn core_schema() -> &'static [SettingDef] {
    static SCHEMA: OnceLock<Vec<SettingDef>> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        let d = |key, kind, default, description| SettingDef {
            key,
            kind,
            default,
            description,
            title: core_title(key),
            category: core_category(key),
        };
        vec![
            d(
                "workbench.colorTheme",
                Kind::Text,
                json!("Default Dark"),
                "Name of the color theme (display name or file name without extension from the themes folder).",
            ),
            d(
                "workbench.systemFont",
                Kind::Bool,
                json!(true),
                "Take fonts and font sizes from the desktop. The font settings below apply only when this is off.",
            ),
            d(
                "workbench.fontFamily",
                Kind::Path,
                json!(""),
                "Font family of the interface. Empty: the one of the desktop.",
            ),
            d(
                "workbench.monospaceFontFamily",
                Kind::Path,
                json!(""),
                "Font family of fixed width text. Empty: the one of the desktop.",
            ),
            d(
                "workbench.fontSize",
                Kind::Float {
                    min: 10.0,
                    max: 28.0,
                },
                json!(13.5),
                "Font size of the interface (menus, lists, tabs, dialogs) in points. The spacing follows it.",
            ),
            d(
                "workbench.smallFontSize",
                Kind::Float {
                    min: 8.0,
                    max: 24.0,
                },
                json!(11.0),
                "Font size of small text (hints, additional details) in points.",
            ),
            d(
                "workbench.headingFontSize",
                Kind::Float {
                    min: 12.0,
                    max: 40.0,
                },
                json!(16.0),
                "Font size of headings in points.",
            ),
            d(
                "workbench.monospaceFontSize",
                Kind::Float {
                    min: 8.0,
                    max: 28.0,
                },
                json!(13.5),
                "Font size of fixed width text in points.",
            ),
            d(
                "keybindings.layout",
                Kind::Text,
                json!("default"),
                "The keyboard layout: the id of a built-in layout or of a custom one from the keymaps folder. Your own changes in keybindings.json apply on top of the layout.",
            ),
            d(
                "window.titleBarStyle",
                Kind::Choice(&["custom", "system"]),
                json!("custom"),
                "Title bar: \"custom\" (the app draws it itself and puts the menu into it) or \"system\" (the window manager's own).",
            ),
            d(
                "window.menuBar",
                Kind::Bool,
                json!(true),
                "Show the menu bar at startup.",
            ),
            d(
                "window.burgerMenu",
                Kind::Bool,
                json!(false),
                "Show the burger menu, alone or beside the menu bar.",
            ),
            d(
                "window.statusBar",
                Kind::Bool,
                json!(true),
                "Show the status bar at startup.",
            ),
            d(
                "window.activityBarPosition",
                Kind::Choice(&["left", "right"]),
                json!("left"),
                "Which side the activity bar (the icon column) with the side bar is on: \"left\" or \"right\".",
            ),
            d(
                "window.navigation",
                Kind::Choice(&["menu", "ribbon"]),
                json!("menu"),
                "How commands are offered: \"menu\" (classic menu bar) or \"ribbon\" (tabbed ribbon).",
            ),
            d(
                "window.language",
                Kind::Choice(&["auto", "en", "de"]),
                json!("auto"),
                "Language of the user interface: \"auto\" (follow the system language), \"en\" (English) or \"de\" (German).",
            ),
        ]
    })
}

/// Settings registered by other crates (in addition to the core ones).
static EXTRA: RwLock<Vec<&'static SettingDef>> = RwLock::new(Vec::new());

/// Registers settings before files are read (otherwise they count as unknown). If a key already
/// exists, the first definition stays.
pub fn register_settings(defs: Vec<SettingDef>) {
    let mut extra = EXTRA.write().expect("settings registry");
    for def in defs {
        let known = core_schema().iter().any(|d| d.key == def.key)
            || extra.iter().any(|d| d.key == def.key);
        if !known {
            extra.push(Box::leak(Box::new(def)));
        }
    }
}

/// All settings with default and description: the core ones first, then the registered ones.
pub fn schema() -> Vec<&'static SettingDef> {
    let mut all: Vec<&'static SettingDef> = core_schema().iter().collect();
    all.extend(EXTRA.read().expect("settings registry").iter().copied());
    all
}

pub fn definition(key: &str) -> Option<&'static SettingDef> {
    core_schema().iter().find(|d| d.key == key).or_else(|| {
        EXTRA
            .read()
            .expect("settings registry")
            .iter()
            .copied()
            .find(|d| d.key == key)
    })
}

/// Short name of a setting for lists and dialogs (unknown ones: the key itself).
pub fn title(key: &str) -> &str {
    definition(key).map_or(key, |d| d.title)
}

/// Group of a setting in dialogs.
pub fn category(key: &str) -> &'static str {
    definition(key).map_or("Other", |d| d.category)
}

/// Text of a new settings file: an explanation and every setting commented out with its default.
/// `title` says which file it is (user or project).
pub fn template(title: &str) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  // {title}\n"));
    out.push_str("  //\n");
    out.push_str("  // Remove the // in front of a line to change the setting. The file may contain comments\n");
    out.push_str("  // and trailing commas. Changes apply right after saving.\n");
    out.push_str("  // Order of the layers (later wins): defaults, user file, project file.\n");
    for def in schema() {
        out.push('\n');
        out.push_str(&format!("  // {}\n", def.description));
        let allowed = match &def.kind {
            Kind::Bool | Kind::Text | Kind::Path => String::new(),
            Kind::Int { min, max } => format!("range {min} to {max}"),
            Kind::Float { min, max } => format!("range {min} to {max}"),
            Kind::Choice(options) => quoted(options),
        };
        if !allowed.is_empty() {
            out.push_str(&format!("  // Allowed: {allowed}\n"));
        }
        out.push_str(&format!("  // \"{}\": {},\n", def.key, def.default));
    }
    out.push_str("}\n");
    out
}
