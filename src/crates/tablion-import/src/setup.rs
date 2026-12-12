//! The sidebar (`navigator.json`) and the settings (`editor_settings.json`) of the Python
//! version, as a sidebar and as settings of this one. Like the session, they are only read:
//! the old files stay as they are. What has no counterpart here (remote entries, Office on the
//! web, columns of the old tree) is left out and counted.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tablion_core::Places;

/// What was taken from the old files.
#[derive(Debug, Default)]
pub struct Setup {
    /// The sidebar, if there was a file with one.
    pub places: Option<Places>,
    /// How many folders of the user came into the favorites.
    pub favorites: usize,
    /// How many folders of the old "Cloud" came into the remote group.
    pub remote: usize,
    /// Settings as key and value, if there was a file with them.
    pub settings: Option<Vec<(String, Value)>>,
    /// Entries and settings that this version has no use for.
    pub left_out: usize,
}

/// Where the old version kept its files (`~/.config/Tablion/Tablion`).
pub fn legacy_config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/"));
    base.join("Tablion").join("Tablion")
}

/// Reads the two files of the old version in `dir` on the calling thread (call it from a task).
/// A file that is not there is skipped; one that cannot be used is an error naming it.
pub fn read_dir(dir: &Path) -> Result<Setup, String> {
    let mut setup = Setup::default();
    let read = |name: &str| match std::fs::read_to_string(dir.join(name)) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{name}: {e}")),
    };
    if let Some(text) = read("navigator.json")? {
        let (places, folders, left_out) =
            places_from_navigator(&text).map_err(|e| format!("navigator.json: {e}"))?;
        setup.places = Some(places);
        (setup.favorites, setup.remote) = folders;
        setup.left_out += left_out;
    }
    if let Some(text) = read("editor_settings.json")? {
        let (settings, left_out) =
            settings_from_editor(&text).map_err(|e| format!("editor_settings.json: {e}"))?;
        setup.settings = Some(settings);
        setup.left_out += left_out;
    }
    Ok(setup)
}

/// The names the old version gave to the folders of the system; an entry with another name was
/// renamed by the user.
const DEFAULT_NAMES: &[&str] = &[
    "home",
    "trash",
    "desktop",
    "documents",
    "downloads",
    "music",
    "pictures",
    "videos",
    "persönlicher ordner",
    "papierkorb",
    "arbeitsfläche",
    "dokumente",
    "musik",
    "bilder",
];

fn target_of(token: &str) -> Option<&'static str> {
    Some(match token.trim().to_lowercase().as_str() {
        "home" => "home",
        "trash" => "trash",
        "desktop" => "desktop",
        "documents" => "documents",
        "downloads" => "downloads",
        "music" => "music",
        "pictures" => "pictures",
        "videos" => "videos",
        _ => return None,
    })
}

