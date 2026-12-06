//! The terminal module: terminals as tabs of the bottom area. An application switches it on by
//! returning [`TerminalModule`] from `Application::modules`.

mod colors;
mod input;
mod module;
mod view;

pub use module::TerminalModule;

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");

#[cfg(test)]
mod tests;
