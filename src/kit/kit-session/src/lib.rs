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
pub use store::{Loaded, SessionStore, keep_unusable, move_missing, workspace_key, write_text};

#[cfg(test)]
mod tests;

#[cfg(test)]
mod move_tests {
    #[test]
    fn files_move_once_and_nothing_is_overwritten() {
        let base = std::env::temp_dir().join(format!("kit-session-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (old, new) = (base.join("old"), base.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("a.json"), "old a").unwrap();
        std::fs::write(old.join("b.json"), "old b").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("b.json"), "new b").unwrap();
        super::move_missing(&old, &new, &["a.json", "b.json", "gone.json"]).unwrap();
        let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap();
        assert_eq!(read(new.join("a.json")), "old a");
        assert_eq!(read(new.join("b.json")), "new b");
        assert!(!old.join("a.json").exists() && old.join("b.json").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
