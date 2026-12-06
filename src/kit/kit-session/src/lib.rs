//! Session of the application: everything that changes on its own while working and should come back
//! at the next start (window geometry, last workspace, recent lists, dock layout, open tabs).
//!
//! Unlike the settings, the user does not write the session by hand. It lives in the application
//! data directory (`~/.local/share/<app>/`), not in the workspace, and does not belong in
//! version control. There is one global session (window, theme, last workspace) and one per
//! workspace.
//!
//! Reading is tolerant: if the file is missing, broken or comes from a newer version, the
//! application starts as if for the first time. Writing is atomic (first a temporary file, then a
//! rename) so that a crash never leaves a half-written file behind.

mod model;
mod store;

pub use model::{
    BottomSession, GlobalSession, OpenItem, UiSession, VERSION, WindowGeometry, WorkspaceSession,
    remember_recent,
};
pub use store::{Loaded, SessionStore, keep_unusable, workspace_key, write_text};

#[cfg(test)]
mod tests;
