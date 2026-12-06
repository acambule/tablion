//! The explorer module: the tree of a folder in the primary sidebar. An application switches it
//! on by returning [`ExplorerModule`] from `Application::modules`.
//!
//! The explorer shows and changes files but does not display them: it asks for a file to be
//! opened (`Application::open_file`) and reports what was renamed or deleted
//! (`Application::file_changed`).

mod chrome;
mod dragdrop;
mod format;
mod grid;
mod history;
mod module;
mod rename;
mod selection;
mod table;
mod text;
mod view;

pub use format::{date_text, deleted_text, kind_text, size_text};
pub use grid::{GridMode, GridState};
pub use history::History;
pub use module::ExplorerModule;
pub use selection::{Mods, Selection, TypeAhead};
pub use table::{Column, MAX_ZOOM, MIN_ZOOM, TableEvent, TableState};

/// Registers the texts of this crate with `kit-i18n`, for an application that uses the table
/// without the explorer module (the module brings the texts itself). Call it once at start-up.
pub fn register_catalogs() {
    use kit_app::Language;
    kit_dnd::register_catalogs();
    kit_app::kit_i18n::register(Language::En, EN).expect("built-in catalog is valid");
    kit_app::kit_i18n::register(Language::De, DE).expect("built-in catalog is valid");
}

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");

#[cfg(test)]
mod tests;
