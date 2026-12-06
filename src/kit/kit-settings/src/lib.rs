//! Settings: everything the user explicitly chooses.
//!
//! Settings live in JSON files with comments, flat and named with dots as in VS Code
//! (`"window.navigation": "ribbon"`). There are layers that override each other from weak to
//! strong:
//!
//! 1. the built-in defaults ([`schema`]),
//! 2. the user file (`~/.config/<app>/settings.json`),
//! 3. the project file (`<project>/.<app>/settings.json`).
//!
//! Anything that changes by itself while working (window size, open files, zoom, ...) does not
//! belong here but in the session (`kit-session`).

mod file_edit;
mod layer;
mod paths;
mod schema;

pub use file_edit::{remove_setting, set_setting};
pub use layer::{Layer, Problem, Resolved, resolve, resolve_value};
pub use paths::{
    app_id, config_dir, data_dir, find_project_root, project_dir_name, project_settings_path,
    register_root_markers, set_app_id, state_dir, user_settings_path,
};
pub use schema::{
    Kind, SettingDef, category, definition, register_settings, schema, template, title,
};

#[cfg(test)]
mod tests;
