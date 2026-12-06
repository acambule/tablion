//! Tablion: the application on top of the kit.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use kit_app::menu::{Menu, MenuItem};
use kit_app::{
    Application, Catalogs, CommandDef, Context, StatusItem, StatusItems, StatusSide, eframe, egui,
    t, tf,
};
use kit_clipboard::{Clipboard, FileList, Mode};
use kit_fileops::FsError;
use kit_fs::Status;
use kit_tasks::{Event, Outcome, Spec, Stop, Tasks};
use tablion_core::{Loaded, Store};

use crate::desk::{Desk, Effect};
use crate::fileops::{ClipAction, FileAction};
use crate::jobs::{Jobs, Notice};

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
    CommandDef::new("file.rename", "files"),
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
];

/// The commands that the file list of the focused pane carries out.
const PANE_COMMANDS: &[&str] = &[
    "nav.back",
    "nav.forward",
    "nav.up",
    "nav.trash",
    "nav.location",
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
    "file.rename",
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
  { "key": "delete",    "command": "file.trash",     "when": "filesFocus" },
  { "key": "shift+delete", "command": "file.delete", "when": "filesFocus" },
  { "key": "ctrl+c",    "command": "file.copy",      "when": "filesFocus" },
  { "key": "ctrl+x",    "command": "file.cut",       "when": "filesFocus" },
  { "key": "ctrl+v",    "command": "file.paste",     "when": "filesFocus" },
  { "key": "ctrl+d",    "command": "file.duplicate", "when": "filesFocus" },
  { "key": "ctrl+shift+n", "command": "file.newFolder" },
  { "key": "ctrl+n",    "command": "file.newFile",   "when": "filesFocus" },
  { "key": "f5",        "command": "view.refresh" },
  { "key": "ctrl+h",    "command": "view.hidden" },
  { "key": "ctrl+1",    "command": "view.details" },
  { "key": "ctrl+2",    "command": "view.icons" },
  { "key": "ctrl+3",    "command": "view.compact" },
  { "key": "ctrl+l",    "command": "nav.location" },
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
}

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
    argument: Option<PathBuf>,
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
    /// The trash folders to list instead of searching the system.
    #[cfg(test)]
    trashes_for_test: Option<Vec<PathBuf>>,
}

impl Default for Tablion {
    fn default() -> Self {
        // The texts of the file table; the application brings no module that would.
        kit_fileview::register_catalogs();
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
        Self {
            tasks,
            window,
            desk: None,
            argument: None,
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
            #[cfg(test)]
            trashes_for_test: None,
        }
    }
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
            argument,
            loaded,
            store,
            ..Self::default()
        }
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
        use raw_window_handle::HasDisplayHandle;
        let ctx = cc.egui_ctx.clone();
        let wake: kit_clipboard::Wake = Arc::new(move || ctx.request_repaint());
        let connected = match cc.display_handle() {
            // SAFETY: the display belongs to the window, which lives until the program ends;
            // `exit` shuts the clipboard down before that.
            Ok(handle) => unsafe { Clipboard::connect(handle.as_raw(), wake) },
            Err(e) => Err(kit_clipboard::Error::Connect(e.to_string())),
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
            if let Some(folder) = self.argument.take() {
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
        self.tasks.spawn(Spec::lane("open"), move |_| {
            kit_fileops::open(&path).map_err(|e| match e {
                FsError::System(path, text) => Stop::failed(format!("{}: {text}", path.display())),
                other => Stop::failed(format!("{other:?}")),
            })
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
                Effect::Command(command) => cx.command(command),
                Effect::Write { store, json } => self.write(store, json),
                Effect::Message(text) => cx.message(text),
                Effect::ReadLegacy(path) => self.read_legacy(path),
                Effect::File(action) => {
                    if let Some(ctx) = self.window.get().cloned() {
                        self.jobs(&ctx).request(action);
                    }
                }
                Effect::Clip(ClipAction::Copy(paths)) => self.clip_put(Mode::Copy, paths, cx),
                Effect::Clip(ClipAction::Cut(paths)) => self.clip_put(Mode::Cut, paths, cx),
                Effect::Clip(ClipAction::Paste(folder)) => self.clip_paste(folder),
            }
        }
    }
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

    fn menus(&self, menus: &mut Vec<Menu>) {
        if let Some(view) = menus.iter_mut().find(|m| m.id == "view") {
            view.items.extend([
                MenuItem::Separator,
                MenuItem::Command("nav.back"),
                MenuItem::Command("nav.forward"),
                MenuItem::Command("nav.up"),
                MenuItem::Command("nav.trash"),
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
                    MenuItem::Command("file.rename"),
                    MenuItem::Command("file.duplicate"),
                    MenuItem::Command("file.link"),
                    MenuItem::Command("file.trash"),
                    MenuItem::Command("file.delete"),
                    MenuItem::Separator,
                    MenuItem::Command("file.restore"),
                    MenuItem::Command("file.emptyTrash"),
                    MenuItem::Separator,
                    MenuItem::Command("job.panel"),
                    MenuItem::Command("job.cancel"),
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
            ],
        };
        let at = menus
            .iter()
            .position(|m| m.id == "help")
            .unwrap_or(menus.len());
        menus.insert(at, tabs);
    }

    fn owns_center(&self) -> bool {
        true
    }

    fn center_ui(&mut self, ui: &mut egui::Ui, cx: &mut Context<'_>) {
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
        let desk = self.desk.as_ref()?;
        if command == "file.paste" {
            let here = desk.pane_enabled(command).unwrap_or(true);
            return Some(here && self.clipboard.as_ref().is_some_and(Clipboard::has_files));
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
        if command == "job.cancel" {
            if let Some(jobs) = self.jobs.as_mut() {
                jobs.cancel_all();
            }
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
        if self.clipboard.is_none() {
            self.connect_clipboard(cc);
        }
    }

    fn tick(&mut self, ctx: &egui::Context, cx: &mut Context<'_>) {
        let now = Instant::now();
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
            }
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
        if let Some(Effect::Write { store, json }) = self.desk.as_mut().and_then(Desk::final_write)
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
