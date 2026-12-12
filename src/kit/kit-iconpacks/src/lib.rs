//! Icon packs of the user: added from a folder or a ZIP file, removed again, and one of them may
//! draw the interface.
//!
//! A pack is a set of SVG files. To draw the interface it also needs a mapping that says which of
//! its icons stands for which function (`mapping.jsonc`, see [`kit_icons`]); without one its icons
//! can still be chosen one by one wherever an application offers icons.
//!
//! A few well known packs can also be downloaded ([`DOWNLOADS`]), with the program `curl`; a
//! mapping for them comes along.
//!
//! [`Library`] keeps the packs in a folder shared by all applications of the kit; [`Page`] has the
//! two pages of the settings that manage them: the packs, and which icon stands for which
//! function, for one pack or as changes of the user on top of any pack.
//!
//! The functions are shown with the texts `iconfn.<function>`; an application adds those for its
//! own functions to its catalogs, else the function name is shown.

mod catalog;
mod editor;
mod library;
mod page;

pub use catalog::{DOWNLOADS, Download};
pub use library::{AddError, Info, Library, Loaded, Mapping};
pub use page::Page;

use kit_app::kit_i18n::{self, Language};

/// Registers the texts of the page.
///
/// # Panics
///
/// Never for the catalogs built into the crate (the tests read them).
pub fn register_catalogs() {
    kit_i18n::register(Language::En, EN).expect("built-in catalog is valid");
    kit_i18n::register(Language::De, DE).expect("built-in catalog is valid");
}

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");

#[cfg(test)]
mod tests;
