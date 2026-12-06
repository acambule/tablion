//! Tablion without a window: what a tab remembers, and how groups, panes and tabs are saved and
//! brought back after a crash (rule R13 in `docs/architektur.md`).

mod clock;
mod paths;
mod state;
mod store;

pub use clock::SaveClock;
pub use state::{TabState, folder_title, fresh};
pub use store::{Loaded, Notice, Store};

/// The groups of Tablion: every tab carries a [`TabState`].
pub type Groups = kit_workspaces::Workspaces<TabState>;

#[cfg(test)]
mod tests;
