//! What the desktop knows about files, without a user interface: the type of a file
//! ([`mime::mime_type`], from the shared MIME database) and the programs that can open it
//! ([`Catalog`], from the desktop entries and `mimeapps.list`), and starting such a program
//! ([`launch`]).
//!
//! Everything here reads files, so call it from a background task, never from the window thread.
//! The directories come from the environment (`XDG_DATA_HOME`, `XDG_DATA_DIRS`,
//! `XDG_CONFIG_HOME`, `XDG_CONFIG_DIRS`); [`Dirs`] can be built by hand for tests.

mod catalog;
mod desktop;
mod dirs;
pub mod mime;

pub use catalog::Catalog;
pub use desktop::{App, command, launch};
pub use dirs::Dirs;

#[cfg(test)]
mod tests;
