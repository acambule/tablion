//! Tablion: the application on top of the kit.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use kit_app::menu::{Menu, MenuItem};
use kit_app::{
    Application, Catalogs, CommandDef, Context, IconPack, Navigation, StatusItem, StatusItems,
    StatusSide, View, eframe, egui, t, tf,
};
use kit_clipboard::{Clipboard, FileList, Mode};
use kit_fileops::FsError;
use kit_fs::Status;
use kit_tasks::{Event, Outcome, Spec, Stop, Tasks};
use tablion_core::tools::{self, Tools};
use tablion_core::{Loaded, Places, PlacesStore, Store, UserDirs};

use crate::desk::{Desk, Effect, FilePurpose};
use crate::fileops::{ClipAction, FileAction, Target};
use crate::jobs::{Jobs, Notice};
use crate::openwith::{AppChoice, OpenWith};
use crate::places::{SideEvent, Sidebar};
use kit_dnd::{Action as DndAction, Drop};

const COMMANDS: &[CommandDef] = &[
    CommandDef::new("nav.back", "view"),
    CommandDef::new("nav.forward", "view"),
    CommandDef::new("nav.up", "view"),
    CommandDef::new("nav.trash", "view"),
    CommandDef::new("view.refresh", "view"),
    CommandDef::new("view.hidden", "view").toggle(),
    CommandDef::new("view.details", "view").toggle(),
    CommandDef::new("view.icons", "view").toggle(),
    CommandDef::new("view.compact", "view").toggle(),
    CommandDef::new("nav.location", "view"),
    CommandDef::new("nav.search", "view"),
    CommandDef::new("view.zoomIn", "view"),
    CommandDef::new("view.zoomOut", "view"),
    CommandDef::new("view.zoomReset", "view"),
    CommandDef::new("view.sortName", "view").toggle(),
    CommandDef::new("view.sortSize", "view").toggle(),
    CommandDef::new("view.sortKind", "view").toggle(),
    CommandDef::new("view.sortModified", "view").toggle(),
    CommandDef::new("view.sortOriginal", "view").toggle(),
    CommandDef::new("view.sortDeleted", "view").toggle(),
    CommandDef::new("view.sortDescending", "view").toggle(),
    CommandDef::new("view.columnSize", "view").toggle(),
    CommandDef::new("view.columnKind", "view").toggle(),
    CommandDef::new("view.columnModified", "view").toggle(),
    CommandDef::new("view.columnOriginal", "view").toggle(),
    CommandDef::new("view.columnDeleted", "view").toggle(),
    CommandDef::new("view.reset", "view"),
    CommandDef::new("file.open", "files"),
    CommandDef::new("file.openTab", "files"),
    CommandDef::new("file.edit", "files"),
    CommandDef::new("file.copyPath", "files"),
    CommandDef::new("file.rename", "files"),
    CommandDef::new("file.properties", "files"),
    CommandDef::new("file.trash", "files"),
    CommandDef::new("file.delete", "files"),
    CommandDef::new("file.duplicate", "files"),
    CommandDef::new("file.link", "files"),
    CommandDef::new("file.copy", "files"),
    CommandDef::new("file.cut", "files"),
    CommandDef::new("file.paste", "files"),
    CommandDef::new("file.restore", "files"),
    CommandDef::new("file.emptyTrash", "files"),
    CommandDef::new("file.newFolder", "files"),
    CommandDef::new("file.newFile", "files"),
    CommandDef::new("job.panel", "files"),
    CommandDef::new("archive.extractHere", "files"),
    CommandDef::new("archive.extractTo", "files"),
    CommandDef::new("archive.compress", "files"),
    CommandDef::new("archive.compressZip", "files"),
    CommandDef::new("archive.compressTarGz", "files"),
    CommandDef::new("app.defaultManager", "files"),
    CommandDef::new("job.cancel", "files"),
    CommandDef::new("tab.new", "tabs"),
    CommandDef::new("tab.reopen", "tabs"),
    CommandDef::new("tab.pin", "tabs").toggle(),
    CommandDef::new("group.group", "tabs"),
    CommandDef::new("group.new", "tabs"),
    CommandDef::new("group.copy", "tabs"),
    CommandDef::new("group.rename", "tabs"),
    CommandDef::new("group.close", "tabs"),
    CommandDef::new("split.one", "tabs").toggle(),
    CommandDef::new("split.two", "tabs").toggle(),
    CommandDef::new("split.four", "tabs").toggle(),
    CommandDef::new("split.toggle", "tabs"),
    CommandDef::new("pane.next", "tabs"),
    CommandDef::new("session.import", "tabs"),
    CommandDef::new("session.export", "tabs"),
];

/// The commands that the file list of the focused pane carries out.
const PANE_COMMANDS: &[&str] = &[
    "nav.back",
    "nav.forward",
    "nav.up",
    "nav.trash",
    "nav.location",
    "nav.search",
    "view.refresh",
    "view.hidden",
    "view.details",
    "view.icons",
    "view.compact",
    "view.zoomIn",
    "view.zoomOut",
    "view.zoomReset",
    "view.sortName",
    "view.sortSize",
    "view.sortKind",
    "view.sortModified",
    "view.sortOriginal",
    "view.sortDeleted",
    "view.sortDescending",
    "view.columnSize",
    "view.columnKind",
    "view.columnModified",
    "view.columnOriginal",
    "view.columnDeleted",
    "view.reset",
    "file.open",
    "file.openTab",
    "file.edit",
    "file.copyPath",
    "file.rename",
    "file.properties",
    "file.trash",
    "file.delete",
    "file.duplicate",
    "file.link",
    "file.copy",
    "file.cut",
    "file.paste",
    "file.restore",
    "file.emptyTrash",
    "file.newFolder",
    "file.newFile",
];

const KEYS: &str = r#"[
  { "key": "alt+left",  "command": "nav.back" },
  { "key": "alt+right", "command": "nav.forward" },
  { "key": "alt+up",    "command": "nav.up" },
  { "key": "backspace", "command": "nav.back", "when": "filesFocus" },
  { "key": "f2",        "command": "file.rename",    "when": "filesFocus" },
  { "key": "alt+return", "command": "file.properties", "when": "filesFocus" },
  { "key": "delete",    "command": "file.trash",     "when": "filesFocus" },
  { "key": "shift+delete", "command": "file.delete", "when": "filesFocus" },
  { "key": "ctrl+c",    "command": "file.copy",      "when": "filesFocus" },
  { "key": "ctrl+x",    "command": "file.cut",       "when": "filesFocus" },
  { "key": "ctrl+v",    "command": "file.paste",     "when": "filesFocus" },
  { "key": "ctrl+insert",  "command": "file.copy",  "when": "filesFocus" },
  { "key": "shift+insert", "command": "file.paste", "when": "filesFocus" },
  { "key": "ctrl+d",    "command": "file.duplicate", "when": "filesFocus" },
  { "key": "ctrl+shift+n", "command": "file.newFolder" },
  { "key": "ctrl+shift+c", "command": "file.copyPath", "when": "filesFocus" },
  { "key": "ctrl+n",    "command": "file.newFile",   "when": "filesFocus" },
  { "key": "f5",        "command": "view.refresh" },
  { "key": "ctrl+h",    "command": "view.hidden" },
  { "key": "ctrl+1",    "command": "view.details" },
  { "key": "ctrl+2",    "command": "view.icons" },
  { "key": "ctrl+3",    "command": "view.compact" },
  { "key": "ctrl+l",    "command": "nav.location" },
  { "key": "ctrl+f",    "command": "nav.search" },
  { "key": "ctrl+plus", "command": "view.zoomIn" },
  { "key": "ctrl+=",    "command": "view.zoomIn" },
  { "key": "ctrl+minus","command": "view.zoomOut" },
  { "key": "ctrl+0",    "command": "view.zoomReset" },
  { "key": "ctrl+t",    "command": "tab.new" },
  { "key": "ctrl+shift+t", "command": "tab.reopen" },
  { "key": "ctrl+g",    "command": "group.group" },
  { "key": "ctrl+alt+1", "command": "split.one" },
  { "key": "ctrl+alt+2", "command": "split.two" },
  { "key": "ctrl+alt+4", "command": "split.four" },
  { "key": "f8",        "command": "split.toggle" },
  { "key": "f6",        "command": "pane.next" }
]"#;

/// Events handled per frame at most, so that a flood of reports cannot stall the window.
const EVENTS_PER_FRAME: usize = 200;

/// How long closing the window waits for background work before it gives up on it.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(500);

/// What background tasks of Tablion report.
#[derive(Debug)]
pub enum Report {
    /// The user answered a file dialog: the file, `None` for giving up, or why it did not show.
    FileChosen {
        purpose: FilePurpose,
        result: Result<Option<PathBuf>, String>,
    },
    /// A session was written (the file) or could not be.
    Exported(Result<PathBuf, String>),
    /// The files Tablion keeps were put aside (the number), or that failed.
    ResetDone(Result<usize, String>),
    /// The session of the old version was read (or could not be).
    Legacy {
        path: PathBuf,
        result: Result<tablion_import::Imported, String>,
    },
    /// What the journal found: jobs that a crash left half done.
    Recovered(kit_fileops::engine::Recovered),
    /// What another program (or this one) put in the clipboard, read for a paste.
    Pasted {
        folder: PathBuf,
        result: Result<Option<FileList>, kit_clipboard::Error>,
    },
    /// Ark has extracted the files that were dropped.
    Extracted,
    /// What the dialog "About" shows of the system.
    About(Box<crate::about::Facts>),
    /// The icon of the titles of the dialogs, if the theme has one.
    DialogIcon(Option<egui::ColorImage>),
    /// Whether Tablion is the program for folders now, or why not.
    DefaultManager(Result<(), String>),
    /// The entry for the dialog "Properties" was read, with the programs for its type.
    Properties {
        path: PathBuf,
        result: Result<crate::properties::Loaded, String>,
    },
    /// The sidebar and settings of the old version were read (or could not be).
    LegacySetup(Result<tablion_import::setup::Setup, String>),
    /// A program was made the default for a type.
    DefaultApp(Result<(), String>),
    /// Which functions of the archive group a program is installed for.
    ToolsAvailable(std::collections::BTreeSet<String>),
    /// Which programs of the providers are installed.
    ProgramsLooked(std::collections::BTreeMap<String, bool>),
    /// A program ran for a function (or could not).
    ToolRan {
        capability: String,
        result: Result<tools::Done, tools::ToolError>,
    },
    /// The drives of the machine, when they differ from the last time.
    Volumes(Vec<kit_volumes::Volume>),
    /// The look at the drives is over; the next one may start.
    ScanDone,
    /// A drive was mounted (where) or could not be.
    Mounted(Result<PathBuf, String>),
    /// A drive was unmounted, or could not be.
    Unmounted {
        name: String,
        eject: bool,
        result: Result<(), String>,
    },
    /// Entries were dropped with no key held; whether they are moved or copied is now known.
    DropSettled {
        folder: PathBuf,
        targets: Vec<Target>,
        copy: bool,
    },
    /// The programs that open the files of a context menu.
    OpenWith {
        paths: Vec<PathBuf>,
        apps: Vec<AppChoice>,
    },
}

