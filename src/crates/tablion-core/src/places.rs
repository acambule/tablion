//! The sidebar of Tablion: groups of places (the folders of the user, favorites, drives), what
//! the user changed about them, and how that is saved. No window here; see `app/src/places.rs`
//! for the drawing.
//!
//! Entries have ids that live as long as the program runs (rule R2: no row numbers across
//! frames). The ids are not saved.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use kit_session::{keep_unusable, write_text};
use serde::{Deserialize, Serialize};

use crate::paths::one;

/// The version of the file; a newer one is never overwritten. 2 added the remote group, which
/// a program that only knows version 1 cannot read.
const VERSION: u32 = 2;
const GENERATIONS: usize = 2;

/// Where an entry leads. The folders of the user are looked up when they are needed, because
/// the user can move them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Home,
    Desktop,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Trash,
    Path {
        #[serde(with = "one")]
        path: PathBuf,
    },
    /// A drive that is plugged in and not mounted; it is mounted when it is opened.
    Volume {
        device: String,
    },
}

impl Target {
    /// The logical icon name of the entry unless the user chose another.
    pub fn default_icon(&self) -> &'static str {
        match self {
            Self::Home => "place.home",
            Self::Desktop => "place.desktop",
            Self::Documents => "place.documents",
            Self::Downloads => "place.downloads",
            Self::Music => "place.music",
            Self::Pictures => "place.pictures",
            Self::Videos => "place.videos",
            Self::Trash => "trash",
            Self::Path { .. } => "tree.folder",
            Self::Volume { .. } => "place.usb",
        }
    }

    /// The catalog key of the name, for entries that the system names.
    pub fn name_key(&self) -> Option<&'static str> {
        match self {
            Self::Home => Some("place.home"),
            Self::Desktop => Some("place.desktop"),
            Self::Documents => Some("place.documents"),
            Self::Downloads => Some("place.downloads"),
            Self::Music => Some("place.music"),
            Self::Pictures => Some("place.pictures"),
            Self::Videos => Some("place.videos"),
            Self::Trash => Some("place.trash"),
            Self::Path { .. } | Self::Volume { .. } => None,
        }
    }
}

/// What a group holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The folders of the system; they can be hidden and moved, not removed.
    Places,
    /// The user's own folders.
    Favorites,
    /// Folders of the user that a synchronised source fills (the user says which by putting
    /// them here). Works like the favorites.
    Remote,
    /// The drives of the machine, listed by the program (not saved).
    Drives,
}

impl Kind {
    /// Whether the user puts folders of their own into the group.
    pub fn holds_folders(self) -> bool {
        matches!(self, Self::Favorites | Self::Remote)
    }

    pub fn name_key(self) -> &'static str {
        match self {
            Self::Places => "places.group.places",
            Self::Favorites => "places.group.favorites",
            Self::Remote => "places.group.remote",
            Self::Drives => "places.group.drives",
        }
    }
}

