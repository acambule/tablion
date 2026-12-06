use std::collections::HashSet;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::model::{Slot, TabId, Workspaces};

/// The version of the saved form. Raise it when the form changes in a way old code cannot read.
pub const SCHEMA: u32 = 1;

/// Why a saved state could not be used. The caller should keep the file (rename it) and must not
/// overwrite it with a default state.
#[derive(Debug)]
pub enum LoadError {
    /// Not JSON, or not of this shape.
    Unreadable(String),
    /// Written by a newer version of the program.
    TooNew(u32),
    /// Readable, but breaks a rule (a tab id twice, no group, panes missing).
    Invalid(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(e) => write!(f, "unreadable: {e}"),
            Self::TooNew(v) => write!(f, "schema {v} is newer than {SCHEMA}"),
            Self::Invalid(e) => write!(f, "invalid: {e}"),
        }
    }
}

impl std::error::Error for LoadError {}

#[derive(Serialize)]
struct Out<'a, T> {
    schema: u32,
    state: &'a Workspaces<T>,
}

#[derive(Deserialize)]
struct Version {
    schema: u32,
}

#[derive(Deserialize)]
struct In<T> {
    state: Workspaces<T>,
}

impl<T: Serialize> Workspaces<T> {
    /// The state as JSON text, with the schema version.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&Out {
            schema: SCHEMA,
            state: self,
        })
        .unwrap_or_default()
    }
}

impl<T: DeserializeOwned> Workspaces<T> {
    /// Reads a state. Small damage is repaired (a shown tab or pane that does not exist); damage
    /// to the structure is an error.
    pub fn from_json(text: &str) -> Result<Self, LoadError> {
        let v: Version =
            serde_json::from_str(text).map_err(|e| LoadError::Unreadable(e.to_string()))?;
        if v.schema > SCHEMA {
            return Err(LoadError::TooNew(v.schema));
        }
        let mut state = serde_json::from_str::<In<T>>(text)
            .map_err(|e| LoadError::Unreadable(e.to_string()))?
            .state;
        state.repair()?;
        Ok(state)
    }
}

impl<T> Workspaces<T> {
    fn repair(&mut self) -> Result<(), LoadError> {
        if self.groups.is_empty() {
            return Err(LoadError::Invalid("no group".into()));
        }
        let mut tabs = HashSet::new();
        let mut groups = HashSet::new();
        for g in &mut self.groups {
            if !groups.insert(g.id) {
                return Err(LoadError::Invalid(format!("group {} twice", g.id.0)));
            }
            if g.panes.len() != Slot::COUNT {
                return Err(LoadError::Invalid(format!(
                    "group {} has {} panes",
                    g.id.0,
                    g.panes.len()
                )));
            }
            if !g.split.shows(g.active) {
                g.active = Slot(0);
            }
            for pane in &mut g.panes {
                for t in &pane.tabs {
                    if !tabs.insert(t.id) {
                        return Err(LoadError::Invalid(format!("tab {} twice", t.id.0)));
                    }
                }
                // Pinned tabs first: a stable partition repairs a wrong order.
                if pane.pinned_count() != pane.tabs.iter().filter(|t| t.pinned).count() {
                    let (mut pinned, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut pane.tabs)
                        .into_iter()
                        .partition(|t| t.pinned);
                    pinned.extend(rest);
                    pane.tabs = pinned;
                }
                if pane.active.is_none_or(|a| pane.index_of(a).is_none()) {
                    pane.active = pane.tabs.first().map(|t| t.id);
                }
            }
        }
        if self.group(self.active).is_none()
            && let Some(g) = self.groups.first()
        {
            self.active = g.id;
        }
        // Ids that were handed out must never be handed out again.
        let max_tab = tabs.iter().map(|t: &TabId| t.0).max().unwrap_or(0);
        self.next_tab = self.next_tab.max(max_tab + 1);
        let max_group = self.groups.iter().map(|g| g.id.0).max().unwrap_or(0);
        self.next_group = self.next_group.max(max_group + 1);
        Ok(())
    }
}