/// How often the drives are looked at.
const SCAN_EVERY: Duration = Duration::from_secs(3);
/// How long a paste waits for the program that holds the clipboard.
const PASTE_WAIT: Duration = Duration::from_secs(5);

/// Ctrl+V can arrive twice (as a key of the window system and as the keyboard of the
/// clipboard); a second one this soon after the first is the same press.
const PASTE_DEBOUNCE: Duration = Duration::from_millis(400);

pub struct Tablion {
    pub tasks: Tasks<Report>,
    /// The egui context, known once the window exists; background threads wake the window by it.
    window: Arc<OnceLock<egui::Context>>,
    /// The groups, panes and tabs, made with the first frame.
    desk: Option<Desk>,
    /// The folder the command line names.
    arguments: Vec<PathBuf>,
    /// What was read of the saved state, until the desk takes it.
    loaded: Option<Loaded>,
    store: Option<Store>,
    /// The folder to start in when there is nothing else.
    home: PathBuf,
    /// Where the journal of the operations is kept; none in tests.
    journal: Option<PathBuf>,
    /// The operation engine and its dialogs, made with the window.
    jobs: Option<Jobs>,
    /// Files in the clipboard; made with the window.
    clipboard: Option<Clipboard>,
    /// Why the clipboard of the window system is not used, told to the user once.
    clip_problem: Option<String>,
    last_paste: Option<Instant>,
    /// The factory reset has begun: nothing is saved any more, or it would bring the old state
    /// back. The window closes when the files are put aside.
    reset_started: bool,
    /// The reset waits for a yes.
    reset_asked: bool,
    /// Taking over the sidebar and settings of the old version waits for a yes.
    legacy_asked: bool,
    /// Where the files of the old version are.
    legacy_dir: PathBuf,
    /// What the settings say, as read at the last frame.
    options: crate::settings::Options,
    /// The programs of the desktop that open files.
    open_with: OpenWith,
    /// The programs that do archives for us, and what the user set up.
    tools: Tools,
    about: crate::about::About,
    /// The functions that an installed program serves; `None` until the look at the system is
    /// done (they count as available meanwhile).
    tools_available: Option<std::collections::BTreeSet<String>>,
    /// What the user set up for the programs, and where it is kept (`None` in tests).
    tools_config: tools::Config,
    tools_store: Option<std::sync::Arc<tools::ConfigStore>>,
    /// A file of a newer version or a damaged one is not written over.
    tools_may_save: bool,
    /// The setup of the programs as the open settings dialog has it, not applied yet.
    tools_draft: Option<Box<(tools::Config, Tools)>>,
    /// The page "External programs" of the settings.
    programs: crate::programs::Page,
    /// The page "Icon packs" of the settings; `None` in tests, which leave the packs of the user
    /// alone.
    icon_packs: Option<kit_iconpacks::Page>,
    /// What the other program was last told about a drop at the pointer.
    drop_accepted: Option<bool>,
    /// The socket for later starts of the program; none in tests.
    instance: Option<kit_instance::Primary>,
    /// The places, favorites and drives next to the files.
    sidebar: Sidebar,
    /// Finds the drives; used on a task, one at a time.
    scanner: Arc<Mutex<kit_volumes::Scanner>>,
    /// Whether a look at the drives is under way.
    scanning: bool,
    last_scan: Option<Instant>,
    /// Ask `lsblk` again at the next look (after mounting or unmounting).
    force_scan: bool,
    /// Whether the drives are watched at all: from the window on, not in tests.
    watch_volumes: bool,
    /// The trash folders to list instead of searching the system.
    #[cfg(test)]
    trashes_for_test: Option<Vec<PathBuf>>,
}

impl Default for Tablion {
    fn default() -> Self {
        // The texts of the file table; the application brings no module that would.
        kit_fileview::register_catalogs();
        kit_iconpicker::register_catalogs();
        kit_iconpacks::register_catalogs();
        kit_pathbar::register_catalogs();
        kit_workspaces_view::register_catalogs();
        let window: Arc<OnceLock<egui::Context>> = Arc::default();
        let wake = window.clone();
        let tasks = Tasks::new(Arc::new(move || {
            if let Some(ctx) = wake.get() {
                ctx.request_repaint();
            }
        }));
        // One writer: two saves in a row must not overtake each other.
        tasks.lane("save", 1);
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        Self {
            sidebar: Sidebar::new(Places::default(), UserDirs::parse(&home, ""), None, false),
            instance: None,
            scanner: Arc::default(),
            scanning: false,
            last_scan: None,
            force_scan: false,
            watch_volumes: false,
            tasks,
            window,
            desk: None,
            arguments: Vec::new(),
            loaded: None,
            store: None,
            home: std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/")),
            journal: None,
            jobs: None,
            clipboard: None,
            clip_problem: None,
            last_paste: None,
            reset_started: false,
            reset_asked: false,
            legacy_asked: false,
            legacy_dir: tablion_import::setup::legacy_config_dir(),
            options: crate::settings::Options::default(),
            open_with: OpenWith::default(),
            tools: Tools::new(&tablion_core::tools::Config::default()),
            about: Default::default(),
            tools_available: None,
            tools_config: tools::Config::default(),
            tools_store: None,
            tools_may_save: false,
            tools_draft: None,
            programs: crate::programs::Page::default(),
            icon_packs: None,
            drop_accepted: None,
            #[cfg(test)]
            trashes_for_test: None,
        }
    }
}

/// Whether all of the entries are on the device of the folder, so that moving them is a rename.
/// What cannot be read counts as another device: copying is the safe answer.
fn same_device(folder: &std::path::Path, targets: &[Target]) -> bool {
    let Some(wanted) = kit_fs::device(folder, true) else {
        return false;
    };
    targets.iter().all(|t| {
        let device = t
            .ident
            .map(|(d, _)| d)
            .or_else(|| kit_fs::device(&t.path, false));
        device == Some(wanted)
    })
}

impl Tablion {
    /// Tells the user about a task that did not end well. Every failure reaches the user.
    fn report_outcome(outcome: &Outcome, cx: &mut Context<'_>) {
        let text = match outcome {
            Outcome::Done | Outcome::Cancelled => return,
            Outcome::Failed(reason) => tf("task.failed", &[("reason", reason)]),
            Outcome::Panicked(reason) => tf("task.panicked", &[("reason", reason)]),
            Outcome::TimedOut => tf("task.timed_out", &[]),
            Outcome::Rejected(reason) => tf("task.rejected", &[("reason", reason)]),
        };
        tracing::warn!("{text}");
        cx.message(text);
    }
}

impl Tablion {
    /// The application with the folder the command line names, if it names one, and the groups
    /// that were saved, if there are any.
    pub fn new(argument: Option<PathBuf>, loaded: Option<Loaded>, store: Option<Store>) -> Self {
        Self {
            arguments: argument.into_iter().collect(),
            loaded,
            store,
            ..Self::default()
        }
    }

    /// The folders the command line names, opened as tabs.
    pub fn with_arguments(mut self, folders: Vec<PathBuf>) -> Self {
        self.arguments = folders;
        self
    }

    /// Wakes the window from another thread (before the window exists, nothing happens).
    pub fn wake(&self) -> kit_instance::Wake {
        let window = self.window.clone();
        Arc::new(move || {
            if let Some(ctx) = window.get() {
                ctx.request_repaint();
            }
        })
    }

    /// The socket of this copy: later starts hand their folders over through it.
    pub fn with_instance(mut self, instance: kit_instance::Primary) -> Self {
        self.instance = Some(instance);
        self
    }

    /// The sidebar as it was saved, and where to save it.
    pub fn with_places(
        mut self,
        places: Places,
        dirs: UserDirs,
        store: Option<PlacesStore>,
        may_save: bool,
    ) -> Self {
        self.sidebar = Sidebar::new(places, dirs, store, may_save);
        self
    }

    /// The icon packs of the user; they are read once the window is there.
    pub fn with_icon_packs(mut self, library: Option<kit_iconpacks::Library>) -> Self {
        self.icon_packs = library.map(|library| {
            let mut page = kit_iconpacks::Page::new(library);
            for (pack, mapping) in crate::places_icons::DOWNLOAD_MAPPINGS {
                page.extend(pack, mapping);
            }
            page
        });
        self
    }

    /// Keeps a journal of the file operations in this folder; at start it is searched for jobs
    /// that a crash interrupted.
    pub fn with_journal(mut self, dir: Option<PathBuf>) -> Self {
        self.journal = dir;
        self
    }

    /// Lists these trash folders for the trash location instead of searching the system.
    #[cfg(test)]
    pub fn with_trashes(mut self, trashes: Vec<PathBuf>) -> Self {
        self.trashes_for_test = Some(trashes);
        self
    }

    /// Uses this clipboard instead of the one of the window system (tests).
    #[cfg(test)]
    pub fn with_clipboard(mut self, clipboard: Clipboard) -> Self {
        self.clipboard = Some(clipboard);
        self
    }

