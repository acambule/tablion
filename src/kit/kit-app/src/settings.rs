//! Reading and writing the user settings.

use std::path::Path;

use kit_settings::{Layer, set_setting, template, user_settings_path};

/// The user layer of the settings; problems in the file are printed and the entries left out.
pub(crate) fn load_user(config_dir: Option<&Path>) -> Layer {
    let Some(dir) = config_dir else {
        return Layer::default();
    };
    let (layer, problems) = Layer::load(&user_settings_path(dir), "user");
    for problem in problems {
        tracing::warn!("settings: {problem}");
    }
    layer
}

/// Writes one setting into a user settings file; a missing file is created from the template, a
/// file that cannot be read or is not valid is left alone.
pub(crate) fn write_setting(
    path: &Path,
    key: &str,
    value: &serde_json::Value,
) -> Result<(), String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => template("User settings"),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let changed = set_setting(&text, key, value)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, changed).map_err(|e| format!("{}: {e}", path.display()))
}
