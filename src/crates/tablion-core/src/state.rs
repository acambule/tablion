use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::Groups;
use crate::paths::{many, one};

/// What a tab remembers: where it is, where it has been, how it looks, what is selected.
///
/// Everything is plain data. The window turns it into a live view when the tab is shown, and
/// takes it back when the tab is hidden, so a tab that nobody looks at costs nothing but this.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabState {
    /// The places behind, oldest first.
    #[serde(with = "many")]
    pub back: Vec<PathBuf>,
    #[serde(with = "one")]
    pub folder: PathBuf,
    /// The places ahead, the next one last.
    #[serde(with = "many")]
    pub forward: Vec<PathBuf>,
    /// `details`, `icons` or `compact`.
    pub view: String,
    pub zoom: f32,
    /// `name`, `size`, `kind` or `modified`.
    pub sort_key: String,
    pub sort_descending: bool,
    pub hidden_files: bool,
    /// Titles of the columns that are hidden.
    pub hidden_columns: Vec<String>,
    /// What was selected, by path (never by position, rule R2).
    #[serde(with = "many")]
    pub selected: Vec<PathBuf>,
    /// How far the list was scrolled, in points.
    pub scroll: f32,
}

impl Default for TabState {
    fn default() -> Self {
        Self::new(PathBuf::from("/"))
    }
}

impl TabState {
    /// A tab at the start of a folder, shown the usual way.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            back: Vec::new(),
            folder,
            forward: Vec::new(),
            view: "details".to_owned(),
            zoom: 1.0,
            sort_key: "name".to_owned(),
            sort_descending: false,
            hidden_files: false,
            hidden_columns: Vec::new(),
            selected: Vec::new(),
            scroll: 0.0,
        }
    }

    /// A new tab next to this one: the same folder and the same look, no history, nothing
    /// selected.
    pub fn sibling(&self) -> Self {
        Self {
            back: Vec::new(),
            forward: Vec::new(),
            selected: Vec::new(),
            scroll: 0.0,
            ..self.clone()
        }
    }

    /// The same, in another folder.
    pub fn at(&self, folder: PathBuf) -> Self {
        Self {
            folder,
            ..self.sibling()
        }
    }

    /// Whether two states differ in something that is worth saving at once. Selection and scroll
    /// position are left out: they change all the time and are taken when the state is saved.
    pub fn same_place_and_look(&self, other: &Self) -> bool {
        Self {
            selected: Vec::new(),
            scroll: 0.0,
            ..self.clone()
        } == Self {
            selected: Vec::new(),
            scroll: 0.0,
            ..other.clone()
        }
    }
}

/// The name a tab shows for a folder: the last part, or the whole path for the root.
pub fn folder_title(folder: &Path) -> String {
    folder
        .file_name()
        .unwrap_or(folder.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// A state for the first start: one group with one tab at `start`.
pub fn fresh(group_name: &str, start: PathBuf) -> Groups {
    use kit_workspaces::{Place, Slot};
    let mut groups = Groups::new(group_name, "");
    let group = groups.active_id();
    // A new state has a group and a pane of slot 0: opening cannot be refused.
    let _ = groups.open_tab(
        Place {
            group,
            slot: Slot(0),
            index: 0,
        },
        TabState::new(start),
    );
    groups
}