    /// Connects the clipboard to the Wayland connection of the window. Without one, files can
    /// still be copied and pasted inside Tablion, and the user is told why not further.
    fn connect_clipboard(&mut self, cc: &eframe::CreationContext<'_>) {
        use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
        let ctx = cc.egui_ctx.clone();
        let wake: kit_clipboard::Wake = Arc::new(move || ctx.request_repaint());
        let connected = match (cc.display_handle(), cc.window_handle()) {
            // SAFETY: the display and the surface belong to the window, which lives until the
            // program ends; `exit` shuts the clipboard down before that.
            (Ok(display), Ok(window)) => unsafe {
                Clipboard::connect_window(display.as_raw(), window.as_raw(), wake)
            },
            (Err(e), _) | (_, Err(e)) => Err(kit_clipboard::Error::Connect(e.to_string())),
        };
        match connected {
            Ok(clipboard) => self.clipboard = Some(clipboard),
            Err(e) => {
                let reason = clip_error_text(&e);
                tracing::warn!("clipboard of the window system not used: {reason}");
                self.clip_problem = Some(tf("clip.fallback", &[("reason", &reason)]));
                self.clipboard = Some(Clipboard::memory());
            }
        }
    }

    /// Copies or cuts: the files go to the clipboard, cut ones are shown faded.
    fn clip_put(&mut self, mode: Mode, paths: Vec<PathBuf>, cx: &mut Context<'_>) {
        let Some(clipboard) = &self.clipboard else {
            cx.message(tf(
                "clip.error",
                &[("reason", &clip_error_text(&kit_clipboard::Error::Gone))],
            ));
            return;
        };
        let count = paths.len().to_string();
        let faded: std::collections::HashSet<PathBuf> = if mode == Mode::Cut {
            paths.iter().cloned().collect()
        } else {
            std::collections::HashSet::new()
        };
        match clipboard.offer(FileList { mode, paths }) {
            Ok(()) => {
                let key = if mode == Mode::Cut {
                    "clip.cut"
                } else {
                    "clip.copied"
                };
                cx.message(tf(key, &[("count", &count)]));
            }
            Err(e) => {
                cx.message(tf("clip.error", &[("reason", &clip_error_text(&e))]));
                return;
            }
        }
        if let Some(desk) = self.desk.as_mut() {
            desk.set_dimmed(faded);
        }
    }

    /// Reads the clipboard on a task and pastes what it holds into the folder.
    fn clip_paste(&mut self, folder: PathBuf) {
        let now = Instant::now();
        if self
            .last_paste
            .is_some_and(|at| now.duration_since(at) < PASTE_DEBOUNCE)
        {
            return;
        }
        self.last_paste = Some(now);
        let Some(clipboard) = self.clipboard.clone() else {
            return;
        };
        self.tasks.spawn(Spec::lane("paste"), move |job| {
            let result = clipboard.read_files(PASTE_WAIT);
            job.send(Report::Pasted { folder, result });
            Ok(())
        });
    }

    /// The engine, made when the window is known.
    fn jobs(&mut self, ctx: &egui::Context) -> &mut Jobs {
        self.jobs.get_or_insert_with(|| {
            let ctx = ctx.clone();
            let jobs = Jobs::new(
                self.journal.clone(),
                Arc::new(move || ctx.request_repaint()),
            );
            if let Some(dir) = &self.journal {
                // Reading the journal and cleaning up after a crash touch the disk: not on
                // this thread. The result comes back as a task message.
                let journal = kit_fileops::engine::Journal::new(dir.clone());
                self.tasks.spawn(Spec::lane("journal"), move |job| {
                    job.send(Report::Recovered(journal.recover()));
                    Ok(())
                });
            }
            jobs
        })
    }

    /// The desk, made when the window is known.
    fn desk(&mut self, ctx: &egui::Context) -> &mut Desk {
        let _ = self.window.set(ctx.clone());
        self.desk.get_or_insert_with(|| {
            let ctx = ctx.clone();
            let mut desk = Desk::new(
                self.loaded.take(),
                self.store.clone(),
                self.home.clone(),
                Arc::new(move || ctx.request_repaint()),
            );
            #[cfg(test)]
            if let Some(trashes) = self.trashes_for_test.take() {
                desk.set_trashes_for_test(trashes);
            }
            desk.set_options(&self.options);
            for folder in std::mem::take(&mut self.arguments) {
                desk.open_folder(folder);
            }
            desk
        })
    }

    #[cfg(test)]
    pub fn pane_rows(&self) -> &[kit_fs::Row] {
        self.desk.as_ref().map_or(&[], Desk::rows)
    }

    #[cfg(test)]
    pub fn pane_folder(&self) -> Option<&std::path::Path> {
        self.desk.as_ref().and_then(Desk::folder)
    }

    /// What the user set up for the programs that do archives and the like.
    pub fn with_tools(
        mut self,
        config: tools::Config,
        store: tools::ConfigStore,
        may_save: bool,
    ) -> Self {
        self.tools = Tools::new(&config);
        self.tools_config = config;
        self.tools_store = Some(std::sync::Arc::new(store));
        self.tools_may_save = may_save;
        self
    }

    /// Uses these programs for "Open with" instead of the ones of the system (tests).
    #[cfg(test)]
    pub fn with_open_with(mut self, open_with: OpenWith) -> Self {
        self.open_with = open_with;
        self
    }

    /// Opens the context menu of the focused pane, as a right click would.
    #[cfg(test)]
    pub fn open_menu_for_test(&mut self) {
        let mut effects = Vec::new();
        if let Some(desk) = self.desk.as_mut() {
            desk.open_menu_for_test(&mut effects);
        }
        for effect in effects {
            if let Effect::OpenWithList(paths) = effect {
                self.list_open_with(paths);
            }
        }
    }

    /// Carries out a drop of files from another program on a folder.
    #[cfg(test)]
    pub fn drop_from_outside_for_test(
        &mut self,
        content: kit_clipboard::DropContent,
        action: kit_clipboard::DragAction,
        folder: PathBuf,
        ctx: &egui::Context,
    ) -> Option<String> {
        self.jobs(ctx);
        let offer = kit_dnd::Offer {
            folder,
            label: String::new(),
            device: None,
        };
        self.dropped_from_outside(Ok(content), action, Some((offer, true)))
    }

    /// The drag leaves the window.
    #[cfg(test)]
    pub fn drag_out_for_test(&mut self, payload: kit_dnd::Payload) -> Option<String> {
        self.drag_out(payload)
    }

    /// Carries out a drop as the desk reports it.
    #[cfg(test)]
    pub fn drop_for_test(&mut self, drop: kit_dnd::Drop, ctx: &egui::Context) {
        self.jobs(ctx);
        self.dropped(drop);
    }

    /// The user's edits on the page "External programs", written at once.
    #[cfg(test)]
    pub fn change_programs_for_test(
        &mut self,
        changes: Vec<crate::programs::Change>,
        ctx: &egui::Context,
    ) {
        let _ = ctx;
        Self::edit_programs(&mut self.tools_config, &mut self.programs, changes);
        self.tools = Tools::new(&self.tools_config);
        self.save_tools();
    }

    /// Takes over the files of the old version from this folder, as the page "Data" does.
    #[cfg(test)]
    pub fn take_legacy_for_test(&mut self, dir: PathBuf) {
        self.legacy_dir = dir;
        self.start_legacy_import();
    }

    #[cfg(test)]
    pub fn places_for_test(&self) -> &tablion_core::Places {
        self.sidebar.places_for_test()
    }

    #[cfg(test)]
    pub fn tools_for_test(&self) -> &Tools {
        &self.tools
    }

    #[cfg(test)]
    pub fn menu_apps_for_test(&self) -> Option<Vec<AppChoice>> {
        self.desk.as_ref().and_then(Desk::menu_apps_for_test)
    }

    #[cfg(test)]
    pub fn enabled_for_test(&self, command: &str) -> bool {
        Application::enabled(self, command).unwrap_or(true)
    }

    #[cfg(test)]
    pub fn request_for_test(&mut self, action: crate::fileops::FileAction, ctx: &egui::Context) {
        self.jobs(ctx).request(action);
    }

    #[cfg(test)]
    pub fn jobs_mut(&mut self) -> Option<&mut Jobs> {
        self.jobs.as_mut()
    }

    #[cfg(test)]
    pub fn desk_mut(&mut self) -> Option<&mut Desk> {
        self.desk.as_mut()
    }

    /// Opens a file with the program of the system. It waits for that program to take it, so it
    /// runs on a task, not on the window thread.
    fn open(&self, path: PathBuf) {
        // A double click on a program starts it, or edits it when the settings say so.
        let wants_editor = self.options.double_click_edits;
        let editor = self.options.editor.clone();
        self.tasks.spawn(Spec::lane("open"), move |_| {
            if wants_editor
                && tablion_core::editor::is_editable(&path)
                && tablion_core::editor::is_program(
                    &path,
                    tablion_core::editor::is_executable(&path),
                )
            {
                return Self::edit_file(&path, &editor);
            }
            kit_fileops::open(&path).map_err(|e| match e {
                FsError::System(path, text) => Stop::failed(format!("{}: {text}", path.display())),
                other => Stop::failed(format!("{other:?}")),
            })
        });
    }

    fn edit(&self, path: PathBuf) {
        let editor = self.options.editor.clone();
        self.tasks
            .spawn(Spec::lane("open"), move |_| Self::edit_file(&path, &editor));
    }

    /// Opens a file in the editor of the settings (the environment variable wins); without one
    /// with the program of the desktop for its type.
    fn edit_file(path: &Path, setting: &str) -> Result<(), Stop> {
        let env = std::env::var("TABLION_EDITOR").ok();
        match tablion_core::editor::preferred(env.as_deref(), setting) {
            Some(editor) => tablion_core::editor::spawn(editor, path).map_err(Stop::failed),
            None => kit_fileops::open(path).map_err(|e| match e {
                FsError::System(path, text) => Stop::failed(format!("{}: {text}", path.display())),
                other => Stop::failed(format!("{other:?}")),
            }),
        }
    }

