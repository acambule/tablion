//! The path bar above a folder: crumbs with menus of their subfolders, an overflow menu for long
//! paths, and a text field with completion (`Ctrl+L`) for typing a path.
//!
//! The bar reads folders by itself (in the background, through `kit-fs`) and reports where the
//! user wants to go ([`PathBarEvent`]); it opens nothing.

mod crumbs;
mod pathbar;

pub use crumbs::{Crumb, common_prefix, crumbs, hidden_count, matching, split_typed};
pub use pathbar::{PathBar, PathBarEvent};

/// Registers the texts of this crate with `kit-i18n`. Call it once at start-up.
pub fn register_catalogs() {
    use kit_app::Language;
    kit_app::kit_i18n::register(Language::En, EN).expect("built-in catalog is valid");
    kit_app::kit_i18n::register(Language::De, DE).expect("built-in catalog is valid");
}

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");
