//! What the application can ask of the kit while it draws or runs a command.

use std::path::{Path, PathBuf};

use kit_commands::{CommandQueue, CommandState, Registry};
use kit_keymap::Keymap;
use kit_layout::{Container, PanelId, PanelKind};
use kit_settings::{Layer, resolve_value};
use kit_shell::{BurgerEntry, Commands};
use serde_json::Value;

/// A wish concerning the tabs; the kit carries it out after the frame is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Request {
    OpenDocument(PanelId),
    OpenPanel(PanelId, PanelKind, Container),
    ShowPanel(PanelId),
    Close(PanelId),
    SetSetting(String, Value),
    ResetSettings,
    ShowView(String),
    SetFolder(Option<PathBuf>),
    OpenFile { path: PathBuf, preview: bool },
    FileChanged(FileChange),
}

/// Start of the ids of tabs that show a file.
const FILE_TAB: &str = "file:";

/// The id of the document tab of a file. The kit keeps such tabs in step with the file: they
/// move along when it is renamed and close when it is deleted.
pub fn file_tab(path: &Path) -> String {
    format!("{FILE_TAB}{}", path.display())
}

/// The file a tab shows, if it is a [`file_tab`].
pub fn file_of(panel: &PanelId) -> Option<PathBuf> {
    panel.0.strip_prefix(FILE_TAB).map(PathBuf::from)
}

/// Something happened to a file or folder that open tabs have to follow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileChange {
    /// Renamed or moved; for a folder everything below it moved along.
    Renamed { from: PathBuf, to: PathBuf },
    /// Deleted; for a folder everything below it as well.
    Removed(PathBuf),
}

/// The state of the entries of a burger menu drawn by the application: all can be chosen.
struct Always;

impl CommandState for Always {
    fn checked(&self, _id: &str) -> Option<bool> {
        None
    }

    fn enabled(&self, _id: &str) -> bool {
        true
    }
}

pub struct Context<'a> {
    pub(crate) queue: &'a mut CommandQueue,
    pub(crate) message: &'a mut Option<String>,
    pub(crate) user: &'a Layer,
    pub(crate) requests: &'a mut Vec<Request>,
    pub(crate) folder: Option<&'a Path>,
    pub(crate) keymap: &'static Keymap,
    pub(crate) registry: &'a Registry,
    pub(crate) burger: &'a [BurgerEntry],
}

impl Context<'_> {
    /// Queues a command; it runs at the end of the frame.
    pub fn command(&mut self, id: impl Into<String>) {
        self.queue.push(id.into());
    }

    /// The shortcut of a command as the menus show it (`"Ctrl+D"`), if it has one. It follows
    /// the keyboard layout of the user; a context menu of the application shows it with this.
    pub fn shortcut(&self, command: &str) -> Option<String> {
        self.keymap
            .bindings_for(command)
            .next()
            .map(|binding| binding.keys().text())
    }

    /// Draws the button of the burger menu; for an application that places it itself
    /// ([`crate::Application::places_burger_menu`]). Its entries can always be chosen.
    pub fn burger_menu(&mut self, ui: &mut eframe::egui::Ui) {
        let keymap = self.keymap;
        let shortcut = |id: &str| keymap.bindings_for(id).next().map(|b| b.keys().text());
        let mut commands = Commands {
            registry: self.registry,
            state: &Always,
            shortcut: &shortcut,
            queue: &mut *self.queue,
            dynamic: &|_| Vec::new(),
            current: &|_| None,
        };
        kit_shell::burger_menu(ui, &mut commands, self.burger);
    }

    /// Shows a message at the left of the status bar.
    pub fn message(&mut self, text: impl Into<String>) {
        *self.message = Some(text.into());
    }

    /// The effective value of a setting (the default if the user did not set it).
    pub fn setting(&self, key: &str) -> Value {
        resolve_value(&[self.user], key)
    }

    /// Changes a setting and writes it into the user file.
    pub fn set_setting(&mut self, key: impl Into<String>, value: Value) {
        self.requests.push(Request::SetSetting(key.into(), value));
    }

    /// Puts every setting back to its default. The user file is kept as `settings.json.bak`
    /// (one generation) and rewritten from the template.
    pub fn reset_settings(&mut self) {
        self.requests.push(Request::ResetSettings);
    }

    /// Opens a document tab in the center, or brings it to the front.
    pub fn open_document(&mut self, id: impl Into<String>) {
        self.requests
            .push(Request::OpenDocument(PanelId::new(id.into())));
    }

    /// Opens a tool panel in an area, or brings it to the front.
    pub fn open_panel(&mut self, id: impl Into<String>, kind: PanelKind, container: Container) {
        self.requests
            .push(Request::OpenPanel(PanelId::new(id.into()), kind, container));
    }

    /// Brings a panel to the front, showing its area.
    pub fn show_panel(&mut self, id: impl Into<String>) {
        self.requests
            .push(Request::ShowPanel(PanelId::new(id.into())));
    }

    /// Opens a view of the primary sidebar.
    pub fn show_view(&mut self, id: impl Into<String>) {
        self.requests.push(Request::ShowView(id.into()));
    }

    /// The folder the user works in, if one is open.
    pub fn folder(&self) -> Option<&Path> {
        self.folder
    }

    /// Opens a folder to work in, or closes it; it is remembered for the next start.
    pub fn set_folder(&mut self, folder: Option<PathBuf>) {
        self.requests.push(Request::SetFolder(folder));
    }

    /// Asks for a file to be shown. The application is asked first, then the modules.
    /// `preview`: the user only looks at it (a single click).
    pub fn open_file(&mut self, path: impl Into<PathBuf>, preview: bool) {
        self.requests.push(Request::OpenFile {
            path: path.into(),
            preview,
        });
    }

    /// Tells the application and the modules that files were renamed or deleted.
    pub fn file_changed(&mut self, change: FileChange) {
        self.requests.push(Request::FileChanged(change));
    }

    /// Closes a tab.
    pub fn close(&mut self, id: impl Into<String>) {
        self.requests.push(Request::Close(PanelId::new(id.into())));
    }
}

/// The kind of every document tab.
pub(crate) const DOCUMENT: PanelKind = PanelKind::Document;
