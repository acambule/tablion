//! The programs that can open a file ("Open with"). Reading the desktop entries takes a moment,
//! so everything here runs on a background task; the pane only gets the finished list.

use std::path::{Path, PathBuf};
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
}

impl OpenWith {
    /// A catalog that is used for good, for tests.
    #[cfg(test)]
    pub fn with_catalog(catalog: Catalog) -> Self {
        let cache = Arc::new(Mutex::new(Some((
            Instant::now() + Duration::from_secs(3600),
            Arc::new(catalog),
        ))));
        Self { cache }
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
            .apps_for(&mime)
            .into_iter()
            .map(|a| AppChoice {
                id: a.id.clone(),
                name: a.name.clone(),
            })
            .collect()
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
}