    /// Entries were dropped on a folder. Without a key held and without knowing the device of the
    /// folder, a task finds out whether the entries are on it (moved) or elsewhere (copied).
    fn dropped(&mut self, drop: kit_dnd::Drop) {
        let Drop {
            items,
            folder,
            action,
        } = drop;
        let targets: Vec<Target> = items
            .into_iter()
            .map(|i| Target {
                name: i
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                path: i.path,
                ident: i.ident,
                is_dir: i.is_dir,
            })
            .collect();
        match action {
            DndAction::Link => self.request(FileAction::Link { folder, targets }),
            DndAction::Copy => self.request(FileAction::Transfer {
                folder,
                targets,
                copy: true,
            }),
            DndAction::Move => self.request(FileAction::Transfer {
                folder,
                targets,
                copy: false,
            }),
            DndAction::Auto => {
                self.tasks.spawn(Spec::lane("drop"), move |job| {
                    let copy = !same_device(&folder, &targets);
                    job.send(Report::DropSettled {
                        folder,
                        targets,
                        copy,
                    });
                    Ok(())
                });
            }
        }
    }

    /// Files from another program were dropped on the window. They go into the folder under the
    /// pointer when the drop was over one; the drag says whether to copy or move.
    fn dropped_from_outside(
        &mut self,
        content: Result<kit_clipboard::DropContent, kit_clipboard::Error>,
        action: kit_clipboard::DragAction,
        target: Option<(kit_dnd::Offer, bool)>,
    ) -> Option<String> {
        let (offer, true) = target? else {
            return None;
        };
        let folder = offer.folder;
        match content {
            Ok(kit_clipboard::DropContent::Files(list)) => {
                let targets = list
                    .paths
                    .into_iter()
                    .map(|path| Target {
                        name: path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        path,
                        ident: None,
                        is_dir: false,
                    })
                    .collect();
                self.request(FileAction::Transfer {
                    folder,
                    targets,
                    copy: action == kit_clipboard::DragAction::Copy,
                });
            }
            Ok(kit_clipboard::DropContent::Ark { service, path }) => {
                self.tasks.spawn(Spec::lane("ark"), move |job| {
                    kit_clipboard::extract_ark(&service, &path, &folder)
                        .map_err(|e| Stop::failed(clip_error_text(&e)))?;
                    job.send(Report::Extracted);
                    Ok(())
                });
                return Some(t("dnd.ark.extracting").to_owned());
            }
            Err(e) => return Some(tf("dnd.drop_error", &[("reason", &clip_error_text(&e))])),
        }
        None
    }

    /// Our drag has left the window: the window system carries it on to other programs.
    fn drag_out(&mut self, payload: kit_dnd::Payload) -> Option<String> {
        let clipboard = self.clipboard.as_ref()?;
        let list = FileList {
            mode: Mode::Copy,
            paths: payload.items.into_iter().map(|i| i.path).collect(),
        };
        clipboard
            .start_drag(list)
            .err()
            .map(|e| tf("dnd.drag_error", &[("reason", &clip_error_text(&e))]))
    }

    fn request(&mut self, action: FileAction) {
        if let Some(ctx) = self.window.get().cloned() {
            self.jobs(&ctx).request(action);
        }
    }

    /// Looks up the programs that open the first of these files, on a task, and reports them.
    fn list_open_with(&self, paths: Vec<PathBuf>) {
        let open_with = self.open_with.clone();
        self.tasks.spawn(Spec::lane("open-with"), move |job| {
            let apps = paths.first().map(|p| open_with.list(p)).unwrap_or_default();
            job.send(Report::OpenWith { paths, apps });
            Ok(())
        });
    }

    /// Starts a program of the desktop with the files, on a task.
    fn launch_with(&self, app: String, paths: Vec<PathBuf>) {
        let open_with = self.open_with.clone();
        self.tasks.spawn(Spec::lane("open"), move |_| {
            open_with.launch(&app, &paths).map_err(Stop::failed)
        });
    }

    /// Reads the session of the old version on a task and reports what it holds.
    fn read_legacy(&self, path: PathBuf) {
        self.tasks.spawn(Spec::lane("import"), move |job| {
            let result = tablion_import::read_file(&path);
            job.send(Report::Legacy { path, result });
            Ok(())
        });
    }

    /// Writes the saved state on a task of its own.
    fn write(&self, store: Store, json: String) {
        if self.reset_started {
            return;
        }
        self.tasks.spawn(Spec::lane("save"), move |_| {
            store
                .write(&json)
                .map_err(|e| Stop::failed(format!("{}: {e}", store.path().display())))
        });
    }

    /// Carries out what the sidebar asked for.
    fn handle_side(&mut self, events: Vec<SideEvent>, cx: &mut Context<'_>) {
        for event in events {
            match event {
                SideEvent::Go(folder) => {
                    if let Some(desk) = self.desk.as_mut() {
                        desk.go_focused(folder);
                    }
                }
                SideEvent::NewTab(folder) => {
                    if let Some(desk) = self.desk.as_mut() {
                        desk.open_folder(folder);
                    }
                }
                SideEvent::Write { store, json } => self.write_places(store, json),
                SideEvent::Message(text) => cx.message(text),
                SideEvent::Mount(device) => self.mount_volume(device),
                SideEvent::Unmount { volume, eject } => self.unmount_volume(volume, eject),
            }
        }
    }

