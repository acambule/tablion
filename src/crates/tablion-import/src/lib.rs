//! The session of the Python version (`session.json`, `version: 1`) as groups of the new one.
//!
//! The file has a default group (`group0`) and a list of `groups`. Each has up to four panes
//! (`pane`, `secondary_pane`, `tertiary_pane`, `quaternary_pane`), a split mode (`single`,
//! `2-split`, `4-split`) and tabs. Remote tabs are left out. The scroll position is left out,
//! too: it was a bar value of the old toolkit and means nothing here.

use std::path::PathBuf;

pub mod setup;

use kit_workspaces::{Place, Slot, Split};
use serde_json::Value;
use tablion_core::{Groups, TabState};

/// Why a file could not be read.
#[derive(Debug, PartialEq, Eq)]
pub enum ImportError {
    NotJson(String),
    /// Not a session of the old version, or one of a version this does not know.
    NotASession,
    /// A bundle of this version that cannot be used (a newer one, or damaged).
    Bundle(String),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotJson(e) => write!(f, "not JSON: {e}"),
            Self::NotASession => f.write_str("not a session of Tablion"),
            Self::Bundle(e) => f.write_str(e),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportedTab {
    pub state: TabState,
    pub pinned: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportedPane {
    pub tabs: Vec<ImportedTab>,
    /// Position of the shown tab in `tabs`.
    pub active: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImportedGroup {
    /// `None` for the default group and for groups that had no name.
    pub name: Option<String>,
    pub split: Split,
    /// Four panes, in slot order.
    pub panes: Vec<ImportedPane>,
    /// Whether the group is worth importing without being asked: not the empty placeholder
    /// the old version keeps as its default group.
    pub default_selected: bool,
}

impl ImportedGroup {
    pub fn tab_count(&self) -> usize {
        self.panes.iter().map(|p| p.tabs.len()).sum()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub groups: Vec<ImportedGroup>,
    /// The group that was shown, as a position in `groups`.
    pub active: Option<usize>,
    /// Tabs that were left out because they were not local.
    pub skipped: usize,
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_owned)
}

fn tab(v: &Value, skipped: &mut usize) -> Option<ImportedTab> {
    let local = |loc: &Value| {
        loc.get("kind")
            .and_then(Value::as_str)
            .is_none_or(|k| k == "local")
    };
    if !v.get("location").is_none_or(local) {
        *skipped += 1;
        return None;
    }
    let path = PathBuf::from(text(v, "path").filter(|p| !p.is_empty())?);
    let mut state = TabState::new(path);
    state.back = v
        .get("history")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|loc| local(loc))
        .filter_map(|loc| text(loc, "path"))
        .map(PathBuf::from)
        .collect();
    let keep = state.back.len().saturating_sub(100);
    state.back.drain(..keep);
    state.view = match v.get("view_mode").and_then(Value::as_str) {
        Some("icons") => "icons",
        Some("list" | "compact") => "compact",
        _ => "details",
    }
    .to_owned();
    if let Some(percent) = v.get("icon_zoom_percent").and_then(Value::as_f64) {
        state.zoom = (percent as f32 / 100.0).clamp(0.5, 3.0);
    }
    state.selected = v
        .get("selected_paths")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(PathBuf::from)
        .collect();
    Some(ImportedTab {
        state,
        pinned: v.get("pinned").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn pane(v: Option<&Value>, skipped: &mut usize) -> ImportedPane {
    let Some(v) = v else {
        return ImportedPane::default();
    };
    let raw = v
        .get("tabs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let wanted = v
        .get("active_tab_index")
        .and_then(Value::as_u64)
        .map(|i| i as usize);
    let mut tabs = Vec::new();
    let mut active = 0;
    for (i, t) in raw.iter().enumerate() {
        if let Some(t) = tab(t, skipped) {
            if Some(i) == wanted {
                active = tabs.len();
            }
            tabs.push(t);
        }
    }
    ImportedPane { tabs, active }
}

fn group(v: &Value, is_default: bool, skipped: &mut usize) -> ImportedGroup {
    let split = match v.get("split_mode").and_then(Value::as_str) {
        Some("2-split") => Split::Two,
        Some("4-split") => Split::Four,
        _ => Split::One,
    };
    let keys = ["pane", "secondary_pane", "tertiary_pane", "quaternary_pane"];
    let panes: Vec<ImportedPane> = keys.iter().map(|k| pane(v.get(*k), skipped)).collect();
    let name = text(v, "title")
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty());
    let tabs: usize = panes.iter().map(|p| p.tabs.len()).sum();
    ImportedGroup {
        name,
        split,
        panes,
        default_selected: !is_default || tabs > 1,
    }
}

/// Reads a session file: a bundle of this version (`tablion-session`), an exported bundle of
/// the old version (`tablion-session-bundle`, its session inside) or the `session.json` of the
/// old version itself.
pub fn read(json: &str) -> Result<Imported, ImportError> {
    match tablion_core::bundle::read(json) {
        Ok(Some(groups)) => return Ok(from_groups(&groups)),
        Ok(None) => {}
        Err(tablion_core::bundle::BundleError::NotJson(e)) => return Err(ImportError::NotJson(e)),
        Err(e) => return Err(ImportError::Bundle(e.to_string())),
    }
    let v: Value = serde_json::from_str(json).map_err(|e| ImportError::NotJson(e.to_string()))?;
    // The old bundle wraps the session; a session without the wrapper is read as it is.
    if v.get("format").and_then(Value::as_str) == Some("tablion-session-bundle") {
        return match v.get("session") {
            Some(session) if session.is_object() => read_legacy(session),
            _ => Err(ImportError::NotASession),
        };
    }
    read_legacy(&v)
}

/// The groups of this version as something that can be chosen from and put in.
fn from_groups(groups: &Groups) -> Imported {
    let imported: Vec<ImportedGroup> = groups
        .groups()
        .iter()
        .map(|g| ImportedGroup {
            name: Some(g.name.clone()).filter(|n| !n.is_empty()),
            split: g.split,
            panes: g
                .panes
                .iter()
                .map(|p| ImportedPane {
                    tabs: p
                        .tabs
                        .iter()
                        .map(|t| ImportedTab {
                            state: t.data.clone(),
                            pinned: t.pinned,
                        })
                        .collect(),
                    active: p.active.and_then(|a| p.index_of(a)).unwrap_or(0),
                })
                .collect(),
            default_selected: true,
        })
        .collect();
    let active = groups
        .groups()
        .iter()
        .position(|g| g.id == groups.active_id());
    Imported {
        groups: imported,
        active,
        skipped: 0,
    }
}

/// Reads the session of the old version (`session.json`, `version: 1`).
fn read_legacy(v: &Value) -> Result<Imported, ImportError> {
    if v.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(ImportError::NotASession);
    }
    let mut skipped = 0;
    let mut groups = Vec::new();
    if let Some(zero) = v.get("group0").filter(|z| z.is_object()) {
        // An old file may have the tabs of the default group directly in `group0`.
        let zero = if zero.get("tabs").is_some() {
            serde_json::json!({ "pane": zero })
        } else {
            zero.clone()
        };
        groups.push(group(&zero, true, &mut skipped));
    }
    for g in v
        .get("groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        groups.push(group(g, false, &mut skipped));
    }
    // The old index counts the default group as 0.
    let active = v
        .get("active_group_index")
        .and_then(Value::as_u64)
        .map(|i| i as usize)
        .filter(|i| *i < groups.len());
    Ok(Imported {
        groups,
        active,
        skipped,
    })
}

/// Reads a `session.json` from disk. Call it from a background task.
pub fn read_file(path: &std::path::Path) -> Result<Imported, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    read(&text).map_err(|e| e.to_string())
}

/// What to do with the groups that are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The imported groups come behind the existing ones.
    Append,
    /// The imported groups take the place of the existing ones.
    Replace,
}

/// Puts the chosen groups (`chosen[i]` for `imported.groups[i]`) into `groups`. Groups without a
/// name get one from `name` (called with the number of the group). Returns how many groups and
/// tabs came in; nothing changes if no group is chosen or a chosen group has no tab.
pub fn apply(
    groups: &mut Groups,
    imported: &Imported,
    chosen: &[bool],
    mode: Mode,
    mut name: impl FnMut(usize) -> String,
) -> (usize, usize) {
    let picked: Vec<(usize, &ImportedGroup)> = imported
        .groups
        .iter()
        .enumerate()
        .filter(|(i, g)| chosen.get(*i).copied().unwrap_or(false) && g.tab_count() > 0)
        .collect();
    if picked.is_empty() {
        return (0, 0);
    }
    let before = groups.active_id();
    let mut result = match mode {
        Mode::Replace => None,
        Mode::Append => Some(groups.clone()),
    };
    let mut target = result.take().unwrap_or_else(|| {
        // A new set: the first group is made by `new`, so it needs its name now.
        Groups::new(String::new(), "")
    });
    let mut active = None;
    let mut tabs = 0;
    for (n, (i, g)) in picked.iter().enumerate() {
        let label = g.name.clone().unwrap_or_else(|| name(n + 1));
        let id = if mode == Mode::Replace && n == 0 {
            let first = target.active_id();
            let _ = target.rename_group(first, label, "");
            first
        } else {
            target.add_group(label, "")
        };
        let _ = target.set_split(id, g.split);
        for (s, p) in g.panes.iter().enumerate() {
            let slot = Slot(s as u8);
            let mut ids = Vec::new();
            for t in &p.tabs {
                let place = Place {
                    group: id,
                    slot,
                    index: usize::MAX,
                };
                if let Ok(tab) = target.open_tab(place, t.state.clone()) {
                    if t.pinned {
                        let _ = target.set_pinned(tab, true);
                    }
                    ids.push(tab);
                    tabs += 1;
                }
            }
            // Pinning moves tabs to the front, so the shown one is found by its id.
            if let (Some(shown), Some(pane)) = (
                ids.get(p.active).or(ids.first()),
                target.group_mut(id).and_then(|g| g.pane_mut(slot)),
            ) {
                pane.active = Some(*shown);
            }
        }
        if imported.active == Some(*i) {
            active = Some(id);
        }
    }
    match (mode, active) {
        (_, Some(id)) => {
            let _ = target.activate_group(id);
        }
        (Mode::Append, None) => {
            let _ = target.activate_group(before);
        }
        (Mode::Replace, None) => {}
    }
    *groups = target;
    (picked.len(), tabs)
}

#[cfg(test)]
mod setup_tests;
#[cfg(test)]
mod tests;
