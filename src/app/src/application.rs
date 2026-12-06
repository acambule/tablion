//! Tablion: the application on top of the kit.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use kit_app::menu::{Menu, MenuItem};
use kit_app::{
    Application, Catalogs, CommandDef, Container, Context, PanelId, PanelKind, PanelSpec, eframe,
    egui, tf,
};
use kit_fileops::FsError;
use kit_tasks::{Event, Outcome, Spec, Stop, Tasks};
use serde_json::{Value, json};

use crate::pane::{Pane, PaneEvent};

/// The one tab with files until groups and tabs exist (phase 3).
const FILES: &str = "files";

const COMMANDS: &[CommandDef] = &[
    CommandDef::new("nav.back", "view"),
    CommandDef::new("nav.forward", "view"),
    CommandDef::new("nav.up", "view"),
    CommandDef::new("view.refresh", "view"),
    CommandDef::new("view.hidden", "view").toggle(),
    CommandDef::new("nav.location", "view"),
    CommandDef::new("view.zoomIn", "view"),
    CommandDef::new("view.zoomOut", "view"),
    CommandDef::new("view.zoomReset", "view"),
];

const KEYS: &str = r#"[
  { "key": "alt+left",  "command": "nav.back" },
  { "key": "alt+right", "command": "nav.forward" },
  { "key": "alt+up",    "command": "nav.up" },
  { "key": "backspace", "command": "nav.back", "when": "filesFocus" },
  { "key": "f5",        "command": "view.refresh" },
  { "key": "ctrl+h",    "command": "view.hidden" },
  { "key": "ctrl+l",    "command": "nav.location" },
  { "key": "ctrl+plus", "command": "view.zoomIn" },
  { "key": "ctrl+=",    "command": "view.zoomIn" },
  { "key": "ctrl+minus","command": "view.zoomOut" },
  { "key": "ctrl+0",    "command": "view.zoomReset" }
]"#;

/// What one step of the zoom commands changes.
const ZOOM_STEP: f32 = 1.1;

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
                MenuItem::Command("view.zoomIn"),
                MenuItem::Command("view.zoomOut"),
                MenuItem::Command("view.zoomReset"),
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

    fn panel_ui(&mut self, panel: &PanelId, ui: &mut egui::Ui, _cx: &mut Context<'_>) {
        if panel.0 != FILES {
            return;
        }
        let events = self.pane(&ui.ctx().clone()).show(ui);
        for event in events {
            match event {
                PaneEvent::Open(path) => self.open(path),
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
        if self.pane.as_ref().is_some_and(|p| p.table.focused) {
            &["filesFocus"]
        } else {
            &[]
        }
    }

    fn enabled(&self, command: &str) -> Option<bool> {
        let pane = self.pane.as_ref();
        match command {
            "nav.back" => Some(pane.is_some_and(Pane::can_back)),
            "nav.forward" => Some(pane.is_some_and(Pane::can_forward)),
            "nav.up" => Some(pane.is_some_and(Pane::can_up)),
            "nav.location" | "view.refresh" | "view.hidden" | "view.zoomIn" | "view.zoomOut"
            | "view.zoomReset" => Some(pane.is_some()),
            _ => None,
        }
    }

    fn checked(&self, command: &str) -> Option<bool> {
        (command == "view.hidden").then(|| self.pane.as_ref().is_some_and(Pane::show_hidden))
    }

    fn run(&mut self, command: &str, cx: &mut Context<'_>) -> bool {
        let Some(pane) = self.pane.as_mut() else {
            return false;
        };
        match command {
            "nav.back" => pane.back(),
            "nav.forward" => pane.forward(),
            "nav.up" => pane.up(),
            "view.refresh" => pane.refresh(),
            "view.hidden" => pane.toggle_hidden(),
            "nav.location" => pane.edit_location(),
            "view.zoomIn" => pane.set_zoom(pane.zoom() * ZOOM_STEP),
            "view.zoomOut" => pane.set_zoom(pane.zoom() / ZOOM_STEP),
            "view.zoomReset" => pane.set_zoom(1.0),
            _ => return false,
        }
        cx.show_panel(FILES);
        true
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
        Some(json!({ "folder": pane.folder(), "hidden": pane.show_hidden(), "zoom": pane.zoom() }))
    }

    fn restore_state(&mut self, state: &Value) {
        self.restored = state
            .get("folder")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        self.restored_zoom = state.get("zoom").and_then(Value::as_f64).map(|z| z as f32);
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
