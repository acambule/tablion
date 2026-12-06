//! The module: which terminals exist, starting their shells, fetching their output, commands.

use std::collections::BTreeMap;
use std::path::PathBuf;

use kit_app::egui;
use kit_app::menu::{Menu, MenuItem};
use kit_app::{
    Catalogs, CommandDef, Container, Context, Kind, Module, PanelId, PanelKind, SettingDef, app_id,
    t, tf,
};
use kit_terminal::{Options, Terminal, default_shell};

use crate::view::{Actions, Style, Tab, show};

/// Start of the ids of the terminal tabs (`terminal:1`).
const PREFIX: &str = "terminal:";

const COMMANDS: &[CommandDef] = &[
    CommandDef::new("terminal.new", "view"),
    CommandDef::new("terminal.focus", "view"),
];

/// The shortcuts that still work while a terminal has the keyboard. Everything else (Ctrl+S,
/// Ctrl+W, …) belongs to the shell and the programs in it.
const PASSTHROUGH: &[&str] = &["app.toggleBottomPanel", "terminal.new", "terminal.focus"];

const KEYS: &str = r#"[
  { "key": "ctrl+backtick",       "command": "terminal.focus" },
  { "key": "ctrl+shift+backtick", "command": "terminal.new" }
]"#;

/// The settings as read at the last frame.
#[derive(Clone, Debug)]
struct Config {
    shell: String,
    font_size: f32,
    scrollback: usize,
    copy_on_select: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            shell: "auto".to_owned(),
            font_size: 13.0,
            scrollback: 5000,
            copy_on_select: false,
        }
    }
}

impl Config {
    fn read(cx: &Context<'_>) -> Self {
        let default = Self::default();
        Self {
            shell: cx
                .setting("terminal.shell")
                .as_str()
                .map_or(default.shell, str::to_owned),
            font_size: cx
                .setting("terminal.fontSize")
                .as_f64()
                .map_or(default.font_size, |n| n as f32),
            scrollback: cx
                .setting("terminal.scrollback")
                .as_u64()
                .map_or(default.scrollback, |n| n as usize),
            copy_on_select: cx
                .setting("terminal.copyOnSelect")
                .as_bool()
                .unwrap_or(default.copy_on_select),
        }
    }
}

#[derive(Default)]
pub struct TerminalModule {
    pub(crate) tabs: BTreeMap<PanelId, Tab>,
    /// The terminal that was used last (target of "focus terminal").
    last: Option<PanelId>,
    config: Config,
    /// The folder new shells start in; `None` takes the one of the application.
    folder: Option<PathBuf>,
    /// The folder the user works in, as seen at the last frame.
    workspace: Option<PathBuf>,
}

fn number_of(panel: &PanelId) -> Option<u32> {
    panel.0.strip_prefix(PREFIX)?.parse().ok()
}

impl TerminalModule {
    pub fn new() -> Self {
        Self::default()
    }

    /// New shells start in this folder.
    pub fn in_folder(mut self, folder: impl Into<PathBuf>) -> Self {
        self.folder = Some(folder.into());
        self
    }

    fn read_context(&mut self, cx: &Context<'_>) {
        self.config = Config::read(cx);
        self.workspace = cx.folder().map(PathBuf::from);
    }

    fn options(&self) -> Options {
        let shell = match self.config.shell.trim() {
            "" | "auto" => default_shell(),
            other => other.to_owned(),
        };
        Options {
            shell,
            cwd: self
                .folder
                .clone()
                .or_else(|| self.workspace.clone())
                .filter(|d| d.is_dir()),
            env: vec![("TERM_PROGRAM".to_owned(), app_id().to_owned())],
            scrollback: self.config.scrollback,
            ..Options::default()
        }
    }

    /// The entry of a tab; it is created for a tab that came back with the session.
    fn tab(&mut self, panel: &PanelId) -> &mut Tab {
        self.tabs
            .entry(panel.clone())
            .or_insert_with(|| Tab::new(number_of(panel).unwrap_or(0)))
    }

    fn open_new(&mut self, cx: &mut Context<'_>) {
        let highest = self.tabs.keys().filter_map(number_of).max().unwrap_or(0);
        let panel = PanelId::new(format!("{PREFIX}{}", highest + 1));
        self.tab(&panel).focus_request = true;
        cx.open_panel(panel.0.clone(), PanelKind::Tool, Container::Bottom);
        self.last = Some(panel);
    }

    fn focus(&mut self, cx: &mut Context<'_>) {
        let target = self
            .last
            .clone()
            .filter(|p| self.tabs.contains_key(p))
            .or_else(|| self.tabs.keys().next().cloned());
        match target {
            Some(panel) => {
                self.tab(&panel).focus_request = true;
                cx.show_panel(panel.0);
            }
            None => self.open_new(cx),
        }
    }

    fn start(&self, tab: &mut Tab, ctx: &egui::Context) {
        let repaint = ctx.clone();
        match Terminal::spawn(&self.options(), move || repaint.request_repaint()) {
            Ok(term) => {
                tab.term = Some(term);
                tab.error = None;
            }
            Err(e) => {
                tab.term = None;
                tab.error = Some(tf("terminal.start_failed", &[("error", &e)]));
            }
        }
    }

