use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::provider::Provider;

/// The version of the file; a newer one is never overwritten.
pub const VERSION: u32 = 1;

/// How many older copies of the file are kept.
const GENERATIONS: usize = 3;

/// What the user changed: which provider serves which capability, and their own providers or
/// changed commands. Only differences from the built-in providers are kept, so that a new
/// built-in provider reaches the user with the next version of the application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    /// Capability to provider id. A capability without an entry uses the first installed one.
    #[serde(default)]
    pub choices: BTreeMap<String, String>,
    #[serde(default)]
    pub providers: Vec<Provider>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: VERSION,
            choices: BTreeMap::new(),
            providers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    /// Not JSON of the expected shape.
    Damaged,
    /// Written by a newer version: use the defaults and do not save over it.
    TooNew,
}

impl Config {
    pub fn from_json(text: &str) -> Result<Self, ConfigError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|_| ConfigError::Damaged)?;
        let version = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .ok_or(ConfigError::Damaged)?;
        if version > u64::from(VERSION) {
            return Err(ConfigError::TooNew);
        }
        serde_json::from_value(value).map_err(|_| ConfigError::Damaged)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// The file with the settings.
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the file. Without a usable file the result is the default; a damaged file is kept
    /// as a copy, and `may_save` is `false` for one of a newer version.
    pub fn load(&self) -> (Config, bool) {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return (Config::default(), true);
        };
        match Config::from_json(&text) {
            Ok(config) => (config, true),
            Err(ConfigError::TooNew) => (Config::default(), false),
            Err(ConfigError::Damaged) => {
                kit_session::keep_unusable(&self.path);
                (Config::default(), true)
            }
        }
    }

    /// Writes the file so that a crash leaves the old or the new one.
    pub fn save(&self, config: &Config) -> std::io::Result<()> {
        kit_session::write_text(&self.path, &config.to_json(), GENERATIONS)
    }
}
