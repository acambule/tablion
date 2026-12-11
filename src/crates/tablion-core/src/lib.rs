//! Tablion without a window: what a tab remembers, and how groups, panes and tabs are saved and
//! brought back after a crash (rule R13 in `docs/architektur.md`).

pub mod bundle;
mod clock;
pub mod desktop;
pub mod editor;
mod paths;
mod places;
pub mod properties;
pub mod rename;
pub mod reset;
pub mod search;
mod state;
mod store;
pub mod tools;
pub mod tools_setup;

pub use clock::SaveClock;
pub use places::{Entry, Group, Kind, LoadError, Places, PlacesStore, Target, UserDirs};
pub use state::{TabState, folder_title, fresh};
pub use store::{Loaded, Notice, Store};

/// The groups of Tablion: every tab carries a [`TabState`].
pub type Groups = kit_workspaces::Workspaces<TabState>;

#[cfg(test)]
mod places_tests;
#[cfg(test)]
mod properties_tests;
#[cfg(test)]
mod rename_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tools_tests;
