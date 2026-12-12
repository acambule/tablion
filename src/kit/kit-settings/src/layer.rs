use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::schema::definition;

/// A problem while reading a settings file. The file stays usable; only the affected entry is
/// dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Which file or layer.
    pub source: String,
    pub message: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.source, self.message)
    }
}

/// One layer of settings: the values a single file (or other source) sets explicitly.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layer {
    values: BTreeMap<String, Value>,
}

impl Layer {
    /// A layer from fixed values. They are not validated.
    pub fn from_values(values: impl IntoIterator<Item = (&'static str, Value)>) -> Self {
        Self {
            values: values.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    /// Reads the text of a settings file. Invalid entries are reported and left out.
    pub fn parse(text: &str, source: &str) -> (Layer, Vec<Problem>) {
        let mut problems = Vec::new();
        let problem = |message: String| Problem {
            source: source.to_owned(),
            message,
        };
        let mut layer = Layer::default();
        if text.trim().is_empty() {
            return (layer, problems);
        }
        let root: Value = match serde_json::from_str(&kit_jsonc::to_json(text)) {
            Ok(v) => v,
            Err(e) => return (layer, vec![problem(format!("unreadable: {e}"))]),
        };
        let Value::Object(map) = root else {
            return (layer, vec![problem("expected an object { ... }".into())]);
        };
        for (key, value) in map {
            match check(&key, &value) {
                Ok(()) => {
                    layer.values.insert(key, value);
                }
                Err(m) => problems.push(problem(format!("{key}: {m}"))),
            }
        }
        (layer, problems)
    }

    /// Reads a file. If it is missing, the layer is empty and there is no problem.
    pub fn load(path: &Path, source: &str) -> (Layer, Vec<Problem>) {
        match std::fs::read_to_string(path) {
            Ok(text) => Layer::parse(&text, source),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Layer::default(), Vec::new()),
            Err(e) => (
                Layer::default(),
                vec![Problem {
                    source: source.to_owned(),
                    message: format!("{}: {e}", path.display()),
                }],
            ),
        }
    }
}

fn check(key: &str, value: &Value) -> Result<(), String> {
    definition(key)
        .ok_or_else(|| "unknown setting".to_owned())?
        .validate(value)
}

/// The effective values of the core shell settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub color_theme: String,
    pub keybindings_layout: String,
    /// `custom` or `system`.
    pub title_bar_style: String,
    pub menu_bar: bool,
    pub burger_menu: bool,
    pub status_bar: bool,
    /// `left` or `right`.
    pub activity_bar_position: String,
    /// `menu` or `ribbon`.
    pub navigation: String,
    /// `auto`, `en` or `de`.
    pub language: String,
}

/// The effective value of one setting across these layers (the later one wins). If no layer sets
/// it, the default from the schema applies; unknown keys give `null`.
pub fn resolve_value(layers: &[&Layer], key: &str) -> Value {
    layers
        .iter()
        .rev()
        .find_map(|layer| layer.get(key))
        .cloned()
        .or_else(|| definition(key).map(|d| d.default.clone()))
        .unwrap_or(Value::Null)
}

/// Merges the layers (the later one wins). Invalid values cannot be in a layer because
/// [`Layer::parse`] rejects them; a value missing everywhere falls back to the schema default.
pub fn resolve(layers: &[&Layer]) -> Resolved {
    let text = |key: &str, fallback: &str| {
        resolve_value(layers, key)
            .as_str()
            .unwrap_or(fallback)
            .to_owned()
    };
    let flag = |key: &str| resolve_value(layers, key).as_bool().unwrap_or(true);
    Resolved {
        color_theme: text("workbench.colorTheme", "Default Dark"),
        keybindings_layout: text("keybindings.layout", "default"),
        title_bar_style: text("window.titleBarStyle", "custom"),
        menu_bar: flag("window.menuBar"),
        burger_menu: flag("window.burgerMenu"),
        status_bar: flag("window.statusBar"),
        activity_bar_position: text("window.activityBarPosition", "left"),
        navigation: text("window.navigation", "menu"),
        language: text("window.language", "auto"),
    }
}
