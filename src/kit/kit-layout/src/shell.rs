use serde::{Deserialize, Serialize};

/// Configuration of the fixed elements outside the dock containers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellConfig {
    /// Classic menu bar (File, Edit, ...).
    pub menu_bar: bool,
    pub status_bar: bool,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            menu_bar: true,
            status_bar: true,
        }
    }
}

/// Complete, saveable UI configuration.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UiConfig {
    pub shell: ShellConfig,
    pub dock: crate::DockLayout,
}

impl UiConfig {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("configuration is serializable")
    }

    /// Reads and validates a saved configuration.
    pub fn from_json(json: &str) -> Result<Self, crate::DockError> {
        let cfg: Self =
            serde_json::from_str(json).map_err(|e| crate::DockError::Invalid(e.to_string()))?;
        cfg.dock.validate().map_err(crate::DockError::Invalid)?;
        Ok(cfg)
    }
}
