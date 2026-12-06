//! Tablion: the application on top of the kit.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use kit_app::menu::{Menu, MenuItem};
use kit_app::{
    Application, Catalogs, CommandDef, Container, Context, PanelId, PanelKind, PanelSpec,
    StatusItem, StatusItems, StatusSide, eframe, egui, t, tf,
};
use kit_fileops::FsError;
use kit_fs::{Sort, SortKey, Status};
use kit_tasks::{Event, Outcome, Spec, Stop, Tasks};
use serde_json::{Value, json};

use crate::pane::{Pane, PaneEvent, ViewMode};

/// The one tab with files until groups and tabs exist (phase 3).
const FILES: &str = "files";

const COMMANDS: &[CommandDef] = &[
    CommandDef::new("nav.back", "view"),
    CommandDef::new("nav.forward", "view"),
    CommandDef::new("nav.up", "view"),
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
    CommandDef::new("view.sortDescending", "view").toggle(),
    CommandDef::new("view.columnSize", "view").toggle(),
    CommandDef::new("view.columnKind", "view").toggle(),
    CommandDef::new("view.columnModified", "view").toggle(),
    CommandDef::new("view.reset", "view"),
];

const KEYS: &str = r#"[
  { "key": "alt+left",  "command": "nav.back" },
  { "key": "alt+right", "command": "nav.forward" },
  { "key": "alt+up",    "command": "nav.up" },
  { "key": "backspace", "command": "nav.back", "when": "filesFocus" },
  { "key": "f5",        "command": "view.refresh" },
  { "key": "ctrl+h",    "command": "view.hidden" },
  { "key": "ctrl+1",    "command": "view.details" },
  { "key": "ctrl+2",    "command": "view.icons" },
  { "key": "ctrl+3",    "command": "view.compact" },
  { "key": "ctrl+l",    "command": "nav.location" },
  { "key": "ctrl+plus", "command": "view.zoomIn" },
  { "key": "ctrl+=",    "command": "view.zoomIn" },
  { "key": "ctrl+minus","command": "view.zoomOut" },
  { "key": "ctrl+0",    "command": "view.zoomReset" }
]"#;

/// Events handled per frame at most, so that a flood of reports cannot stall the window.
const EVENTS_PER_FRAME: usize = 200;

/// How long closing the window waits for background work before it gives up on it.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(500);

/// What background tasks of Tablion report.
#[derive(Debug)]
pub enum Report {}

pub struct Tablion {
    pub tasks: Tasks<Report>,
    /// The egui context, known once the window exists; background threads wake the window by it.
    window: Arc<OnceLock<egui::Context>>,
    /// The file pane, made with the first frame.
    pane: Option<Pane>,
    /// The folder the command line names.
    argument: Option<PathBuf>,
    /// A folder from the last session, used when the command line names none.
    restored: Option<PathBuf>,
    restored_hidden: bool,
    restored_zoom: Option<f32>,
    restored_view: Option<ViewMode>,
    restored_sort: Option<Sort>,
    restored_columns: Vec<String>,
}

impl Default for Tablion {
    fn default() -> Self {
        // The texts of the file table; the application brings no module that would.
        kit_fileview::register_catalogs();
        kit_pathbar::register_catalogs();
        let window: Arc<OnceLock<egui::Context>> = Arc::default();
        let wake = window.clone();
        Self {
            tasks: Tasks::new(Arc::new(move || {
                if let Some(ctx) = wake.get() {
                    ctx.request_repaint();
                }
            })),
            window,
            pane: None,
            argument: None,
            restored: None,
            restored_hidden: false,
            restored_zoom: None,
            restored_view: None,
            restored_sort: None,
            restored_columns: Vec::new(),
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

/// The folder to begin with: the one the command line names, the one of the last session, the
/// home folder.
fn start_folder(argument: Option<&PathBuf>, restored: Option<&PathBuf>) -> PathBuf {
    argument
        .cloned()
        .or_else(|| restored.cloned())
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/"))
}

impl Tablion {
    /// The application with the folder the command line names, if it names one.
    pub fn new(argument: Option<PathBuf>) -> Self {
        Self {
            argument,
            ..Self::default()
        }
    }

    /// The pane, made when the window is known.
    fn pane(&mut self, ctx: &egui::Context) -> &mut Pane {
        self.pane.get_or_insert_with(|| {
            let ctx = ctx.clone();
            let mut pane = Pane::new(
                start_folder(self.argument.as_ref(), self.restored.as_ref()),
                Arc::new(move || ctx.request_repaint()),
            );
            if self.restored_hidden {
                pane.toggle_hidden();
            }
            if let Some(view) = self.restored_view {
                pane.set_view(view);
            }
            if let Some(sort) = self.restored_sort {
                pane.set_sort(sort);
            }
            pane.hide_columns(
                &self
                    .restored_columns
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            );
            if let Some(zoom) = self.restored_zoom {
                pane.set_zoom(zoom);
            }
            pane
        })
    }

    #[cfg(test)]
    pub fn pane_rows(&self) -> &[kit_fs::Row] {
        self.pane.as_ref().map_or(&[], Pane::rows)
    }

    #[cfg(test)]
    pub fn pane_folder(&self) -> Option<&std::path::Path> {
        self.pane.as_ref().map(Pane::folder)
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
                MenuItem::Command("view.sortDescending"),
                MenuItem::Separator,
                MenuItem::Command("view.columnSize"),
                MenuItem::Command("view.columnKind"),
                MenuItem::Command("view.columnModified"),
                MenuItem::Separator,
                MenuItem::Command("view.reset"),
            ]);
        }
    }

