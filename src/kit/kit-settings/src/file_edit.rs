//! Changing settings in a file without touching its comments.

use serde_json::Value;

use crate::schema::definition;

/// Sets `key` to `value`. An invalid value is an error and changes nothing.
pub fn set_setting(text: &str, key: &str, value: &Value) -> Result<String, String> {
    let def = definition(key).ok_or_else(|| format!("{key} is not a known setting"))?;
    def.validate(value).map_err(|e| format!("{key}: {e}"))?;
    let json = serde_json::to_string(value).map_err(|e| e.to_string())?;
    kit_jsonc::set_member(text, &[key], &json)
}

/// Removes the setting from the file so that the value of the layer below applies again.
pub fn remove_setting(text: &str, key: &str) -> Result<String, String> {
    definition(key).ok_or_else(|| format!("{key} is not a known setting"))?;
    kit_jsonc::remove_member(text, &[key])
}
