//! The programs that can open a file ("Open with"). Reading the desktop entries takes a moment,
//! so everything here runs on a background task; the pane only gets the finished list.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kit_xdg::{Catalog, Dirs};

/// How long a read catalog is used before the entries are read again (a program may have been
/// installed meanwhile).
const FRESH: Duration = Duration::from_secs(60);

/// A program offered for a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppChoice {
    /// The desktop file ID.
    pub id: String,
    pub name: String,
}

type Cached = Option<(Instant, Arc<Catalog>)>;

/// Shared by the tasks that ask for programs and start them.
#[derive(Clone, Default)]
pub struct OpenWith {
    cache: Arc<Mutex<Cached>>,
    /// Whether programs that ask not to be shown in menus are offered too (a setting).
    with_hidden: Arc<AtomicBool>,
}

impl OpenWith {
    /// A catalog that is used for good, for tests.
    #[cfg(test)]
    pub fn with_catalog(catalog: Catalog) -> Self {
        let cache = Arc::new(Mutex::new(Some((
            Instant::now() + Duration::from_secs(3600),
            Arc::new(catalog),
        ))));
        Self {
            cache,
            with_hidden: Arc::default(),
        }
    }

    /// Whether the programs that ask not to be shown in menus are offered too.
    pub fn set_with_hidden(&self, on: bool) {
        self.with_hidden.store(on, Ordering::Relaxed);
    }

    fn catalog(&self) -> Arc<Catalog> {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((read, catalog)) = cache.as_ref()
            && read.elapsed() < FRESH
        {
            return catalog.clone();
        }
        let catalog = Arc::new(Catalog::load(&Dirs::from_env()));
        *cache = Some((Instant::now(), catalog.clone()));
        catalog
    }

    /// The programs for the file, the one the user chose first.
    pub fn list(&self, path: &Path) -> Vec<AppChoice> {
        let catalog = self.catalog();
        let mime = catalog.mime_of(path);
        catalog
            .apps_for_with(&mime, self.with_hidden.load(Ordering::Relaxed))
            .into_iter()
            .map(|a| AppChoice {
                id: a.id.clone(),
                name: a.name.clone(),
            })
            .collect()
    }

    /// The type of the entry and the programs for it, the one that opens it now first.
    pub fn info(&self, path: &Path) -> (String, Vec<AppChoice>) {
        let catalog = self.catalog();
        let mime = catalog.mime_of(path);
        let apps = catalog
            .apps_for_with(&mime, self.with_hidden.load(Ordering::Relaxed))
            .into_iter()
            .map(|a| AppChoice {
                id: a.id.clone(),
                name: a.name.clone(),
            })
            .collect();
        (mime, apps)
    }

    /// Makes the program the default for the type. The next look reads the files again.
    pub fn set_default(&self, mime: &str, id: &str) -> Result<(), String> {
        kit_xdg::set_default(&Dirs::from_env(), mime, id)
            .map_err(|e| format!("mimeapps.list: {e}"))?;
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = None;
        Ok(())
    }

    /// Makes Tablion the program for folders: its desktop entry is put in the data folder of
    /// the user unless the system has one, then `mimeapps.list` names it. The next look at
    /// the programs reads the files again.
    pub fn make_default(&self, dirs: &Dirs, exe: &Path) -> Result<(), String> {
        use tablion_core::desktop::{FOLDER_TYPE, ID, entry};
        let known = Catalog::load(dirs).app(ID).is_some();
        if !known {
            kit_xdg::install_entry(dirs, ID, &entry(exe)).map_err(|e| format!("{ID}: {e}"))?;
        }
        kit_xdg::set_default(dirs, FOLDER_TYPE, ID).map_err(|e| format!("mimeapps.list: {e}"))?;
        *self.cache.lock().unwrap_or_else(PoisonError::into_inner) = None;
        Ok(())
    }

    /// Starts the program with the files.
    pub fn launch(&self, id: &str, paths: &[PathBuf]) -> Result<(), String> {
        let catalog = self.catalog();
        let app = catalog.app(id).ok_or_else(|| id.to_owned())?;
        kit_xdg::launch(app, paths).map_err(|e| format!("{}: {e}", app.name))
    }
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
mod tests {
    use std::path::Path;

    use kit_xdg::mime::Database;
    use kit_xdg::{App, Catalog};

    use super::*;

