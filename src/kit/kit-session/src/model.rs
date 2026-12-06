use std::collections::BTreeMap;
use std::path::PathBuf;

use kit_layout::DockLayout;
use serde::{Deserialize, Serialize};

/// Version of the file format. Sessions of a newer version are not read.
pub const VERSION: u32 = 1;

/// Position and size of the main window.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub width: f32,
    pub height: f32,
    /// Position; it does not exist under Wayland.
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub maximized: bool,
}

/// The arrangement of the main window: what the user changes by dragging and clicking and
/// expects to find again. Every field is optional; a missing one keeps the default of the
/// application.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSession {
    /// Panels in the sidebars, the center and the bottom area, with sizes and splits.
    pub layout: Option<DockLayout>,
    pub bar_visible: Option<bool>,
    pub sidebar_visible: Option<bool>,
    pub sidebar_width: Option<f32>,
    /// The view of the primary sidebar.
    pub sidebar_view: Option<String>,
    pub status_bar: Option<bool>,
    /// The size the user gave the dialog "Settings" (width, height in points).
    pub settings_size: Option<(f32, f32)>,
    /// What the modules remember, by module id. The session does not interpret it.
    pub modules: BTreeMap<String, serde_json::Value>,
}

/// What applies to the whole program, independent of the workspace.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalSession {
    pub version: u32,
    pub window: Option<WindowGeometry>,
    /// The arrangement of the main window.
    pub ui: UiSession,
    /// The workspace that was open last and is reopened on start without further arguments.
    pub last_workspace: Option<PathBuf>,
    /// The color scheme chosen in the menu.
    pub theme: Option<String>,
    /// The UI language chosen in the menu (`en`, `de`); `None` follows the system.
    pub language: Option<String>,
    /// The folder the user opened (applies when no workspace can be found).
    pub folder: Option<PathBuf>,
    /// Recently opened workspaces, newest first.
    pub recent: Vec<PathBuf>,
    /// Recently opened files, newest first.
    pub recent_files: Vec<PathBuf>,
}

/// Puts `path` at the front of the list (an existing entry moves to the front) and truncates the
/// list to `max` entries.
pub fn remember_recent(list: &mut Vec<PathBuf>, path: &std::path::Path, max: usize) {
    list.retain(|p| p != path);
    if max > 0 {
        list.insert(0, path.to_owned());
    }
    list.truncate(max);
}

/// An open item (tab) of a workspace. The session does not interpret `kind` and `state`; feature
/// crates (editors, lists, histories, ...) store whatever they need to restore the tab.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenItem {
    /// Identifier of the item; matches the panel id in the dock layout.
    pub id: String,
    /// What kind of item it is (defined by the feature crate).
    pub kind: String,
    /// Free-form state of the item.
    pub state: serde_json::Value,
}

/// What applies to one workspace.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceSession {
    pub version: u32,
    pub root: PathBuf,
    /// Arrangement of the panels and tabs.
    pub layout: Option<DockLayout>,
    /// The open items, in tab order.
    pub open_items: Vec<OpenItem>,
    /// Id of the active item.
    pub active: Option<String>,
    /// State of the bars as the user last set them.
    pub status_bar: Option<bool>,
    pub menu_bar: Option<bool>,
    /// Side bar: visible and width in points.
    pub sidebar_visible: Option<bool>,
    pub sidebar_width: Option<f32>,
    /// The bottom area: visible, height, tabs (ids) and the active one.
    pub bottom: Option<BottomSession>,
}

/// State of the bottom area of a workspace.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BottomSession {
    pub visible: bool,
    pub height: f32,
    pub panels: Vec<String>,
    pub active: Option<String>,
}

impl GlobalSession {
    pub fn new() -> Self {
        Self {
            version: VERSION,
            ..Self::default()
        }
    }
}

impl WorkspaceSession {
    pub fn new(root: PathBuf) -> Self {
        Self {
            version: VERSION,
            root,
            ..Self::default()
        }
    }
}
