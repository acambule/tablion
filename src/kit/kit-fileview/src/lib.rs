//! The explorer module: the tree of a folder in the primary sidebar. An application switches it
//! on by returning [`ExplorerModule`] from `Application::modules`.
//!
//! The explorer shows and changes files but does not display them: it asks for a file to be
//! opened (`Application::open_file`) and reports what was renamed or deleted
//! (`Application::file_changed`).

mod module;
mod text;
mod view;

pub use module::ExplorerModule;

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");

#[cfg(test)]
mod tests;