    /// A program that opens text, read from a desktop entry text.
    pub fn text_program(id: &str, exec: &str) -> App {
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=Editor {id}\nExec={exec}\nMimeType=text/plain;\n"
        );
        App::parse(id, Path::new("/e.desktop"), &text, &[]).expect("a valid entry")
    }

    pub fn with_programs(apps: Vec<App>) -> OpenWith {
        OpenWith::with_catalog(Catalog::from_parts(apps, "", Database::default()))
    }

    #[test]
    fn programs_that_ask_not_to_be_shown_are_offered_only_when_the_setting_says_so() {
        let quiet = App::parse(
            "q.desktop",
            Path::new("/q.desktop"),
            "[Desktop Entry]\nType=Application\nName=Quiet\nExec=q %f\nNoDisplay=true\nMimeType=text/plain;\n",
            &[],
        )
        .expect("a valid entry");
        let open_with = with_programs(vec![text_program("a.desktop", "a %f"), quiet]);
        let by_type = |o: &OpenWith| {
            let on = o.with_hidden.load(Ordering::Relaxed);
            o.catalog().apps_for_with("text/plain", on).len()
        };
        assert_eq!(by_type(&open_with), 1);
        open_with.set_with_hidden(true);
        assert_eq!(by_type(&open_with), 2);
    }

    #[test]
    fn the_programs_for_a_file_come_from_its_type() {
        let open_with = with_programs(vec![text_program("a.desktop", "a %f")]);
        let dir = std::env::temp_dir().join(format!("tablion-openwith-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        #[allow(
            clippy::disallowed_methods,
            reason = "test fixture in a folder of its own"
        )]
        {
            std::fs::create_dir_all(&dir).expect("temp folder");
            std::fs::write(dir.join("note.txt"), "hello").expect("file");
        }
        let list = open_with.list(&dir.join("note.txt"));
        assert_eq!(
            list,
            [AppChoice {
                id: "a.desktop".into(),
                name: "Editor a.desktop".into()
            }]
        );
        assert!(open_with.list(&dir).is_empty(), "no editor opens a folder");
        assert!(open_with.launch("missing.desktop", &[]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tablion_becomes_the_program_for_folders_and_its_entry_takes_paths() {
        let home = std::env::temp_dir().join(format!("tablion-default-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let dirs = Dirs {
            data: vec![home.join("share")],
            config: vec![home.join("config")],
            languages: vec![],
        };
        // The user had chosen another program before.
        #[allow(
            clippy::disallowed_methods,
            reason = "test fixture in a folder of its own"
        )]
        {
            std::fs::create_dir_all(home.join("config")).expect("folder");
            std::fs::write(
                home.join("config/mimeapps.list"),
                "[Default Applications]\ninode/directory=other.desktop;\n",
            )
            .expect("file");
        }
        let open_with = OpenWith::default();
        open_with
            .make_default(&dirs, Path::new("/opt/my apps/tablion"))
            .expect("written");

        let catalog = Catalog::load(&dirs);
        let first = catalog.apps_for("inode/directory");
        assert_eq!(
            first.first().map(|a| a.id.as_str()),
            Some("tablion.desktop")
        );
        let list = std::fs::read_to_string(home.join("config/mimeapps.list")).expect("file");
        assert!(
            list.contains("inode/directory=tablion.desktop;other.desktop;"),
            "{list}"
        );

        // The entry hands every path over (%U), also with a space in the program's own path.
        let app = catalog.app("tablion.desktop").expect("installed");
        let command = kit_xdg::command(app, &[PathBuf::from("/a b"), PathBuf::from("/c")]);
        assert_eq!(command.len(), 1);
        let words: Vec<String> = command[0]
            .iter()
            .map(|w| w.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            words.first().map(String::as_str),
            Some("/opt/my apps/tablion")
        );
        assert!(
            words.iter().any(|w| w.ends_with("/a%20b") || w == "/a b"),
            "{words:?}"
        );
        assert!(words.iter().any(|w| w.ends_with("/c")), "{words:?}");
        // A second time changes nothing.
        open_with
            .make_default(&dirs, Path::new("/opt/my apps/tablion"))
            .expect("again");
        assert_eq!(
            std::fs::read_to_string(home.join("config/mimeapps.list")).expect("file"),
            list
        );
        let _ = std::fs::remove_dir_all(&home);
    }
}
