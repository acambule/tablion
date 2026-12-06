//! Shortcut layouts: whole mappings as files to choose between.
//!
//! A layout only describes the differences from what it extends:
//!
//! ```jsonc
//! {
//!   "name": "Compact",
//!   "description": "Shortcuts for small keyboards",
//!   "extends": "default",                             // optional; without it the base applies
//!   "keybindings": [
//!     { "key": "f9", "command": "app.run" },         // binds anew or replaces
//!     { "key": "ctrl+f5", "command": "-app.run" }    // "-" removes a binding
//!   ]
//! }
//! ```
//!
//! The order: base (core plus registered extras), on top of it the chosen layout (with `extends`
//! the extended one first), on top of that the user's file. A layout skips commands that do not
//! exist without a message.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::keymap::{Keymap, Source};

/// Where a layout comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutSource {
    /// Shipped with the program.
    Builtin,
    /// A file in the folder of custom layouts.
    User(PathBuf),
}

/// A shortcut layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Identifier (file name without `.json`), for example `compact`.
    pub id: String,
    /// Name for display.
    pub name: String,
    pub description: String,
    /// The layout this one extends; without it, the base.
    pub extends: Option<String>,
    pub source: LayoutSource,
    entries: String,
    count: usize,
}

/// Is this a valid identifier (lowercase letters, digits, `-`, `_`, `.`)?
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

impl Layout {
    /// Reads a layout strictly: an error in the structure or in an entry is an error.
    pub fn parse(id: &str, json: &str, source: LayoutSource) -> Result<Layout, String> {
        if !valid_id(id) {
            return Err(format!(
                "\"{id}\" is not a valid identifier (allowed: lowercase letters, digits, - _ .)"
            ));
        }
        let value: Value = serde_json::from_str(&kit_jsonc::to_json(json))
            .map_err(|e| format!("not readable: {e}"))?;
        let Value::Object(map) = value else {
            return Err("expected an object with \"keybindings\"".to_owned());
        };
        let text = |key: &str| -> Result<Option<String>, String> {
            match map.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) => Ok(Some(s.clone())),
                Some(_) => Err(format!("\"{key}\" expects a string")),
            }
        };
        let Some(Value::Array(list)) = map.get("keybindings") else {
            return Err("the field \"keybindings\" is missing or not a list".to_owned());
        };
        let entries = serde_json::to_string(list).expect("serializable");
        let count = Keymap::check_entries(&entries)?;
        let extends = text("extends")?.filter(|e| !e.trim().is_empty());
        if extends.as_deref() == Some(id) {
            return Err("a layout cannot extend itself".to_owned());
        }
        Ok(Layout {
            id: id.to_owned(),
            name: text("name")?
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| id.to_owned()),
            description: text("description")?.unwrap_or_default(),
            extends,
            source,
            entries,
            count,
        })
    }

    /// The entries as a JSON list (for applying to a mapping).
    pub fn entries_json(&self) -> &str {
        &self.entries
    }

    /// How many entries the layout has.
    pub fn entry_count(&self) -> usize {
        self.count
    }

    /// A custom layout (file in the user's folder)?
    pub fn is_user(&self) -> bool {
        matches!(self.source, LayoutSource::User(_))
    }

    /// The file text for a layout built from name, description, parent layout and entries.
    pub fn to_file_text(
        name: &str,
        description: &str,
        extends: Option<&str>,
        entries_json: &str,
    ) -> String {
        let entries: Value =
            serde_json::from_str(entries_json).unwrap_or_else(|_| Value::Array(Vec::new()));
        let mut object = serde_json::Map::new();
        object.insert("name".into(), name.into());
        if !description.is_empty() {
            object.insert("description".into(), description.into());
        }
        if let Some(e) = extends {
            object.insert("extends".into(), e.into());
        }
        object.insert("keybindings".into(), entries);
        serde_json::to_string_pretty(&Value::Object(object)).expect("serializable") + "\n"
    }
}

/// The built-in layouts. `default` is the base without changes.
pub fn builtin_layouts() -> Vec<Layout> {
    const FILES: &[(&str, &str)] = &[("default", include_str!("../layouts/default.json"))];
    FILES
        .iter()
        .map(|(id, text)| {
            Layout::parse(id, text, LayoutSource::Builtin)
                .unwrap_or_else(|e| panic!("built-in layout {id}: {e}"))
        })
        .collect()
}

/// Reads the custom layouts from a folder (`*.json`, ordered by file name). The identifier is the
/// file name without `.json`. Files that cannot be read and identifiers that already exist
/// (`taken`, for example the built-in ones) are returned as messages; the rest apply.
pub fn load_user_layouts(dir: &Path, taken: &[&str]) -> (Vec<Layout>, Vec<String>) {
    let mut layouts: Vec<Layout> = Vec::new();
    let mut problems = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    for path in files {
        let id = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let shown = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if taken.contains(&id.as_str()) || layouts.iter().any(|l| l.id == id) {
            problems.push(format!(
                "{shown}: the identifier \"{id}\" already exists; rename the file"
            ));
            continue;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                problems.push(format!("{shown}: {e}"));
                continue;
            }
        };
        match Layout::parse(&id, &text, LayoutSource::User(path.clone())) {
            Ok(layout) => layouts.push(layout),
            Err(e) => problems.push(format!("{shown}: {e}")),
        }
    }
    (layouts, problems)
}

impl Keymap {
    /// The mapping for a layout: the base, on top of it the layout (with `extends` the extended one
    /// first). The layout's bindings count as defaults (`Source::Default`). Errors: unknown layout,
    /// unknown extended layout, cycle. Messages about individual entries come as the second value.
    pub fn with_layout(
        base: &Keymap,
        layouts: &[Layout],
        id: &str,
    ) -> Result<(Keymap, Vec<String>), String> {
        let mut chain: Vec<&Layout> = Vec::new();
        let mut next = Some(id.to_owned());
        while let Some(current) = next {
            if let Some(pos) = chain.iter().position(|l| l.id == current) {
                let mut names: Vec<&str> = chain[pos..].iter().map(|l| l.id.as_str()).collect();
                names.push(&current);
                return Err(format!(
                    "The layouts extend each other in a cycle: {}",
                    names.join(" -> ")
                ));
            }
            let layout =
                layouts
                    .iter()
                    .find(|l| l.id == current)
                    .ok_or_else(|| match chain.last() {
                        Some(child) => format!(
                            "The layout \"{}\" extends \"{current}\", which does not exist",
                            child.id
                        ),
                        None => format!("The layout \"{current}\" does not exist"),
                    })?;
            next = layout.extends.clone();
            chain.push(layout);
        }
        let mut map = base.clone();
        let mut problems = Vec::new();
        for layout in chain.iter().rev() {
            problems.extend(
                map.apply_entries(layout.entries_json(), Source::Default)
                    .into_iter()
                    .map(|e| format!("Layout {}: {e}", layout.name)),
            );
        }
        Ok((map, problems))
    }
}