    fn panels(&self) -> &'static [PanelSpec] {
        &[PanelSpec {
            id: FILES,
            kind: PanelKind::Document,
            container: Container::Center,
        }]
    }

    fn panel_ui(&mut self, panel: &PanelId, ui: &mut egui::Ui, cx: &mut Context<'_>) {
        if panel.0 != FILES {
            return;
        }
        let events = self.pane(&ui.ctx().clone()).show(ui);
        for event in events {
            match event {
                PaneEvent::Open(path) => self.open(path),
                PaneEvent::Command(command) => cx.command(command),
            }
        }
    }

    fn panel_title(&self, panel: &PanelId) -> Option<String> {
        if panel.0 != FILES {
            return None;
        }
        let folder = self.pane.as_ref()?.folder();
        let name = folder.file_name().unwrap_or(folder.as_os_str());
        Some(name.to_string_lossy().into_owned())
    }

    fn key_context(&self) -> &'static [&'static str] {
        if self.pane.as_ref().is_some_and(|p| p.focused()) {
            &["filesFocus"]
        } else {
            &[]
        }
    }

    fn enabled(&self, command: &str) -> Option<bool> {
        if !COMMANDS.iter().any(|c| c.id == command) {
            return None;
        }
        let pane = self.pane.as_ref();
        Some(pane.is_some_and(|p| p.enabled(command).unwrap_or(true)))
    }

    fn checked(&self, command: &str) -> Option<bool> {
        self.pane.as_ref()?.checked(command)
    }

    fn run(&mut self, command: &str, cx: &mut Context<'_>) -> bool {
        let Some(pane) = self.pane.as_mut() else {
            return false;
        };
        if !pane.run(command) {
            return false;
        }
        cx.show_panel(FILES);
        true
    }

    fn status_items(&self, items: &mut StatusItems) {
        let Some(pane) = self.pane.as_ref() else {
            return;
        };
        let s = pane.summary();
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
    }

    fn tick(&mut self, ctx: &egui::Context, cx: &mut Context<'_>) {
        self.pane(ctx).tick();
        for event in self.tasks.poll(EVENTS_PER_FRAME) {
            if let Event::Finished { outcome, .. } = &event {
                Self::report_outcome(outcome, cx);
            }
        }
    }

    fn save_state(&self) -> Option<Value> {
        let pane = self.pane.as_ref()?;
        Some(
            json!({ "folder": pane.folder(), "hidden": pane.show_hidden(), "zoom": pane.zoom(), "view": pane.view().name(), "columns": pane.hidden_columns(), "sort": sort_state(pane.sort()) }),
        )
    }

    fn restore_state(&mut self, state: &Value) {
        self.restored = state
            .get("folder")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        self.restored_zoom = state.get("zoom").and_then(Value::as_f64).map(|z| z as f32);
        self.restored_sort = state.get("sort").and_then(read_sort);
        self.restored_columns = state
            .get("columns")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        self.restored_view = state
            .get("view")
            .and_then(Value::as_str)
            .and_then(ViewMode::from_name);
        self.restored_hidden = state
            .get("hidden")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    }

    fn exit(&mut self) {
        let alive = self.tasks.shutdown(SHUTDOWN_WAIT);
        if alive > 0 {
            tracing::warn!("{alive} background threads did not stop and are left behind");
        }
    }
}

/// A sort order as kept in the session.
fn sort_state(sort: Sort) -> Value {
    let key = match sort.key {
        SortKey::Name => "name",
        SortKey::Size => "size",
        SortKey::Kind => "kind",
        SortKey::Modified => "modified",
    };
    json!({ "key": key, "descending": sort.descending })
}

fn read_sort(value: &Value) -> Option<Sort> {
    let key = match value.get("key")?.as_str()? {
        "name" => SortKey::Name,
        "size" => SortKey::Size,
        "kind" => SortKey::Kind,
        "modified" => SortKey::Modified,
        _ => return None,
    };
    let descending = value.get("descending")?.as_bool()?;
    Some(Sort { key, descending })
}