/// One line of a group. A line without a target is a separator.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(skip)]
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    /// A name the user gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// An icon the user chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A color the user chose for the icon, as `"#rrggbb"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// The icon of the kind of drive, until the user chooses one.
    #[serde(skip)]
    pub base_icon: &'static str,
    /// A drive that is not there now; only what the user set for it is kept.
    #[serde(skip)]
    pub absent: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Entry {
    fn place(target: Target) -> Self {
        Self {
            id: 0,
            target: Some(target),
            label: None,
            icon: None,
            color: None,
            hidden: false,
            base_icon: "",
            absent: false,
        }
    }

    fn separator() -> Self {
        Self {
            id: 0,
            target: None,
            label: None,
            icon: None,
            color: None,
            hidden: false,
            base_icon: "",
            absent: false,
        }
    }

    pub fn is_separator(&self) -> bool {
        self.target.is_none()
    }

    /// Whether the user changed anything about this entry.
    fn is_customized(&self) -> bool {
        self.label.is_some() || self.icon.is_some() || self.color.is_some() || self.hidden
    }

    /// Whether the user made this entry (it can be removed, the system's can only be hidden).
    pub fn is_custom(&self) -> bool {
        matches!(self.target, Some(Target::Path { .. }))
    }

    /// The icon to draw.
    pub fn icon_name(&self) -> &str {
        match (&self.icon, &self.target) {
            (Some(icon), _) => icon,
            (None, Some(_)) if !self.base_icon.is_empty() => self.base_icon,
            (None, Some(target)) => target.default_icon(),
            (None, None) => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    #[serde(skip)]
    pub id: u64,
    pub kind: Kind,
    pub expanded: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// The icon the user chose for the heading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A color the user chose for that icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Not saved for the drives: the program lists them.
    #[serde(default)]
    pub entries: Vec<Entry>,
}

impl Group {
    /// The icon of the heading: the chosen one, else the one of its kind.
    pub fn icon_name(&self) -> &str {
        match (&self.icon, self.kind) {
            (Some(icon), _) => icon,
            (None, Kind::Places) => "place.star",
            (None, Kind::Favorites) => "tab.pin",
            (None, Kind::Remote) => "place.cloud",
            (None, Kind::Drives) => "place.drive",
        }
    }
}

/// The sidebar: groups in the order shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    groups: Vec<Group>,
    next_id: u64,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    groups: Vec<Group>,
}

impl Default for Places {
    fn default() -> Self {
        let place = |t| Entry::place(t);
        let hidden = |t| Entry {
            hidden: true,
            ..Entry::place(t)
        };
        let mut this = Self {
            groups: vec![
                Group {
                    id: 0,
                    kind: Kind::Places,
                    expanded: true,
                    hidden: false,
                    icon: None,
                    color: None,
                    entries: vec![
                        place(Target::Home),
                        place(Target::Desktop),
                        place(Target::Documents),
                        place(Target::Downloads),
                        hidden(Target::Music),
                        hidden(Target::Pictures),
                        hidden(Target::Videos),
                        place(Target::Trash),
                    ],
                },
                Group {
                    id: 0,
                    kind: Kind::Favorites,
                    expanded: true,
                    hidden: false,
                    icon: None,
                    color: None,
                    entries: Vec::new(),
                },
                Group {
                    id: 0,
                    kind: Kind::Remote,
                    expanded: true,
                    hidden: false,
                    icon: None,
                    color: None,
                    entries: Vec::new(),
                },
                Group {
                    id: 0,
                    kind: Kind::Drives,
                    expanded: true,
                    hidden: false,
                    icon: None,
                    color: None,
                    entries: Vec::new(),
                },
            ],
            next_id: 1,
        };
        this.number();
        this
    }
}

impl Places {
    /// Reads the saved text. `None` if it is damaged or from a newer version.
    pub fn from_json(text: &str) -> Result<Self, LoadError> {
        let file: File = serde_json::from_str(text).map_err(|_| LoadError::Damaged)?;
        if file.version > VERSION {
            return Err(LoadError::TooNew);
        }
        let mut this = Self {
            groups: file.groups,
            next_id: 1,
        };
        this.repair();
        this.number();
        for group in this.groups.iter_mut().filter(|g| g.kind == Kind::Drives) {
            for entry in &mut group.entries {
                entry.absent = true;
            }
        }
        Ok(this)
    }

    pub fn to_json(&self) -> String {
        let file = File {
            version: VERSION,
            groups: self
                .groups
                .iter()
                .map(|g| Group {
                    // Of the drives only what the user set is kept.
                    entries: g
                        .entries
                        .iter()
                        .filter(|e| g.kind != Kind::Drives || e.is_customized())
                        .cloned()
                        .collect(),
                    ..g.clone()
                })
                .collect(),
        };
        serde_json::to_string_pretty(&file).unwrap_or_default()
    }

    /// Every kind of group exists once, whatever the file said; places that the system has
    /// are all there (a program of a later version may have more).
    fn repair(&mut self) {
        let fresh = Self::default();
        let mut seen = Vec::new();
        self.groups.retain(|g| {
            let first = !seen.contains(&g.kind);
            seen.push(g.kind);
            first
        });
        for (at, group) in fresh.groups.iter().enumerate() {
            match self.groups.iter_mut().find(|g| g.kind == group.kind) {
                // A group the file does not have yet comes behind the one before it.
                None => {
                    let before = at.checked_sub(1).and_then(|at| fresh.groups.get(at));
                    let position = before
                        .and_then(|b| self.groups.iter().position(|g| g.kind == b.kind))
                        .map_or(self.groups.len(), |i| i + 1);
                    self.groups.insert(position, group.clone());
                }
                Some(mine) if mine.kind == Kind::Places => {
                    for entry in &group.entries {
                        if !mine.entries.iter().any(|e| e.target == entry.target) {
                            mine.entries.push(entry.clone());
                        }
                    }
                }
                Some(_) => {}
            }
        }
    }

    fn number(&mut self) {
        let mut next = self.next_id.max(1);
        for group in &mut self.groups {
            group.id = next;
            next += 1;
            for entry in &mut group.entries {
                entry.id = next;
                next += 1;
            }
        }
        self.next_id = next;
    }

    fn fresh_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    fn group_mut(&mut self, kind: Kind) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.kind == kind)
    }

    /// Replaces the drives (they are listed by the program). Each comes with the icon of its
    /// kind. A drive that is gone keeps what the user set for it, out of sight.
    pub fn set_drives(&mut self, drives: Vec<(Target, &'static str)>) {
        let old: Vec<Entry> = self
            .groups
            .iter()
            .filter(|g| g.kind == Kind::Drives)
            .flat_map(|g| g.entries.iter().cloned())
            .collect();
        let mut entries: Vec<Entry> = Vec::new();
        for (target, icon) in drives {
            let mut entry = old
                .iter()
                .find(|e| e.target.as_ref() == Some(&target))
                .cloned()
                .unwrap_or_else(|| Entry::place(target));
            entry.base_icon = icon;
            entry.absent = false;
            if entry.id == 0 {
                entry.id = self.fresh_id();
            }
            entries.push(entry);
        }
        for mut gone in old {
            if gone.is_customized() && !entries.iter().any(|e| e.target == gone.target) {
                gone.absent = true;
                entries.push(gone);
            }
        }
        if let Some(group) = self.group_mut(Kind::Drives) {
            group.entries = entries;
        }
    }

    pub fn find(&self, id: u64) -> Option<&Entry> {
        self.groups
            .iter()
            .flat_map(|g| g.entries.iter())
            .find(|e| e.id == id)
    }

    fn find_mut(&mut self, id: u64) -> Option<&mut Entry> {
        self.groups
            .iter_mut()
            .flat_map(|g| g.entries.iter_mut())
            .find(|e| e.id == id)
    }

    /// Puts a folder of the user into a group at `index` (or at the end). `false` if the
    /// sidebar has it already.
    pub fn add_folder(&mut self, kind: Kind, path: PathBuf, index: Option<usize>) -> bool {
        if !kind.holds_folders() {
            return false;
        }
        let exists = self
            .groups
            .iter()
            .filter(|g| g.kind != Kind::Drives)
            .flat_map(|g| g.entries.iter())
            .any(|e| matches!(&e.target, Some(Target::Path { path: p }) if *p == path));
        if exists {
            return false;
        }
        let id = self.fresh_id();
        let Some(group) = self.group_mut(kind) else {
            return false;
        };
        let mut entry = Entry::place(Target::Path { path });
        entry.id = id;
        let at = index
            .unwrap_or(group.entries.len())
            .min(group.entries.len());
        group.entries.insert(at, entry);
        group.expanded = true;
        true
    }

    /// Adds a separator line to a group of the user's folders.
    pub fn add_separator(&mut self, kind: Kind) {
        if !kind.holds_folders() {
            return;
        }
        let id = self.fresh_id();
        if let Some(group) = self.group_mut(kind) {
            let mut entry = Entry::separator();
            entry.id = id;
            group.entries.push(entry);
        }
    }

    /// Removes an entry the user made (or a separator). The system's are only hidden.
    pub fn remove(&mut self, id: u64) -> bool {
        for group in self.groups.iter_mut().filter(|g| g.kind != Kind::Drives) {
            if let Some(at) = group
                .entries
                .iter()
                .position(|e| e.id == id && (e.is_custom() || e.is_separator()))
            {
                group.entries.remove(at);
                return true;
            }
        }
        false
    }

    /// A name for the entry; empty text takes the name of the place again.
    pub fn rename(&mut self, id: u64, label: &str) {
        let label = label.trim();
        if let Some(entry) = self.find_mut(id) {
            entry.label = (!label.is_empty()).then(|| label.to_owned());
        }
    }

    /// An icon for the entry; `None` takes the usual one again.
    pub fn set_icon(&mut self, id: u64, icon: Option<&str>) {
        if let Some(entry) = self.find_mut(id) {
            entry.icon = icon.map(str::to_owned);
        }
    }

    /// A color for the icon of the entry; `None` for the usual one.
    pub fn set_color(&mut self, id: u64, color: Option<&str>) {
        if let Some(entry) = self.find_mut(id) {
            entry.color = color.map(str::to_owned);
        }
    }

    pub fn set_hidden(&mut self, id: u64, hidden: bool) {
        if let Some(entry) = self.find_mut(id) {
            entry.hidden = hidden;
        }
    }

    /// Sets the icon of a heading; `None` for the one of its kind.
    pub fn set_group_icon(&mut self, kind: Kind, icon: Option<&str>) {
        if let Some(group) = self.group_mut(kind) {
            group.icon = icon.map(str::to_owned);
        }
    }

    /// Sets the color of the icon of a heading; `None` for the usual one.
    pub fn set_group_color(&mut self, kind: Kind, color: Option<&str>) {
        if let Some(group) = self.group_mut(kind) {
            group.color = color.map(str::to_owned);
        }
    }

    pub fn set_group_hidden(&mut self, kind: Kind, hidden: bool) {
        if let Some(group) = self.group_mut(kind) {
            group.hidden = hidden;
        }
    }

    pub fn toggle_group(&mut self, kind: Kind) {
        if let Some(group) = self.group_mut(kind) {
            group.expanded = !group.expanded;
        }
    }

    /// Shows everything again that the user hid.
    pub fn show_all(&mut self) {
        for group in &mut self.groups {
            group.hidden = false;
            for entry in &mut group.entries {
                entry.hidden = false;
            }
        }
    }

    /// Whether anything is hidden.
    pub fn has_hidden(&self) -> bool {
        self.groups
            .iter()
            .any(|g| g.hidden || g.entries.iter().any(|e| e.hidden))
    }

    /// Moves an entry to `index` of the group of `kind` (counted without the entry itself).
    /// Drives stay where they are listed; nothing moves into or out of that group.
    pub fn move_entry(&mut self, id: u64, kind: Kind, index: usize) -> bool {
        if kind == Kind::Drives {
            return false;
        }
        let Some(from) = self
            .groups
            .iter()
            .position(|g| g.entries.iter().any(|e| e.id == id))
        else {
            return false;
        };
        let Some(source) = self.groups.get(from) else {
            return false;
        };
        if source.kind == Kind::Drives {
            return false;
        }
        // System places stay among the system's, the user's may go to any group.
        let Some(entry) = source.entries.iter().find(|e| e.id == id).cloned() else {
            return false;
        };
        if kind == Kind::Places && entry.is_custom() {
            // Allowed: a favorite may live among the places.
        } else if kind.holds_folders() && !entry.is_custom() && !entry.is_separator() {
            return false;
        }
        if let Some(source) = self.groups.get_mut(from) {
            source.entries.retain(|e| e.id != id);
        }
        let Some(target) = self.group_mut(kind) else {
            return false;
        };
        let at = index.min(target.entries.len());
        target.entries.insert(at, entry);
        true
    }

    /// Moves a whole group before the one at `index`.
    pub fn move_group(&mut self, kind: Kind, index: usize) {
        let Some(from) = self.groups.iter().position(|g| g.kind == kind) else {
            return;
        };
        let group = self.groups.remove(from);
        let at = index.min(self.groups.len());
        self.groups.insert(at, group);
    }
}