    /// Opens what later starts of the program asked for, and brings the window forward.
    fn take_requests(&mut self, ctx: &egui::Context) {
        let Some(instance) = &self.instance else {
            return;
        };
        let requests = instance.poll();
        if requests.is_empty() {
            return;
        }
        let desk = self.desk(ctx);
        for folder in requests.into_iter().flat_map(|r| r.folders) {
            desk.open_folder(folder);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Reads an entry for the dialog "Properties" on a task.
    fn read_properties(&self, path: PathBuf) {
        let open_with = self.open_with.clone();
        self.tasks.spawn(Spec::lane("properties"), move |job| {
            let result = tablion_core::properties::read(&path)
                .map(|props| {
                    let (mime, apps) = open_with.info(&path);
                    crate::properties::Loaded { props, mime, apps }
                })
                .map_err(|e| e.to_string());
            job.send(Report::Properties { path, result });
            Ok(())
        });
    }

    /// Makes a program the default for a type, on a task: `mimeapps.list` is written.
    fn set_default_app(&self, mime: String, id: String) {
        let open_with = self.open_with.clone();
        self.tasks.spawn(Spec::lane("open-with"), move |job| {
            job.send(Report::DefaultApp(open_with.set_default(&mime, &id)));
            Ok(())
        });
    }

    /// The page "Data" of the settings: back to the defaults, back to the factory state.
    fn data_page(&mut self, ui: &mut egui::Ui, cx: &mut Context<'_>) {
        ui.label(egui::RichText::new(t("data.session")).strong());
        ui.add(egui::Label::new(egui::RichText::new(t("data.session.hint")).weak()).wrap());
        ui.horizontal(|ui| {
            for command in ["session.export", "session.import"] {
                if ui
                    .add(kit_app::push_button(t(&format!("command.{command}"))))
                    .clicked()
                {
                    cx.command(command.to_owned());
                }
            }
        });
        ui.add_space(14.0);
        ui.label(egui::RichText::new(t("data.legacy")).strong());
        ui.add(egui::Label::new(egui::RichText::new(t("data.legacy.hint")).weak()).wrap());
        if self.legacy_asked {
            ui.add(egui::Label::new(t("data.legacy.ask")).wrap());
            ui.horizontal(|ui| {
                if ui.add(kit_app::push_button(t("data.legacy.yes"))).clicked() {
                    self.legacy_asked = false;
                    self.start_legacy_import();
                }
                if ui.add(kit_app::push_button(t("dialog.cancel"))).clicked() {
                    self.legacy_asked = false;
                }
            });
        } else if ui
            .add(kit_app::push_button(t("data.legacy.button")))
            .clicked()
        {
            self.legacy_asked = true;
        }
        ui.add_space(14.0);
        ui.label(egui::RichText::new(t("data.settings")).strong());
        ui.add(egui::Label::new(egui::RichText::new(t("data.settings.hint")).weak()).wrap());
        if ui
            .add(kit_app::push_button(t("data.settings.reset")))
            .clicked()
        {
            cx.reset_settings();
        }
        ui.add_space(14.0);
        ui.label(egui::RichText::new(t("data.factory")).strong());
        ui.add(egui::Label::new(egui::RichText::new(t("data.factory.hint")).weak()).wrap());
        if !self.reset_asked {
            if ui
                .add(kit_app::push_button(t("data.factory.reset")))
                .clicked()
            {
                self.reset_asked = true;
            }
            return;
        }
        ui.add(egui::Label::new(t("data.factory.ask")).wrap());
        ui.horizontal(|ui| {
            if ui
                .add(kit_app::push_button(t("data.factory.yes")))
                .clicked()
            {
                self.reset_asked = false;
                cx.reset_settings();
                self.start_reset();
            }
            if ui.add(kit_app::push_button(t("dialog.cancel"))).clicked() {
                self.reset_asked = false;
            }
        });
    }

    /// Shows the file dialog of an installed program on a task. Without one an import falls back
    /// to the session of the old version, and an export says what is missing.
    fn choose_file(&mut self, purpose: FilePurpose, start: PathBuf, cx: &mut Context<'_>) {
        if !self.tools.can_choose_file() {
            match (purpose, self.desk.as_mut()) {
                (FilePurpose::ImportSession, Some(desk)) => {
                    let mut effects = Vec::new();
                    desk.import_from(Desk::legacy_path(), &mut effects);
                    self.handle(effects, cx);
                }
                _ => cx.message(t("session.no_dialog").to_owned()),
            }
            return;
        }
        let (capability, title) = match purpose {
            FilePurpose::ImportSession => (
                tablion_core::tools::DIALOG_OPEN,
                t("session.import_title").to_owned(),
            ),
            FilePurpose::ExportSession => (
                tablion_core::tools::DIALOG_SAVE,
                t("session.export_title").to_owned(),
            ),
        };
        let tools = self.tools.clone();
        self.tasks.spawn(Spec::lane("dialog"), move |job| {
            let result = tools
                .choose_file(capability, &start, &title)
                .map_err(|e| Self::tool_message(capability, Err(e)));
            job.send(Report::FileChosen { purpose, result });
            Ok(())
        });
    }

    /// Reads the sidebar and the settings of the old version on a task.
    fn start_legacy_import(&self) {
        let dir = self.legacy_dir.clone();
        self.tasks.spawn(Spec::lane("import"), move |job| {
            job.send(Report::LegacySetup(tablion_import::setup::read_dir(&dir)));
            Ok(())
        });
    }

    /// Puts what was read of the old version in place: the sidebar replaces the one shown, the
    /// settings are set one by one.
    fn take_legacy(&mut self, setup: tablion_import::setup::Setup, cx: &mut Context<'_>) {
        if setup.places.is_none() && setup.settings.is_none() {
            cx.message(tf(
                "data.legacy.nothing",
                &[("folder", &self.legacy_dir.display().to_string())],
            ));
            return;
        }
        let count = setup.settings.as_ref().map_or(0, Vec::len);
        if let Some(places) = setup.places {
            self.sidebar.replace(places);
        }
        for (key, value) in setup.settings.into_iter().flatten() {
            cx.set_setting(key, value);
        }
        cx.message(tf(
            "data.legacy.done",
            &[
                ("favorites", &setup.favorites.to_string()),
                ("remote", &setup.remote.to_string()),
                ("settings", &count.to_string()),
                ("left", &setup.left_out.to_string()),
            ],
        ));
    }

    /// Writes the exported session on a task.
    fn write_export(&self, mut path: PathBuf, text: String) {
        if path.extension().is_none() {
            path.set_extension("json");
        }
        self.tasks.spawn(Spec::lane("export"), move |job| {
            let result = tablion_core::bundle::save(&path, &text)
                .map(|()| path.clone())
                .map_err(|e| format!("{}: {e}", path.display()));
            job.send(Report::Exported(result));
            Ok(())
        });
    }

    /// Puts the files of Tablion aside on a task (after the saves that are under way, they run
    /// on the same lane); the window closes when that is done.
    fn start_reset(&mut self) {
        self.reset_started = true;
        let mut files = Vec::new();
        if let Some(state) = kit_settings::state_dir() {
            files.push(Store::new(&state).path().to_owned());
        }
        if let Some(data) = kit_settings::data_dir() {
            files.push(PlacesStore::new(&data).path().to_owned());
        }
        if let Some(config) = kit_settings::config_dir() {
            files.push(config.join("tools.json"));
            // Not the packs, which are shared with other applications.
            files.push(config.join("iconpack"));
            files.push(config.join("icons.jsonc"));
        }
        self.tasks.spawn(Spec::lane("save"), move |job| {
            job.send(Report::ResetDone(tablion_core::reset::put_aside(&files)));
            Ok(())
        });
    }

    /// Applies what the user did on the page "External programs" to a configuration.
    fn edit_programs(
        config: &mut tools::Config,
        page: &mut crate::programs::Page,
        changes: Vec<crate::programs::Change>,
    ) {
        use crate::programs::Change;
        use tablion_core::tools_setup as setup;
        let builtin = tools::builtin_providers();
        for change in changes {
            match change {
                Change::Choose { function, provider } => {
                    setup::set_choice(config, &function, provider.as_deref());
                }
                Change::Command {
                    provider,
                    function,
                    words,
                } => setup::set_command(config, &builtin, &provider, &function, words),
                Change::Program { provider, program } => {
                    setup::set_program(config, &builtin, &provider, &program);
                }
                Change::Add { name, program } => {
                    // Only an empty name or program is refused, and the page does not send those.
                    let _ = setup::add_provider(config, &builtin, &name, &program);
                }
                Change::Reset(id) => {
                    setup::reset_provider(config, &id);
                    page.forget_drafts();
                }
                Change::ResetAll => {
                    *config = tools::Config::default();
                    page.forget_drafts();
                }
            }
        }
    }

    /// The page "External programs": it works on a copy until "OK" or "Apply".
    fn programs_page(&mut self, ui: &mut egui::Ui) {
        let mut draft = self
            .tools_draft
            .take()
            .unwrap_or_else(|| Box::new((self.tools_config.clone(), self.tools.clone())));
        let (config, tools) = &mut *draft;
        let changes = self.programs.ui(ui, tools, config);
        if !changes.is_empty() {
            Self::edit_programs(config, &mut self.programs, changes);
            *tools = Tools::new(config);
            // Which of the programs named now are installed.
            let tools = tools.clone();
            self.tasks.spawn(Spec::lane("tools-draft"), move |job| {
                job.send(Report::ProgramsLooked(tools.installed_programs()));
                Ok(())
            });
            ui.ctx().request_repaint();
        }
        self.tools_draft = Some(draft);
    }

    /// Whether the programs were set up differently and that is not applied yet.
    fn programs_dirty(&self) -> bool {
        self.tools_draft
            .as_ref()
            .is_some_and(|draft| draft.0 != self.tools_config)
    }

    /// Writes the setup of the programs on a task, and looks at the system again.
    fn save_tools(&mut self) {
        self.look_for_tools();
        let Some(store) = self.tools_store.clone() else {
            return;
        };
        if !self.tools_may_save || self.reset_started {
            return;
        }
        let config = self.tools_config.clone();
        self.tasks.spawn(Spec::lane("tools-config"), move |_job| {
            // The setup stays in memory for this run if the file cannot be written.
            let _ = store.save(&config);
            Ok(())
        });
    }

    /// Looks on a task for the programs that serve the archive functions.
    fn look_for_tools(&self) {
        let tools = self.tools.clone();
        self.tasks.spawn(Spec::lane("tools"), move |job| {
            job.send(Report::ToolsAvailable(tools.available()));
            job.send(Report::ProgramsLooked(tools.installed_programs()));
            Ok(())
        });
    }

    /// Hands the selected files of the focused pane to the program for this function, on a task.
    fn run_tool(&mut self, capability: &str) {
        let Some(desk) = self.desk.as_ref() else {
            return;
        };
        // What is selected now, as it was shown (R5); nothing selected, nothing done.
        let paths: Vec<PathBuf> = desk
            .selected_targets()
            .into_iter()
            .map(|t| t.path)
            .collect();
        if paths.is_empty() {
            return;
        }
        let tools = self.tools.clone();
        let capability = capability.to_owned();
        self.tasks.spawn(Spec::lane("tools"), move |job| {
            let result = tools.run(&capability, &[("files", tools::Value::Paths(paths))]);
            job.send(Report::ToolRan { capability, result });
            Ok(())
        });
    }

    /// The words for what a program did or why it could not.
    fn tool_message(capability: &str, result: Result<tools::Done, tools::ToolError>) -> String {
        let what = t(&format!("command.{capability}")).to_owned();
        match result {
            Ok(done) if done.finished.success() => {
                tf("tools.done", &[("tool", &done.provider), ("what", &what)])
            }
            Ok(done) => {
                let code = done
                    .finished
                    .code
                    .map_or_else(|| "–".to_owned(), |c| c.to_string());
                let mut text = tf(
                    "tools.failed",
                    &[("tool", &done.provider), ("what", &what), ("code", &code)],
                );
                if !done.finished.stderr.is_empty() {
                    text = format!("{text} {}", first_line(&done.finished.stderr));
                }
                text
            }
            Err(tools::ToolError::NoProvider) => tf("tools.none", &[("what", &what)]),
            Err(tools::ToolError::NotInstalled { provider, program }) => tf(
                "tools.missing",
                &[("what", &what), ("tool", &provider), ("program", &program)],
            ),
            Err(tools::ToolError::Template(e)) => tf(
                "tools.bad_command",
                &[("what", &what), ("reason", &e.to_string())],
            ),
            Err(tools::ToolError::Run(e)) => tf(
                "tools.not_started",
                &[("what", &what), ("reason", &e.to_string())],
            ),
        }
    }

    /// Reads what the dialog "About" shows, on a task.
    fn look_up_about(&self) {
        self.tasks.spawn(Spec::lane("about"), |job| {
            job.send(Report::About(Box::new(crate::about::gather())));
            Ok(())
        });
    }

    fn look_up_dialog_icon(&self) {
        self.tasks.spawn(Spec::lane("dialog-icon"), |job| {
            job.send(Report::DialogIcon(crate::about::header_icon()));
            Ok(())
        });
    }

    /// Makes Tablion the program for folders, on a task: files are read and written.
    fn make_default_manager(&self) {
        let open_with = self.open_with.clone();
        self.tasks.spawn(Spec::lane("open-with"), move |job| {
            let result = std::env::current_exe()
                .map_err(|e| e.to_string())
                .and_then(|exe| open_with.make_default(&kit_xdg::Dirs::from_env(), &exe));
            job.send(Report::DefaultManager(result));
            Ok(())
        });
    }

    /// Looks at the drives on a task and reports them if they changed.
    fn scan_volumes(&mut self) {
        self.scanning = true;
        self.last_scan = Some(Instant::now());
        let scanner = self.scanner.clone();
        let force = std::mem::take(&mut self.force_scan);
        self.tasks.spawn(Spec::lane("volumes"), move |job| {
            let found = scanner.lock().ok().and_then(|mut s| s.scan(force));
            if let Some(found) = found {
                job.send(Report::Volumes(found));
            }
            job.send(Report::ScanDone);
            Ok(())
        });
    }

    /// Mounts a drive on a task; when it is done the folder is shown.
    fn mount_volume(&mut self, device: String) {
        self.force_scan = true;
        self.tasks.spawn(Spec::lane("volume-actions"), move |job| {
            job.send(Report::Mounted(kit_volumes::mount(&device)));
            Ok(())
        });
    }

    /// Unmounts a drive on a task, and powers the disk off for an eject.
    fn unmount_volume(&mut self, volume: kit_volumes::Volume, eject: bool) {
        self.force_scan = true;
        self.tasks.spawn(Spec::lane("volume-actions"), move |job| {
            let name = match volume.name() {
                n if n.is_empty() => volume.point.as_ref().map(|p| p.display().to_string()),
                n => Some(n),
            }
            .unwrap_or_default();
            let result = if eject {
                kit_volumes::eject(&volume)
            } else {
                kit_volumes::unmount(&volume)
            };
            job.send(Report::Unmounted {
                name,
                eject,
                result,
            });
            Ok(())
        });
    }

    /// Writes the sidebar on a task of its own, in line with the other saves.
    fn write_places(&self, store: PlacesStore, json: String) {
        if self.reset_started {
            return;
        }
        self.tasks.spawn(Spec::lane("save"), move |_| {
            store
                .write(&json)
                .map_err(|e| Stop::failed(format!("{}: {e}", store.path().display())))
        });
    }

    /// Carries out what the desk asked for.
    fn handle(&mut self, effects: Vec<Effect>, cx: &mut Context<'_>) {
        for effect in effects {
            match effect {
                Effect::Open(path) => self.open(path),
                Effect::Edit(path) => self.edit(path),
                Effect::ChooseFile { purpose, start } => self.choose_file(purpose, start, cx),
                Effect::Command(command) => cx.command(command),
                Effect::Write { store, json } => self.write(store, json),
                Effect::Message(text) => cx.message(text),
                Effect::ReadLegacy(path) => self.read_legacy(path),
                Effect::ReadProperties(path) => self.read_properties(path),
                Effect::SetDefaultApp { mime, id } => self.set_default_app(mime, id),
                Effect::File(action) => {
                    if let Some(ctx) = self.window.get().cloned() {
                        self.jobs(&ctx).request(action);
                    }
                }
                Effect::Clip(ClipAction::Copy(paths)) => self.clip_put(Mode::Copy, paths, cx),
                Effect::Clip(ClipAction::Cut(paths)) => self.clip_put(Mode::Cut, paths, cx),
                Effect::Clip(ClipAction::Paste(folder)) => self.clip_paste(folder),
                Effect::Drop(drop) => self.dropped(drop),
                Effect::DragOut(payload) => {
                    if let Some(text) = self.drag_out(payload) {
                        cx.message(text);
                    }
                }
                Effect::OpenWithList(paths) => self.list_open_with(paths),
                Effect::OpenWith { app, paths } => self.launch_with(app, paths),
            }
        }
    }
}

/// The gear at the right end of the line below the sidebar.
fn settings_button(ui: &mut egui::Ui, cx: &mut Context<'_>) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
        let visuals = ui.visuals();
        let lit = response.hovered() || response.has_focus();
        let color = if lit {
            ui.painter()
                .rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
            visuals.strong_text_color()
        } else {
            visuals.weak_text_color()
        };
        kit_icons::icon_at(
            ui.painter(),
            "activity.settings",
            rect.center(),
            24.0,
            color,
        );
        let mut tip = t("command.app.settings").trim_end_matches('…').to_owned();
        if let Some(keys) = cx.shortcut("app.settings") {
            tip = format!("{tip} ({keys})");
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, t("command.app.settings"))
        });
        if response.on_hover_text(tip).clicked() {
            cx.command("app.settings".to_owned());
        }
    });
}

