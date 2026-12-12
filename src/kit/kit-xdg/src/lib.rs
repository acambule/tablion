//! What the desktop knows about files, without a user interface: the type of a file
//! ([`mime::mime_type`], from the shared MIME database) and the programs that can open it
//! ([`Catalog`], from the desktop entries and `mimeapps.list`), starting such a program
//! ([`launch`]), and changing the user's choice ([`set_default`], [`install_entry`]).
//!
//! Everything here reads files, so call it from a background task, never from the window thread.
//! The directories come from the environment (`XDG_DATA_HOME`, `XDG_DATA_DIRS`,
//! `XDG_CONFIG_HOME`, `XDG_CONFIG_DIRS`); [`Dirs`] can be built by hand for tests.

mod catalog;
mod desktop;
mod dirs;
mod icons;
pub mod mime;
mod mimeapps;

pub use catalog::Catalog;
pub use desktop::{App, command, launch};
pub use dirs::Dirs;
pub use icons::{ThemeIcon, icon_file, icon_theme, icon_themes, theme_icons};
pub use mimeapps::{install_entry, set_default, with_default};

#[cfg(test)]
mod tests;