/// Why a saved text was not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    Damaged,
    TooNew,
}

/// The folders of the user as the desktop names them (`~/.config/user-dirs.dirs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserDirs {
    home: PathBuf,
    dirs: HashMap<String, PathBuf>,
}

impl UserDirs {
    /// Reads the text of `user-dirs.dirs`: lines like `XDG_MUSIC_DIR="$HOME/Music"`. Lines
    /// that do not fit are skipped.
    pub fn parse(home: &Path, text: &str) -> Self {
        let mut dirs = HashMap::new();
        for line in text.lines() {
            let line = line.trim();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let Some(name) = key
                .trim()
                .strip_prefix("XDG_")
                .and_then(|k| k.strip_suffix("_DIR"))
            else {
                continue;
            };
            let value = value.trim().trim_matches('"');
            let path = match value.strip_prefix("$HOME") {
                Some("") => home.to_path_buf(),
                Some(rest) => match rest.strip_prefix('/') {
                    Some(rest) => home.join(rest),
                    None => continue,
                },
                None if value.starts_with('/') => PathBuf::from(value),
                None => continue,
            };
            dirs.insert(name.to_owned(), path);
        }
        Self {
            home: home.to_path_buf(),
            dirs,
        }
    }

    /// Reads the file of the user; without one the usual English names are taken.
    pub fn read(home: &Path, config_home: Option<&Path>) -> Self {
        let file = config_home
            .map(Path::to_path_buf)
            .unwrap_or_else(|| home.join(".config"))
            .join("user-dirs.dirs");
        match fs::read_to_string(file) {
            Ok(text) => Self::parse(home, &text),
            Err(_) => Self::parse(home, ""),
        }
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    /// The folder of a target. The trash is not a folder of the user: the caller knows it.
    pub fn path(&self, target: &Target) -> Option<PathBuf> {
        let (key, fallback) = match target {
            Target::Home => return Some(self.home.clone()),
            Target::Desktop => ("DESKTOP", "Desktop"),
            Target::Documents => ("DOCUMENTS", "Documents"),
            Target::Downloads => ("DOWNLOAD", "Downloads"),
            Target::Music => ("MUSIC", "Music"),
            Target::Pictures => ("PICTURES", "Pictures"),
            Target::Videos => ("VIDEOS", "Videos"),
            Target::Trash | Target::Volume { .. } => return None,
            Target::Path { path } => return Some(path.clone()),
        };
        Some(
            self.dirs
                .get(key)
                .cloned()
                .unwrap_or_else(|| self.home.join(fallback)),
        )
    }
}

/// The file of the sidebar: `places.json` in the data folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacesStore {
    path: PathBuf,
}

impl PlacesStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("places.json"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the sidebar; without a usable file it is the usual one. A damaged file is kept,
    /// and `may_save` is `false` for one of a newer version.
    pub fn load(&self) -> (Places, bool) {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(_) => return (Places::default(), true),
        };
        match Places::from_json(&text) {
            Ok(places) => (places, true),
            Err(LoadError::TooNew) => (Places::default(), false),
            Err(LoadError::Damaged) => {
                keep_unusable(&self.path);
                (Places::default(), true)
            }
        }
    }

    /// Writes the sidebar so that a crash leaves the old or the new file.
    pub fn write(&self, json: &str) -> std::io::Result<()> {
        write_text(&self.path, json, GENERATIONS)
    }
}