/// The sidebar of the old version: its system places stay places (in its order, with what the
/// user hid or renamed), the folders of "Cloud" go to the remote group and the other folders of
/// the user become the favorites. Returns the sidebar, the numbers of favorites and of remote
/// folders, and the number of entries left out.
pub fn places_from_navigator(text: &str) -> Result<(Places, (usize, usize), usize), String> {
    let data: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let groups = data
        .get("groups")
        .and_then(Value::as_array)
        .ok_or("not a sidebar")?;
    let mut system = Vec::new();
    let mut favorites: Vec<Vec<Value>> = Vec::new();
    let mut remote: Vec<Value> = Vec::new();
    let (mut remote_open, mut remote_hidden) = (true, false);
    let mut seen: Vec<String> = Vec::new();
    let (mut places_open, mut drives_open) = (true, true);
    let (mut places_hidden, mut drives_hidden) = (false, false);
    let mut left_out = 0;
    for group in groups {
        let name = group
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        let active = group.get("active").and_then(Value::as_bool).unwrap_or(true);
        let expanded = group
            .get("expanded")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if matches!(name.as_str(), "drives" | "laufwerke")
            || group.get("dynamic").and_then(Value::as_str) == Some("system-drives")
        {
            (drives_open, drives_hidden) = (expanded, !active);
            continue;
        }
        let places = matches!(name.as_str(), "places" | "orte");
        if places {
            (places_open, places_hidden) = (expanded, !active);
        }
        let cloud = name == "cloud";
        if cloud {
            (remote_open, remote_hidden) = (expanded, !active);
        }
        let mut customs = Vec::new();
        for entry in group
            .get("entries")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let hidden = !entry.get("active").and_then(Value::as_bool).unwrap_or(true);
            let label = entry
                .get("label")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|l| !l.is_empty());
            let source = entry
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or("system");
            let mut out = serde_json::Map::new();
            if hidden {
                out.insert("hidden".into(), json!(true));
            }
            match (source, entry.get("path").and_then(Value::as_str)) {
                ("custom", Some(path)) if path.starts_with('/') => {
                    if seen.iter().any(|p| p == path) {
                        continue;
                    }
                    seen.push(path.to_owned());
                    out.insert("target".into(), json!({"kind": "path", "path": path}));
                    let base = Path::new(path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default();
                    if let Some(label) = label.filter(|l| *l != base) {
                        out.insert("label".into(), json!(label));
                    }
                    customs.push(Value::Object(out));
                }
                ("system", _) => {
                    let token = entry
                        .get("dynamic")
                        .and_then(Value::as_str)
                        .and_then(target_of);
                    let Some(kind) = token else {
                        left_out += 1;
                        continue;
                    };
                    out.insert("target".into(), json!({ "kind": kind }));
                    if let Some(label) =
                        label.filter(|l| !DEFAULT_NAMES.contains(&l.to_lowercase().as_str()))
                    {
                        out.insert("label".into(), json!(label));
                    }
                    system.push(Value::Object(out));
                }
                // Remote entries, and folders that are not absolute.
                _ => left_out += 1,
            }
        }
        if cloud {
            remote.append(&mut customs);
        } else if !customs.is_empty() {
            favorites.push(customs);
        }
    }
    let mut chosen = Vec::new();
    for (i, mut part) in favorites.into_iter().enumerate() {
        if i > 0 && !chosen.is_empty() {
            chosen.push(json!({}));
        }
        chosen.append(&mut part);
    }
    let folders = |list: &[Value]| list.iter().filter(|e| e.get("target").is_some()).count();
    let counts = (folders(&chosen), folders(&remote));
    let file = json!({
        "version": 2,
        "groups": [
            {"kind": "places", "expanded": places_open, "hidden": places_hidden, "entries": system},
            {"kind": "favorites", "expanded": true, "entries": chosen},
            {"kind": "remote", "expanded": remote_open, "hidden": remote_hidden, "entries": remote},
            {"kind": "drives", "expanded": drives_open, "hidden": drives_hidden, "entries": []},
        ],
    });
    let places = Places::from_json(&file.to_string()).map_err(|_| "not a usable sidebar")?;
    Ok((places, counts, left_out))
}

const CHOICES: &[(&str, &[&str])] = &[
    ("application_double_click_behavior", &["start", "edit"]),
    ("group_creation_behavior", &["default_tab", "copy_tabs"]),
    (
        "middle_click_new_tab_behavior",
        &["background", "foreground"],
    ),
];
const FLAGS: &[&str] = &["show_group_tab_close_icons", "show_file_tab_close_icons"];
/// What the old file holds that this version does not use.
const UNUSED: &[&str] = &[
    "show_hidden_files",
    "visible_file_tree_columns",
    "remote_enabled",
    "remote_open_rules",
    "local_office_web_editing_enabled",
    "local_office_web_connection_id",
    "local_office_web_temp_folder",
    "treat_dot_entries_as_hidden_remote",
    "settings_dialog_width",
    "settings_dialog_height",
];

/// The settings of the old version as settings of this one (same names, except the language).
/// Only values the old version could have written are taken. Returns them and the number of
/// settings that have no counterpart.
pub fn settings_from_editor(text: &str) -> Result<(Vec<(String, Value)>, usize), String> {
    let data: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let object = data.as_object().ok_or("not settings")?;
    let mut settings = Vec::new();
    for (key, allowed) in CHOICES {
        if let Some(value) = object
            .get(*key)
            .and_then(Value::as_str)
            .map(|v| v.trim().to_lowercase())
            .filter(|v| allowed.contains(&v.as_str()))
        {
            settings.push(((*key).to_owned(), json!(value)));
        }
    }
    for key in FLAGS {
        if let Some(value) = object.get(*key).and_then(Value::as_bool) {
            settings.push(((*key).to_owned(), json!(value)));
        }
    }
    if let Some(editor) = object.get("tablion_editor") {
        settings.push((
            "tablion_editor".to_owned(),
            json!(editor.as_str().map(str::trim).unwrap_or_default()),
        ));
    }
    if let Some(language) = object.get("language_preference").and_then(Value::as_str) {
        let code = match language.trim().to_lowercase().as_str() {
            "system" => Some("auto"),
            "de" => Some("de"),
            "en" => Some("en"),
            _ => None,
        };
        if let Some(code) = code {
            settings.push(("window.language".to_owned(), json!(code)));
        }
    }
    let left_out = UNUSED.iter().filter(|k| object.contains_key(**k)).count();
    Ok((settings, left_out))
}
