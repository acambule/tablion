//! Choosing any icon: the icons of the desktop's icon themes, the icons of the application, of
//! the icon packs and the user's own picture files.
//!
//! What is chosen is a *value*, a string an application can store: the name of an icon of the
//! application or `"pack:icon"` of a pack (see [`kit_icons`]), the name of an icon of the current
//! theme, or the path of a picture file (SVG or PNG). [`paint`] draws any of them.
//!
//! An icon can have a color of its own, see [`IconPicker::with_color`] and [`color_of`].
//!
//! [`IconPicker`] is the dialog. Nothing is read on the window thread: a thread of its own lists
//! the themes and loads the pictures.

mod color;
mod field;
mod picker;
mod source;
mod store;

pub use color::color_of;
pub use field::{ICON_BUTTON, icon_button, icon_button_in};
pub use picker::{IconPicker, Outcome};
pub use store::paint;

use kit_app::kit_i18n::{self, Language};

/// Registers the texts of the dialog.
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
