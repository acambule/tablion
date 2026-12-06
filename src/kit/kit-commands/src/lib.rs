//! Commands of the application: what the application can do, independent of how it is triggered.
//!
//! Menu, ribbon, key bindings and the command palette all refer to a command by its id
//! (`"app.save"`); none of them knows what the command does. The application drains a
//! [`CommandQueue`] once per frame and executes what it finds.
//!
//! * [`CommandDef`] and [`Registry`]: the known commands with category and kind.
//! * [`CORE`]: the commands every application has.
//! * [`menu`]: the default menu bar as data, built from command ids.
//! * Titles are not stored here: the title of a command is the text of the key
//!   `command.<id>` and the category the text of `category.<name>` in the catalogs of this crate
//!   (see [`register_catalogs`]).

mod command;
pub mod menu;
pub mod ribbon;

pub use command::{CORE, CommandDef, CommandQueue, CommandState, Registry};

use kit_i18n::Language;

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");

/// Registers the catalogs of this crate with `kit-i18n`. Call it once at start-up.
pub fn register_catalogs() {
    kit_i18n::register(Language::En, EN).expect("built-in catalog is valid");
    kit_i18n::register(Language::De, DE).expect("built-in catalog is valid");
}

#[cfg(test)]
mod tests;
