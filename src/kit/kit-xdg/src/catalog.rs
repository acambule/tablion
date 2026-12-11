use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::mime::{Database, mime_type};
use crate::{App, Dirs};

/// The programs of the system and which of them open which type.
pub struct Catalog {
    apps: Vec<App>,
    defaults: HashMap<String, Vec<String>>,
    added: HashMap<String, Vec<String>>,
    removed: HashMap<String, HashSet<String>>,
    db: Database,
}

#[derive(Default)]
struct Lists {
    defaults: HashMap<String, Vec<String>>,
    added: HashMap<String, Vec<String>>,
    removed: HashMap<String, HashSet<String>>,
}

impl Lists {
    fn read(&mut self, text: &str) {
        let mut section = "";
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                section = line;
                continue;
            }
            let Some((mime, ids)) = line.split_once('=') else {
                continue;
            };
            let ids = ids.split(';').filter(|i| !i.is_empty()).map(str::to_owned);
            let mime = mime.trim().to_owned();
            match section {
                "[Default Applications]" => {
                    let list = self.defaults.entry(mime).or_default();
                    for id in ids {
                        if !list.contains(&id) {
                            list.push(id);
                        }
                    }
                }
                "[Added Associations]" => {
                    let list = self.added.entry(mime).or_default();
                    for id in ids {
                        if !list.contains(&id) {
                            list.push(id);
                        }
                    }
                }
                "[Removed Associations]" => {
                    self.removed.entry(mime).or_default().extend(ids);
                }
                _ => {}
            }
        }
    }
}

fn scan(
    dir: &Path,
    prefix: &str,
    languages: &[String],
    apps: &mut Vec<App>,
    seen: &mut HashSet<String>,
) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = read.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            scan(&path, &format!("{prefix}{name}-"), languages, apps, seen);
        } else if name.ends_with(".desktop") {
            let id = format!("{prefix}{name}");
            // The first directory that has the ID wins, even if its entry is switched off.
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&path)
                && let Some(app) = App::parse(&id, &path, &text, languages)
            {
                apps.push(app);
            }
        }
    }
}

impl Catalog {
    /// Reads everything; this takes a moment.
    pub fn load(dirs: &Dirs) -> Self {
        let mut apps = Vec::new();
        let mut seen = HashSet::new();
        for data in &dirs.data {
            scan(
                &data.join("applications"),
                "",
                &dirs.languages,
                &mut apps,
                &mut seen,
            );
        }
        // Stronger lists first: the first entry for a type is the user's choice.
        let mut lists = Lists::default();
        let mut files: Vec<PathBuf> = Vec::new();
        for c in &dirs.config {
            files.push(c.join("mimeapps.list"));
        }
        for d in &dirs.data {
            files.push(d.join("applications/mimeapps.list"));
        }
        for file in files {
            if let Ok(text) = fs::read_to_string(file) {
                lists.read(&text);
            }
        }
        Self {
            apps,
            defaults: lists.defaults,
            added: lists.added,
            removed: lists.removed,
            db: Database::load(dirs),
        }
    }

    /// A catalog from parts, for tests.
    pub fn from_parts(apps: Vec<App>, mimeapps: &str, db: Database) -> Self {
        let mut lists = Lists::default();
        lists.read(mimeapps);
        Self {
            apps,
            defaults: lists.defaults,
            added: lists.added,
            removed: lists.removed,
            db,
        }
    }

    /// The type of the file or folder.
    pub fn mime_of(&self, path: &Path) -> String {
        mime_type(&self.db, path)
    }

    /// The programs that open this type, the user's choice first, then the ones the type names
    /// itself, then those of its parent types. No program twice, none that runs in a terminal.
    pub fn apps_for(&self, mime: &str) -> Vec<&App> {
        self.apps_for_with(mime, false)
    }

    /// Like [`apps_for`](Self::apps_for); with `with_hidden` the programs that ask not to be
    /// shown in menus (`NoDisplay=true`) but name the type are in the list too.
    pub fn apps_for_with(&self, mime: &str, with_hidden: bool) -> Vec<&App> {
        let mut out: Vec<&App> = Vec::new();
        for kind in self.db.lineage(mime) {
            let removed = self.removed.get(&kind);
            let mut ids: Vec<&str> = Vec::new();
            ids.extend(
                self.defaults
                    .get(&kind)
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            );
            ids.extend(
                self.added
                    .get(&kind)
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            );
            let chosen = ids.len();
            for app in &self.apps {
                if app.mime.iter().any(|m| m == &kind) && (with_hidden || !app.hidden) {
                    ids.push(app.id.as_str());
                }
            }
            for (n, id) in ids.into_iter().enumerate() {
                if removed.is_some_and(|r| r.contains(id)) && n >= chosen {
                    continue;
                }
                let Some(app) = self.apps.iter().find(|a| a.id == id) else {
                    continue;
                };
                if !app.terminal && !out.iter().any(|a| a.id == app.id) {
                    out.push(app);
                }
            }
        }
        out
    }

    /// The program with this desktop file ID.
    pub fn app(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|a| a.id == id)
    }

    /// Every program that can be started with files and is meant to be shown in menus, by name.
    pub fn all(&self) -> Vec<&App> {
        let mut apps: Vec<&App> = self
            .apps
            .iter()
            .filter(|a| !a.hidden && !a.terminal && !a.mime.is_empty())
            .collect();
        apps.sort_by_key(|a| a.name.to_lowercase());
        apps
    }
}