impl Application for Tablion {
    fn catalogs(&self) -> Catalogs {
        Catalogs {
            en: include_str!("../catalogs/en.json"),
            de: include_str!("../catalogs/de.json"),
        }
    }

    fn commands(&self) -> &'static [CommandDef] {
        COMMANDS
    }

    fn keybindings(&self) -> Option<&'static str> {
        Some(KEYS)
    }

    fn settings_pages(&self) -> &'static [&'static str] {
        &["iconpacks", "iconmapping", "programs", "data"]
    }

    fn settings_page_ui(&mut self, page: &str, ui: &mut egui::Ui, cx: &mut Context<'_>) {
        match page {
            "data" => self.data_page(ui, cx),
            "programs" => self.programs_page(ui),
            "iconpacks" => {
                if let Some(page) = &mut self.icon_packs {
                    page.ui(ui);
                }
            }
            "iconmapping" => {
                if let Some(page) = &mut self.icon_packs {
                    page.mapping_ui(ui);
                }
            }
            _ => {}
        }
    }

    fn settings_groups(&self) -> &'static [kit_app::SettingsGroup] {
        crate::settings::GROUPS
    }

    fn settings_page_texts(&self, page: &str) -> &'static [&'static str] {
        match page {
            "programs" => &[
                "programs.hint",
                "programs.group.archive",
                "programs.group.dialog",
                "programs.providers",
                "programs.add",
            ],
            "iconpacks" => &[
                "iconpacks.interface",
                "iconpacks.add_folder",
                "iconpacks.add_zip",
                "iconpacks.download.title",
                "iconpacks.hint",
            ],
            "iconmapping" => &[
                "iconpacks.map.edit",
                "iconpacks.map.mine",
                "iconpacks.map.change",
            ],
            "data" => &[
                "data.session",
                "data.session.hint",
                "data.legacy",
                "data.legacy.hint",
                "data.settings",
                "data.settings.hint",
                "data.factory",
                "data.factory.hint",
            ],
            _ => &[],
        }
    }

    fn settings_dirty(&self) -> bool {
        self.programs_dirty()
            || self
                .icon_packs
                .as_ref()
                .is_some_and(kit_iconpacks::Page::dirty)
    }

    fn settings_apply(&mut self, _cx: &mut Context<'_>) {
        if let (Some(page), Some(ctx)) = (&mut self.icon_packs, self.window.get()) {
            page.apply(ctx);
        }
        if !self.programs_dirty() {
            return;
        }
        if let Some(draft) = self.tools_draft.take() {
            (self.tools_config, self.tools) = *draft;
            self.save_tools();
        }
    }

    fn settings_closed(&mut self) {
        self.legacy_asked = false;
        self.reset_asked = false;
        if let Some(page) = &mut self.icon_packs {
            page.closed();
        }
        if self.tools_draft.take().is_some() {
            self.programs.forget_drafts();
            // The page may have looked for programs that were not taken over.
            self.look_for_tools();
        }
    }

    fn about_actions(&mut self, ui: &mut egui::Ui, _cx: &mut Context<'_>) {
        self.about.actions(ui);
    }

    fn about_dialog(&mut self, ui: &mut egui::Ui, _cx: &mut Context<'_>) -> bool {
        if self.about.opened(ui.ctx()) {
            self.look_up_about();
        }
        match self.about.ui(ui) {
            Some(crate::about::Action::Open(path)) => self.open(path),
            Some(crate::about::Action::MakeDefault) => self.make_default_manager(),
            None => {}
        }
        true
    }

    fn settings(&self) -> Vec<kit_app::SettingDef> {
        crate::settings::definitions()
    }

    /// One short menu at the left of the groups, as the old version had it; no menu bar.
    fn navigation(&self) -> Navigation {
        Navigation::BurgerOnly
    }

    fn places_burger_menu(&self) -> bool {
        true
    }

    // Not shown while the burger menu is the only one.
    fn menus(&self, menus: &mut Vec<Menu>) {
        if let Some(view) = menus.iter_mut().find(|m| m.id == "view") {
            view.items.extend([
                MenuItem::Separator,
                MenuItem::Command("nav.back"),
                MenuItem::Command("nav.forward"),
                MenuItem::Command("nav.up"),
                MenuItem::Command("nav.trash"),
                MenuItem::Command("nav.search"),
                MenuItem::Separator,
                MenuItem::Command("view.hidden"),
                MenuItem::Command("view.refresh"),
                MenuItem::Separator,
                MenuItem::Command("view.details"),
                MenuItem::Command("view.icons"),
                MenuItem::Command("view.compact"),
                MenuItem::Separator,
                MenuItem::Command("view.zoomIn"),
                MenuItem::Command("view.zoomOut"),
                MenuItem::Command("view.zoomReset"),
                MenuItem::Separator,
                MenuItem::Command("view.sortName"),
                MenuItem::Command("view.sortSize"),
                MenuItem::Command("view.sortKind"),
                MenuItem::Command("view.sortModified"),
                MenuItem::Command("view.sortOriginal"),
                MenuItem::Command("view.sortDeleted"),
                MenuItem::Command("view.sortDescending"),
                MenuItem::Separator,
                MenuItem::Command("view.columnSize"),
                MenuItem::Command("view.columnKind"),
                MenuItem::Command("view.columnModified"),
                MenuItem::Command("view.columnOriginal"),
                MenuItem::Command("view.columnDeleted"),
                MenuItem::Separator,
                MenuItem::Command("view.reset"),
            ]);
        }
        if let Some(edit) = menus.iter_mut().find(|m| m.id == "edit") {
            edit.items.extend([
                MenuItem::Separator,
                MenuItem::Command("file.cut"),
                MenuItem::Command("file.copy"),
                MenuItem::Command("file.paste"),
            ]);
        }
        if let Some(file) = menus.iter_mut().find(|m| m.id == "file") {
            file.items.splice(
                0..0,
                [
                    MenuItem::Command("file.newFolder"),
                    MenuItem::Command("file.newFile"),
                    MenuItem::Separator,
                    MenuItem::Command("file.open"),
                    MenuItem::Command("file.openTab"),
                    MenuItem::Command("file.edit"),
                    MenuItem::Command("file.copyPath"),
                    MenuItem::Separator,
                    MenuItem::Command("archive.extractHere"),
                    MenuItem::Command("archive.extractTo"),
                    MenuItem::Command("archive.compress"),
                    MenuItem::Command("archive.compressZip"),
                    MenuItem::Command("archive.compressTarGz"),
                    MenuItem::Separator,
                    MenuItem::Command("file.rename"),
                    MenuItem::Command("file.duplicate"),
                    MenuItem::Command("file.link"),
                    MenuItem::Command("file.trash"),
                    MenuItem::Command("file.delete"),
                    MenuItem::Separator,
                    MenuItem::Command("file.restore"),
                    MenuItem::Command("file.emptyTrash"),
                    MenuItem::Separator,
                    MenuItem::Command("file.properties"),
                    MenuItem::Separator,
                    MenuItem::Command("job.panel"),
                    MenuItem::Command("job.cancel"),
                    MenuItem::Separator,
                    MenuItem::Command("app.defaultManager"),
                    MenuItem::Separator,
                ],
            );
        }
        let tabs = Menu {
            id: "tabs",
            items: vec![
                MenuItem::Command("tab.new"),
                MenuItem::Command("tab.reopen"),
                MenuItem::Command("tab.pin"),
                MenuItem::Command("app.closeTab"),
                MenuItem::Separator,
                MenuItem::Command("app.nextTab"),
                MenuItem::Command("app.previousTab"),
                MenuItem::Separator,
                MenuItem::Command("split.one"),
                MenuItem::Command("split.two"),
                MenuItem::Command("split.four"),
                MenuItem::Command("split.toggle"),
                MenuItem::Command("pane.next"),
                MenuItem::Separator,
                MenuItem::Command("group.group"),
                MenuItem::Command("group.new"),
                MenuItem::Command("group.copy"),
                MenuItem::Command("group.rename"),
                MenuItem::Command("group.close"),
                MenuItem::Separator,
                MenuItem::Command("session.import"),
                MenuItem::Command("session.export"),
            ],
        };
        let at = menus
            .iter()
            .position(|m| m.id == "help")
            .unwrap_or(menus.len());
        menus.insert(at, tabs);
    }

    /// The sidebar has no icon column beside it; the button of the settings sits in its corner.
    fn activity_bar(&self) -> bool {
        false
    }

    fn views(&self) -> &'static [View] {
        &[View {
            id: "places",
            icon: "activity.files",
        }]
    }

    fn view_ui(&mut self, view: &str, ui: &mut egui::Ui, cx: &mut Context<'_>) {
        if view != "places" {
            return;
        }
        // Below the places, which scroll; so it is taken first.
        egui::Panel::bottom("tablion_places_foot")
            .frame(egui::Frame::NONE)
            .show_separator_line(false)
            .show(ui, |ui| settings_button(ui, cx));
        let current = self.desk.as_ref().and_then(Desk::current_folder);
        let events = self.sidebar.show(ui, current);
        self.handle_side(events, cx);
    }

    fn icon_packs(&self) -> &'static [IconPack] {
        crate::places_icons::PACKS
    }

    fn icon_mapping(&self) -> Option<&'static str> {
        Some(crate::places_icons::MAPPING)
    }

    fn owns_center(&self) -> bool {
        true
    }

    /// The burger menu and the groups lie above the side bar, as in the old version.
    fn has_top_bar(&self) -> bool {
        true
    }

    fn top_ui(&mut self, ui: &mut egui::Ui, cx: &mut Context<'_>) {
        self.desk(&ui.ctx().clone())
            .show_bar(ui, &mut |ui| cx.burger_menu(ui));
    }

    fn center_ui(&mut self, ui: &mut egui::Ui, cx: &mut Context<'_>) {
        let paste = self.clipboard.as_ref().is_some_and(Clipboard::has_files);
        if let Some(desk) = self.desk.as_mut() {
            desk.set_paste_available(paste);
            desk.set_shortcuts(
                crate::pane::MENU_COMMANDS
                    .iter()
                    .filter_map(|c| Some((*c, cx.shortcut(c)?)))
                    .collect(),
            );
        }
        self.sidebar.keep_focus_if_drawn();
        let effects = self.desk(&ui.ctx().clone()).show(ui);
        self.handle(effects, cx);
    }

    fn key_context(&self) -> &'static [&'static str] {
        if self
            .desk
            .as_ref()
            .is_some_and(|d| d.files_focus() && !d.is_renaming())
        {
            &["filesFocus"]
        } else {
            &[]
        }
    }

    fn enabled(&self, command: &str) -> Option<bool> {
        if command == "job.panel" || command == "job.cancel" {
            return Some(self.jobs.as_ref().is_some_and(Jobs::has_active));
        }
        // F2 on the entry of the sidebar that was clicked last.
        if command == "file.rename" && self.sidebar.has_focus() {
            return Some(true);
        }
        let desk = self.desk.as_ref()?;
        if command == "file.paste" {
            let here = desk.pane_enabled(command).unwrap_or(true);
            return Some(here && self.clipboard.as_ref().is_some_and(Clipboard::has_files));
        }
        if tools::ARCHIVE.contains(&command) {
            let served = self
                .tools_available
                .as_ref()
                .is_none_or(|available| available.contains(command));
            return Some(served && desk.pane_enabled(command).unwrap_or(false));
        }
        if PANE_COMMANDS.contains(&command) {
            return Some(desk.pane_enabled(command).unwrap_or(true));
        }
        desk.enabled(command)
    }

    fn checked(&self, command: &str) -> Option<bool> {
        self.desk.as_ref()?.checked(command)
    }

    fn run(&mut self, command: &str, cx: &mut Context<'_>) -> bool {
        if command == "file.rename" && self.sidebar.rename_focused() {
            return true;
        }
        self.sidebar.blur();
        if command == "job.cancel" {
            if let Some(jobs) = self.jobs.as_mut() {
                jobs.cancel_all();
            }
            return true;
        }
        if command == "app.defaultManager" {
            self.make_default_manager();
            return true;
        }
        if tools::ARCHIVE.contains(&command) {
            self.run_tool(command);
            return true;
        }
        if command == "job.panel" {
            if let Some(jobs) = self.jobs.as_mut() {
                jobs.toggle_panel();
            }
            return true;
        }
        let Some(desk) = self.desk.as_mut() else {
            return false;
        };
        let mut effects = Vec::new();
        let done = desk.run(command, &mut effects);
        self.handle(effects, cx);
        done
    }

    fn status_items(&self, items: &mut StatusItems) {
        if let Some(text) = self.jobs.as_ref().and_then(Jobs::status) {
            items.set(
                StatusItem::new("jobs.running", StatusSide::Left)
                    .order(-60)
                    .text(text)
                    .tooltip(t("command.job.panel"))
                    .command("job.panel")
                    .important(true),
            );
        }
        let Some(s) = self.desk.as_ref().and_then(Desk::summary) else {
            return;
        };
        let count = s.entries.to_string();
        let text = if s.selected == 0 {
            let key = if s.entries == 1 {
                "status.files.one"
            } else {
                "status.files.other"
            };
            tf(key, &[("count", &count)])
        } else {
            let selected = s.selected.to_string();
            let mut text = tf(
                "status.files.selected",
                &[("selected", &selected), ("count", &count)],
            );
            if s.bytes > 0 {
                text = format!("{text} · {}", kit_fileview::size_text(s.bytes));
            }
            text
        };
        items.set(
            StatusItem::new("files.count", StatusSide::Left)
                .order(-50)
                .text(text),
        );
        let state = match s.state {
            Status::Loading => Some("status.files.loading"),
            Status::Incomplete => Some("status.files.incomplete"),
            Status::Failed => Some("status.files.failed"),
            Status::Ready => None,
        };
        if let Some(key) = state {
            items.set(
                StatusItem::new("files.state", StatusSide::Left)
                    .order(-40)
                    .text(t(key))
                    .important(true),
            );
        }
        if s.temporary {
            items.set(
                StatusItem::new("files.temporary", StatusSide::Left)
                    .order(-45)
                    .text(t("status.files.temporary"))
                    .tooltip(t("status.files.temporary.tip")),
            );
        }
        let percent = format!("{} %", (s.zoom * 100.0).round() as i32);
        for (id, order, text, tip, command) in [
            (
                "files.zoomOut",
                -3,
                "−".to_owned(),
                "command.view.zoomOut",
                "view.zoomOut",
            ),
            (
                "files.zoom",
                -2,
                percent,
                "command.view.zoomReset",
                "view.zoomReset",
            ),
            (
                "files.zoomIn",
                -1,
                "+".to_owned(),
                "command.view.zoomIn",
                "view.zoomIn",
            ),
        ] {
            items.set(
                StatusItem::new(id, StatusSide::Right)
                    .order(order)
                    .text(text)
                    .tooltip(t(tip))
                    .command(command),
            );
        }
    }

    fn start(&mut self, cc: &eframe::CreationContext<'_>) {
        // Zoom is the table's own (Ctrl+wheel and the commands), not the one of the whole window.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let _ = self.window.set(cc.egui_ctx.clone());
        self.watch_volumes = true;
        if let Some(page) = &mut self.icon_packs {
            page.load(&cc.egui_ctx);
        }
        self.look_for_tools();
        self.look_up_dialog_icon();
        if self.clipboard.is_none() {
            self.connect_clipboard(cc);
        }
    }

    fn tick(&mut self, ctx: &egui::Context, cx: &mut Context<'_>) {
        let options = crate::settings::Options::read(|key| cx.setting(key));
        if options != self.options {
            self.open_with.set_with_hidden(options.open_with_all);
            if let Some(desk) = self.desk.as_mut() {
                desk.set_options(&options);
            }
            self.options = options;
        }
        if let Some(page) = &mut self.icon_packs {
            page.poll();
        }
        let now = Instant::now();
        if let Some(event) = self.sidebar.tick(ctx) {
            self.handle_side(vec![event], cx);
        }
        self.take_requests(ctx);
        if self.watch_volumes {
            if !self.scanning && self.last_scan.is_none_or(|t| t.elapsed() >= SCAN_EVERY) {
                self.scan_volumes();
            }
            ctx.request_repaint_after(SCAN_EVERY);
        }
        let desk = self.desk(ctx);
        let notice = desk.take_notice();
        let effects = desk.tick(ctx, now);
        if let Some(text) = notice {
            cx.message(text);
        }
        self.handle(effects, cx);
        if let Some(text) = self.clip_problem.take() {
            cx.message(text);
        }
        for event in self
            .clipboard
            .as_ref()
            .map(Clipboard::poll)
            .unwrap_or_default()
        {
            match event {
                kit_clipboard::Event::PasteKey => {
                    let ready = self
                        .desk
                        .as_ref()
                        .is_some_and(|d| d.files_focus() && !d.is_renaming());
                    if ready {
                        cx.command("file.paste".to_owned());
                    }
                }
                kit_clipboard::Event::Lost => {
                    if let Some(desk) = self.desk.as_mut() {
                        desk.set_dimmed(std::collections::HashSet::new());
                    }
                }
                kit_clipboard::Event::DragOver { x, y, action } => {
                    let action = match action {
                        kit_clipboard::DragAction::Copy => DndAction::Copy,
                        kit_clipboard::DragAction::Move => DndAction::Move,
                    };
                    kit_dnd::set_external(ctx, egui::pos2(x, y), action);
                }
                kit_clipboard::Event::DragLeave => {
                    kit_dnd::end_external(ctx);
                    self.drop_accepted = None;
                }
                kit_clipboard::Event::Dropped { content, action } => {
                    self.drop_accepted = None;
                    let target = kit_dnd::end_external(ctx);
                    if let Some(text) = self.dropped_from_outside(content, action, target) {
                        cx.message(text);
                    }
                }
                kit_clipboard::Event::DragEnded => {}
            }
        }
        // The other program shows whether a drop here would be taken.
        let accepted = kit_dnd::external_accepted(ctx);
        if let (Some(now), Some(clipboard)) = (accepted, &self.clipboard)
            && self.drop_accepted != Some(now)
        {
            self.drop_accepted = Some(now);
            clipboard.accept_drop(now);
        }
        let notices = self.jobs(ctx).poll();
        for notice in notices {
            match notice {
                Notice::Message(text) => cx.message(text),
                Notice::CutPasted => {
                    if let Some(clipboard) = &self.clipboard {
                        clipboard.clear();
                    }
                    if let Some(desk) = self.desk.as_mut() {
                        desk.set_dimmed(std::collections::HashSet::new());
                    }
                }
                Notice::Created(path) => {
                    if let Some(desk) = self.desk.as_mut() {
                        desk.begin_rename_in(&path);
                    }
                }
            }
        }
        for event in self.tasks.poll(EVENTS_PER_FRAME) {
            match event {
                Event::Finished { outcome, .. } => Self::report_outcome(&outcome, cx),
                Event::Message {
                    message: Report::Legacy { path, result },
                    ..
                } => {
                    if let Some(desk) = self.desk.as_mut() {
                        desk.legacy_loaded(&path, result);
                    }
                }
                Event::Message {
                    message: Report::Recovered(recovered),
                    ..
                } => {
                    if let Some(jobs) = self.jobs.as_mut() {
                        jobs.recovered(recovered);
                    }
                }
                Event::Message {
                    message: Report::Pasted { folder, result },
                    ..
                } => match result {
                    Ok(Some(list)) => {
                        if let Some(ctx) = self.window.get().cloned() {
                            self.jobs(&ctx).request(FileAction::Paste { folder, list });
                        }
                    }
                    Ok(None) => cx.message(t("clip.nothing").to_owned()),
                    Err(e) => cx.message(tf("clip.error", &[("reason", &clip_error_text(&e))])),
                },
                Event::Message {
                    message:
                        Report::DropSettled {
                            folder,
                            targets,
                            copy,
                        },
                    ..
                } => self.request(FileAction::Transfer {
                    folder,
                    targets,
                    copy,
                }),
                Event::Message {
                    message: Report::Properties { path, result },
                    ..
                } => {
                    if let Some(desk) = self.desk.as_mut() {
                        desk.properties_loaded(&path, result);
                    }
                }
                Event::Message {
                    message: Report::FileChosen { purpose, result },
                    ..
                } => match (purpose, result) {
                    (_, Err(reason)) => {
                        cx.message(tf("session.dialog_failed", &[("reason", &reason)]))
                    }
                    (_, Ok(None)) => {}
                    (FilePurpose::ImportSession, Ok(Some(path))) => {
                        if let Some(desk) = self.desk.as_mut() {
                            let mut effects = Vec::new();
                            desk.import_from(path, &mut effects);
                            self.handle(effects, cx);
                        }
                    }
                    (FilePurpose::ExportSession, Ok(Some(path))) => {
                        if let Some(desk) = self.desk.as_mut() {
                            let text = desk.export_text();
                            self.write_export(path, text);
                        }
                    }
                },
                Event::Message {
                    message: Report::LegacySetup(result),
                    ..
                } => match result {
                    Ok(setup) => self.take_legacy(setup, cx),
                    Err(reason) => cx.message(tf("data.legacy.failed", &[("reason", &reason)])),
                },
                Event::Message {
                    message: Report::Exported(result),
                    ..
                } => match result {
                    Ok(path) => cx.message(tf(
                        "session.exported",
                        &[("file", &path.display().to_string())],
                    )),
                    Err(reason) => cx.message(tf("session.export_failed", &[("reason", &reason)])),
                },
                Event::Message {
                    message: Report::ResetDone(result),
                    ..
                } => match result {
                    Ok(_) => cx.command("app.quit".to_owned()),
                    Err(reason) => {
                        // Saving has to work again: the window stays.
                        self.reset_started = false;
                        cx.message(tf("reset.failed", &[("reason", &reason)]));
                    }
                },
                Event::Message {
                    message: Report::DefaultApp(result),
                    ..
                } => match result {
                    Ok(()) => cx.message(t("props.default_set").to_owned()),
                    Err(reason) => cx.message(tf("props.default_failed", &[("reason", &reason)])),
                },
                Event::Message {
                    message: Report::ToolsAvailable(available),
                    ..
                } => self.tools_available = Some(available),
                Event::Message {
                    message: Report::ProgramsLooked(installed),
                    ..
                } => self.programs.set_installed(installed),
                Event::Message {
                    message: Report::ToolRan { capability, result },
                    ..
                } => cx.message(Self::tool_message(&capability, result)),
                Event::Message {
                    message: Report::Volumes(volumes),
                    ..
                } => self.sidebar.set_volumes(volumes),
                Event::Message {
                    message: Report::About(facts),
                    ..
                } => self.about.set_facts(*facts),
                Event::Message {
                    message: Report::DialogIcon(image),
                    ..
                } => {
                    if let Some(image) = image {
                        let options = egui::TextureOptions::LINEAR;
                        let icon = ctx.load_texture("dialog.icon", image, options);
                        kit_app::set_dialog_icon(ctx, icon);
                    }
                }
                Event::Message {
                    message: Report::DefaultManager(result),
                    ..
                } => match result {
                    Ok(()) => {
                        // An open dialog shows the new program.
                        self.look_up_about();
                        cx.message(t("default.done").to_owned());
                    }
                    Err(reason) => cx.message(tf("default.failed", &[("reason", &reason)])),
                },
                Event::Message {
                    message: Report::ScanDone,
                    ..
                } => self.scanning = false,
                Event::Message {
                    message: Report::Mounted(result),
                    ..
                } => match result {
                    Ok(path) => {
                        if let Some(desk) = self.desk.as_mut() {
                            desk.go_focused(path);
                        }
                    }
                    Err(reason) => cx.message(tf("places.mount_failed", &[("reason", &reason)])),
                },
                Event::Message {
                    message:
                        Report::Unmounted {
                            name,
                            eject,
                            result,
                        },
                    ..
                } => match result {
                    Ok(()) => {
                        let key = if eject {
                            "places.ejected"
                        } else {
                            "places.unmounted"
                        };
                        cx.message(tf(key, &[("name", &name)]));
                    }
                    Err(reason) => cx.message(tf(
                        "places.unmount_failed",
                        &[("name", &name), ("reason", &reason)],
                    )),
                },
                Event::Message {
                    message: Report::Extracted,
                    ..
                } => cx.message(t("dnd.ark.done").to_owned()),
                Event::Message {
                    message: Report::OpenWith { paths, apps },
                    ..
                } => {
                    if let Some(desk) = self.desk.as_mut() {
                        desk.set_open_with(&paths, &apps);
                    }
                }
                Event::Progress { .. } => {}
            }
        }
    }

    fn overlay(&mut self, ctx: &egui::Context, cx: &mut Context<'_>) {
        let effects = self
            .desk
            .as_mut()
            .map(|d| d.overlay(ctx))
            .unwrap_or_default();
        self.handle(effects, cx);
        self.sidebar.overlay(ctx);
        if let Some(jobs) = self.jobs.as_mut() {
            jobs.overlay(ctx);
        }
    }

    fn exit(&mut self) {
        if let Some(clipboard) = &self.clipboard {
            clipboard.shutdown();
        }
        let alive = self.tasks.shutdown(SHUTDOWN_WAIT);
        if alive > 0 {
            tracing::warn!("{alive} background threads did not stop and are left behind");
        }
        // The window is closed and no frame waits for this: the last state is written here, so
        // that it is complete.
        if !self.reset_started
            && let Some(SideEvent::Write { store, json }) = self.sidebar.final_write()
            && let Err(e) = store.write(&json)
        {
            tracing::error!("the sidebar could not be saved: {e}");
        }
        if !self.reset_started
            && let Some(Effect::Write { store, json }) =
                self.desk.as_mut().and_then(Desk::final_write)
            && let Err(e) = store.write(&json)
        {
            tracing::error!("the groups could not be saved: {e}");
        }
    }
}

/// The text for a clipboard error.
fn clip_error_text(error: &kit_clipboard::Error) -> String {
    use kit_clipboard::Error;
    match error {
        Error::NotWayland => t("clip.error.not_wayland").to_owned(),
        Error::Connect(detail) => tf("clip.error.connect", &[("detail", detail)]),
        Error::NoInput => t("clip.error.no_input").to_owned(),
        Error::Timeout => t("clip.error.timeout").to_owned(),
        Error::TooLarge | Error::TooMany => t("clip.error.too_large").to_owned(),
        Error::Io(detail) => tf("clip.error.io", &[("detail", detail)]),
        Error::Gone => t("clip.error.gone").to_owned(),
    }
}

/// The first line of what a program said, for a message in the status bar.
fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default().trim()
}