    fn style(&self, visuals: &egui::Visuals) -> Style {
        let fg = visuals.text_color();
        Style {
            bg: visuals.panel_fill,
            fg,
            selection: visuals.selection.bg_fill,
            cursor: fg,
            light: !visuals.dark_mode,
            font_size: self.config.font_size,
            copy_on_select: self.config.copy_on_select,
        }
    }

    fn apply(
        &mut self,
        panel: &PanelId,
        actions: Actions,
        ctx: &egui::Context,
        cx: &mut Context<'_>,
    ) {
        if actions.restart
            && let Some(mut tab) = self.tabs.remove(panel)
        {
            self.start(&mut tab, ctx);
            tab.selection = None;
            tab.focus_request = true;
            self.tabs.insert(panel.clone(), tab);
        }
        if actions.new_terminal {
            self.open_new(cx);
        }
        if actions.close {
            self.tabs.remove(panel);
            cx.close(panel.0.clone());
        }
    }
}

impl Module for TerminalModule {
    fn id(&self) -> &'static str {
        "terminal"
    }

    fn catalogs(&self) -> Catalogs {
        Catalogs {
            en: crate::EN,
            de: crate::DE,
        }
    }

    fn commands(&self) -> &'static [CommandDef] {
        COMMANDS
    }

    fn menus(&self, menus: &mut Vec<Menu>) {
        if let Some(view) = menus.iter_mut().find(|m| m.id == "view") {
            view.items.extend([
                MenuItem::Separator,
                MenuItem::Command("terminal.new"),
                MenuItem::Command("terminal.focus"),
            ]);
        }
    }

    fn keybindings(&self) -> Option<&'static str> {
        Some(KEYS)
    }

    fn settings(&self) -> Vec<SettingDef> {
        let d = |key, title, kind, default, description| SettingDef {
            key,
            title,
            kind,
            default,
            description,
            category: "Terminal",
        };
        vec![
            d(
                "terminal.shell",
                "Shell",
                Kind::Text,
                "auto".into(),
                "The program in the terminal: \"auto\" takes the shell of the system (SHELL, else /bin/sh), else a path. Applies to new terminals.",
            ),
            d(
                "terminal.fontSize",
                "Font size",
                Kind::Int { min: 8, max: 32 },
                13.into(),
                "Font size in the terminal in points.",
            ),
            d(
                "terminal.scrollback",
                "Scrollback lines",
                Kind::Int {
                    min: 100,
                    max: 100_000,
                },
                5000.into(),
                "How many lines a terminal keeps for scrolling back. Applies to new terminals.",
            ),
            d(
                "terminal.copyOnSelect",
                "Copy on selection",
                Kind::Bool,
                false.into(),
                "Copy selected text to the clipboard at once (else with Ctrl+Shift+C).",
            ),
        ]
    }

    fn owns(&self, panel: &PanelId) -> bool {
        number_of(panel).is_some()
    }

    fn panel_title(&self, panel: &PanelId) -> String {
        let number = number_of(panel).unwrap_or(0).to_string();
        let tab = self.tabs.get(panel);
        let term = tab.and_then(|t| t.term.as_ref());
        let title = term
            .and_then(Terminal::title)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map_or_else(|| tf("terminal.title", &[("n", &number)]), str::to_owned);
        if term.is_some_and(|t| t.exit().is_some()) {
            format!("{title} {}", t("terminal.ended"))
        } else {
            title
        }
    }

    fn panel_ui(&mut self, panel: &PanelId, ui: &mut egui::Ui, cx: &mut Context<'_>) {
        let style = self.style(ui.visuals());
        let actions = show(ui, self.tab(panel), &style);
        if self.tab(panel).focused {
            self.last = Some(panel.clone());
        }
        let ctx = ui.ctx().clone();
        self.apply(panel, actions, &ctx, cx);
    }

    fn run(&mut self, command: &str, cx: &mut Context<'_>) -> bool {
        self.read_context(cx);
        match command {
            "terminal.new" => self.open_new(cx),
            "terminal.focus" => self.focus(cx),
            _ => return false,
        }
        true
    }

    fn tick(&mut self, ctx: &egui::Context, panels: &[PanelId], cx: &mut Context<'_>) {
        self.read_context(cx);
        // Let go of the tabs that are gone, together with their processes.
        self.tabs.retain(|panel, _| panels.contains(panel));
        for panel in panels {
            self.tab(panel);
        }
        let waiting: Vec<PanelId> = self
            .tabs
            .iter()
            .filter(|(_, t)| t.term.is_none() && t.error.is_none())
            .map(|(p, _)| p.clone())
            .collect();
        for panel in waiting {
            if let Some(mut tab) = self.tabs.remove(&panel) {
                self.start(&mut tab, ctx);
                self.tabs.insert(panel, tab);
            }
        }
        for tab in self.tabs.values_mut() {
            // Set again by the tab that is drawn with the focus.
            tab.focused = false;
            if let Some(term) = tab.term.as_mut() {
                let pump = term.pump();
                if pump.more || pump.changed {
                    ctx.request_repaint();
                }
            }
        }
    }

    fn captures_keyboard(&self) -> Option<&'static [&'static str]> {
        self.tabs.values().any(|t| t.focused).then_some(PASSTHROUGH)
    }
}
