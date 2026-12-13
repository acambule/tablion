//! The main window: wires settings, commands, session and the shell around an [`Application`].

use std::path::PathBuf;

use eframe::egui;
use kit_commands::menu::MenuItem;
use kit_commands::menu::{Menu, default_menus};
use kit_commands::ribbon::{Ribbon, default_ribbon};
use kit_commands::{CommandQueue, CommandState, Registry};
use kit_i18n::{Language, set_language, t, tf};
use kit_keymap::{Keymap, builtin_layouts, load_user_layouts};
use kit_layout::{Container, DockLayout, PanelId, PanelKind};
use kit_session::{GlobalSession, SessionStore, WindowGeometry};
use kit_settings::{Layer, Resolved, resolve, user_settings_path};
use kit_shell::{
    ActivityBar, ActivityEvent, ActivityItem, BarSide, BurgerEntry, Commands, DockUi,
    KeyDispatcher, KeyEvent, PanelHost, PrimaryState, RibbonBar, RibbonState, StatusBar,
    StatusItem, StatusItems, StatusSide, TitleBar, WindowSync, key_context, show_primary, window,
};

use crate::context::{Context, DOCUMENT, Request, file_of, file_tab};
use crate::dialog_host::Dialog;
use crate::fonts::Fonts;
use crate::session::{AUTOSAVE_INTERVAL_DURATION, sanitize_geometry};
use crate::settings::{load_user, write_setting};
use crate::themes::{
    Themes, activity_colors, dock_colors, ribbon_colors, status_colors, title_colors,
};
use crate::{Application, Catalogs, DE, EN, FileChange, Identity, Module, Navigation, View};

/// Id of the welcome tab in the dock layout.
pub(crate) const WELCOME_PANEL: &str = "welcome";

/// Prefix of the commands that the language drop-down of the ribbon queues.
const SET_LANGUAGE: &str = "app.setLanguage:";

/// The commands the kit itself carries out; the others of the kit stay disabled until the
/// application takes them over.
const OWN: &[&str] = &[
    "app.quit",
    "app.settings",
    "app.showWelcome",
    "app.showShortcuts",
    "app.about",
    "app.toggleFullscreen",
    "app.toggleSidebar",
    "app.toggleActivityBar",
    "app.moveActivityBar",
    "app.toggleBottomPanel",
    "app.toggleStatusBar",
    "app.toggleRibbon",
    "app.switchLanguage",
    "app.switchTheme",
];

/// Where the kit reads and writes; `None` neither reads nor writes (tests).
#[derive(Clone, Debug, Default)]
pub struct Paths {
    pub config: Option<PathBuf>,
    /// The folder of the session (`session.json`): the state folder of the user.
    pub data: Option<PathBuf>,
}

impl Paths {
    /// The folders of the user, named after the application.
    pub fn user() -> Self {
        Self {
            config: kit_settings::config_dir(),
            data: kit_settings::state_dir(),
        }
    }
}

/// Registers everything the application brings along: folder names, catalogs, settings and key
/// bindings. Must run before settings are read. Running it again does no harm.
fn prepare(identity: Identity, app: &dyn Application, modules: &[Box<dyn Module>]) {
    kit_settings::set_app_id(identity.id);
    kit_commands::register_catalogs();
    kit_shell::register_catalogs();
    let name = serde_json::json!({ "app.name": identity.name }).to_string();
    let kit = Catalogs { en: EN, de: DE };
    // The order matters: a later catalog may replace texts of an earlier one.
    let mut catalogs = vec![kit];
    catalogs.extend(modules.iter().map(|m| m.catalogs()));
    catalogs.push(app.catalogs());
    for (language, json) in [Language::En, Language::De]
        .into_iter()
        .map(|l| (l, name.as_str()))
        .chain(
            catalogs
                .iter()
                .flat_map(|c| [(Language::En, c.en), (Language::De, c.de)]),
        )
    {
        kit_i18n::register(language, json).expect("the catalogs are valid");
    }
    for module in modules {
        kit_settings::register_settings(module.settings());
        if let Some(json) = module.keybindings() {
            Keymap::register_defaults(json);
        }
    }
    kit_icons::register(app.icons());
    for &(pack, icons) in app.icon_packs() {
        kit_icons::register_pack(pack, icons);
    }
    if let Some(mapping) = app.icon_mapping() {
        match kit_icons::register_mapping(mapping) {
            Ok(problems) => problems.iter().for_each(|p| tracing::warn!("icons: {p}")),
            Err(e) => tracing::warn!("icons: the mapping of the application: {e}"),
        }
    }
    kit_settings::register_settings(app.settings());
    if let Some(json) = app.keybindings() {
        Keymap::register_defaults(json);
    }
}

/// The views of the primary sidebar: those of the modules, then those of the application.
fn all_views(app: &dyn Application, modules: &[Box<dyn Module>]) -> Vec<View> {
    modules
        .iter()
        .flat_map(|m| m.views())
        .chain(app.views())
        .copied()
        .collect()
}

/// The part of a key map that still applies while a module has the keyboard.
fn passthrough(keymap: &Keymap, commands: &[&str]) -> Keymap {
    let mut map = keymap.clone();
    map.retain_known_quiet(&|command| commands.contains(&command));
    map
}

/// The built-in key map, the chosen keyboard layout on top of it and the user's
/// `keybindings.json` on top of that.
/// The icons the user chose for functions, in `<config>/icons.jsonc`; no file, no choice.
fn load_icon_mapping(config: Option<&std::path::Path>) {
    let text = config.and_then(|dir| std::fs::read_to_string(dir.join("icons.jsonc")).ok());
    match kit_icons::set_user_mapping(text.as_deref()) {
        Ok(problems) => problems
            .iter()
            .for_each(|p| tracing::warn!("icons.jsonc: {p}")),
        Err(e) => tracing::warn!("icons.jsonc: {e}"),
    }
}

fn load_keymap(config: Option<&std::path::Path>, layout: &str) -> &'static Keymap {
    let mut layouts = builtin_layouts();
    if let Some(dir) = config {
        let taken: Vec<String> = layouts.iter().map(|l| l.id.clone()).collect();
        let taken: Vec<&str> = taken.iter().map(String::as_str).collect();
        let (own, problems) = load_user_layouts(&dir.join("keymaps"), &taken);
        for problem in problems {
            tracing::warn!("keymaps: {problem}");
        }
        layouts.extend(own);
    }
    let mut map = match Keymap::with_layout(Keymap::builtin(), &layouts, layout) {
        Ok((map, problems)) => {
            for problem in problems {
                tracing::warn!("keymaps: {problem}");
            }
            map
        }
        Err(e) => {
            tracing::warn!("keymaps: {e}");
            Keymap::builtin().clone()
        }
    };
    let user = config.and_then(|d| std::fs::read_to_string(d.join("keybindings.json")).ok());
    if let Some(text) = user {
        for problem in map.apply_user(&text) {
            tracing::warn!("keybindings: {problem}");
        }
    }
    Box::leak(Box::new(map))
}

pub struct KitApp<A: Application> {
    pub(crate) app: A,
    modules: Vec<Box<dyn Module>>,
    pub(crate) identity: Identity,
    pub(crate) paths: Paths,
    /// What the user file sets, and the effective values of the kit's settings.
    pub(crate) user: Layer,
    pub(crate) settings: Resolved,
    pub(crate) registry: Registry,
    menus: Vec<Menu>,
    ribbon_def: Ribbon,
    pub(crate) ribbon: bool,
    /// The application offers the burger menu only.
    burger_only: bool,
    pub(crate) burger: Vec<BurgerEntry>,
    ribbon_state: RibbonState,
    pub(crate) keymap: &'static Keymap,
    pub(crate) queue: CommandQueue,
    sync: WindowSync,
    pub(crate) primary: PrimaryState,
    pub(crate) bar_side: BarSide,
    pub(crate) layout: DockLayout,
    dock: DockUi,
    pub(crate) status_visible: bool,
    /// The last message, shown at the left of the status bar.
    pub(crate) message: Option<String>,
    pub(crate) themes: Themes,
    pub(crate) fonts: Fonts,
    pub(crate) icons: kit_icons::IconManager,
    keys: KeyDispatcher,
    /// Text and tooltip of the status item for an open key sequence.
    pending_hint: Option<(String, String)>,
    pub(crate) dialog: Option<Dialog>,
    /// The size the user gave the dialog of the settings.
    pub(crate) settings_size: Option<egui::Vec2>,
    pub(crate) requests: Vec<Request>,
    pub(crate) store: Option<SessionStore>,
    /// The session as it was loaded or last saved, with what the kit does not manage.
    pub(crate) global: GlobalSession,
    pub(crate) saved: GlobalSession,
    pub(crate) geometry: Option<WindowGeometry>,
    pub(crate) last_autosave: f64,
    /// The folder the user works in.
    pub(crate) folder: Option<PathBuf>,
    /// The user has answered the question about unsaved changes: the window may close.
    pub(crate) quit_confirmed: bool,
}

/// What the commands report about the window.
pub(crate) struct State<'a, A: Application> {
    app: &'a A,
    modules: &'a [Box<dyn Module>],
    fullscreen: bool,
    ribbon: bool,
    primary: &'a PrimaryState,
    layout: &'a DockLayout,
    status_visible: bool,
    /// How many tabs the focused document group has.
    tabs: usize,
}

impl<A: Application> CommandState for State<'_, A> {
    fn checked(&self, id: &str) -> Option<bool> {
        match id {
            "app.toggleFullscreen" => Some(self.fullscreen),
            "app.toggleSidebar" => Some(self.primary.sidebar_visible),
            "app.toggleActivityBar" => Some(self.primary.bar_visible),
            "app.toggleBottomPanel" => Some(self.layout.is_visible(Container::Bottom)),
            "app.toggleStatusBar" => Some(self.status_visible),
            "app.toggleRibbon" => Some(self.ribbon),
            _ => self.app.checked(id),
        }
    }

    fn enabled(&self, id: &str) -> bool {
        let own = self.app.enabled(id);
        if let Some(enabled) = own.or_else(|| self.modules.iter().find_map(|m| m.enabled(id))) {
            return enabled;
        }
        match id {
            "app.toggleActivityBar" => self.app.activity_bar(),
            "app.toggleBottomPanel" => has_bottom_panel(self.layout),
            "app.closeTab" | "app.closeAllTabs" => self.tabs > 0,
            "app.nextTab" | "app.previousTab" => self.tabs > 1,
            _ => {
                OWN.contains(&id)
                    || self.app.commands().iter().any(|c| c.id == id)
                    || self
                        .modules
                        .iter()
                        .any(|m| m.commands().iter().any(|c| c.id == id))
            }
        }
    }
}

impl<A: Application> KitApp<A> {
    /// The application with its saved arrangement. With empty [`Paths`] nothing is read or
    /// written, which is what tests want.
    pub fn new(identity: Identity, app: A, paths: Paths) -> Self {
        let modules = app.modules();
        prepare(identity, &app, &modules);
        let user = load_user(paths.config.as_deref());
        let settings = resolve(&[&user]);
        set_language(Language::from_setting(&settings.language));
        let store = paths.data.clone().map(SessionStore::new);
        let global = store.as_ref().map(|s| {
            let loaded = s.load_global();
            if let Some(warning) = &loaded.warning {
                tracing::warn!("session: {warning}");
            }
            loaded.value
        });
        let global = global.unwrap_or_default();
        let (themes, problems) = Themes::load(paths.config.as_deref(), &settings.color_theme);
        for problem in problems {
            tracing::warn!("theme: {problem}");
        }
        let mut registry = Registry::core();
        for module in &modules {
            registry.register(module.commands());
        }
        registry.register(app.commands());
        let mut menus = default_menus();
        for module in &modules {
            module.menus(&mut menus);
        }
        app.menus(&mut menus);
        let mut ribbon_def = default_ribbon();
        app.ribbon(&mut ribbon_def);
        load_icon_mapping(paths.config.as_deref());
        let burger = app
            .burger_menu()
            .into_iter()
            .map(|item| BurgerEntry {
                item,
                icon: match item {
                    MenuItem::Command(id) => app.command_icon(id).or_else(|| command_icon(id)),
                    _ => None,
                },
            })
            .collect();
        let burger_only = app.navigation() == Navigation::BurgerOnly;
        let views = all_views(&app, &modules);
        let primary = PrimaryState {
            view: views.first().map(|v| v.id.to_owned()),
            sidebar_visible: !views.is_empty(),
            bar_visible: app.activity_bar(),
            ..PrimaryState::default()
        };
        let layout = default_layout(&app);
        let mut kit = Self {
            keymap: load_keymap(paths.config.as_deref(), &settings.keybindings_layout),
            ribbon: !burger_only && settings.navigation.trim().eq_ignore_ascii_case("ribbon"),
            burger_only,
            burger,
            bar_side: BarSide::parse(&settings.activity_bar_position),
            status_visible: settings.status_bar,
            identity,
            paths,
            user,
            settings,
            registry,
            menus,
            ribbon_def,
            ribbon_state: RibbonState::default(),
            queue: CommandQueue::default(),
            sync: WindowSync::default(),
            primary,
            layout,
            dock: DockUi::default(),
            message: None,
            themes,
            fonts: Fonts::default(),
            icons: kit_icons::IconManager::new(),
            keys: KeyDispatcher::default(),
            pending_hint: None,
            dialog: None,
            settings_size: None,
            requests: Vec::new(),
            store,
            global: GlobalSession::default(),
            saved: GlobalSession::default(),
            geometry: None,
            last_autosave: 0.0,
            folder: None,
            quit_confirmed: false,
            app,
            modules,
        };
        kit.restore_ui(&global.ui);
        kit.folder = global.folder.clone().filter(|f| f.is_dir());
        kit.geometry = global.window.map(sanitize_geometry);
        kit.global = global;
        // What counts as saved: the session as it is after restoring.
        kit.saved = kit.snapshot();
        kit
    }

    pub(crate) fn views(&self) -> Vec<View> {
        all_views(&self.app, &self.modules)
    }

    pub(crate) fn module_states(&self) -> impl Iterator<Item = (String, serde_json::Value)> + '_ {
        self.modules
            .iter()
            .filter_map(|m| Some((m.id().to_owned(), m.save_state()?)))
    }

    pub(crate) fn restore_modules(
        &mut self,
        states: &std::collections::BTreeMap<String, serde_json::Value>,
    ) {
        for module in &mut self.modules {
            if let Some(state) = states.get(module.id()) {
                module.restore_state(state);
            }
        }
    }

    /// The folder the user works in.
    pub fn folder(&self) -> Option<&std::path::Path> {
        self.folder.as_deref()
    }

    /// Opens a folder to work in, or closes it.
    pub fn open_folder(&mut self, folder: Option<PathBuf>) {
        self.folder = folder;
    }

    /// Asks for a file to be shown, for example one given on the command line.
    pub fn open_file(&mut self, path: &std::path::Path) {
        self.requests.push(Request::OpenFile {
            path: path.to_owned(),
            preview: false,
        });
        self.apply_requests();
    }

    /// Reports renamed or deleted files, as [`Context::file_changed`] does.
    pub fn report(&mut self, change: FileChange) {
        self.requests.push(Request::FileChanged(change));
        self.apply_requests();
    }

    /// The application, to change it from outside; for tests.
    pub fn application_mut(&mut self) -> &mut A {
        &mut self.app
    }

    pub fn application(&self) -> &A {
        &self.app
    }

    pub fn layout(&self) -> &DockLayout {
        &self.layout
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Changes a setting as the settings dialog does; for tests of applications and modules.
    pub fn set_setting_for_test(&mut self, key: &str, value: impl Into<serde_json::Value>) {
        self.set_setting(key, value.into());
    }

    /// The title a tab shows.
    pub fn title_of(&self, panel: &PanelId) -> String {
        if let Some(module) = self.modules.iter().find(|m| m.owns(panel)) {
            return module.panel_title(panel);
        }
        self.app
            .panel_title(panel)
            .unwrap_or_else(|| t(&format!("panel.{}", panel.0)).to_owned())
    }

    /// Queues a command and carries out everything that is queued.
    pub fn execute(&mut self, command: &str, ctx: &egui::Context) {
        self.queue.push(command.to_owned());
        self.run_commands(ctx);
    }

    pub(crate) fn start_geometry(&self) -> Option<WindowGeometry> {
        self.geometry
    }

    /// Whether the window is drawn without decorations of the window manager.
    pub(crate) fn custom_title_bar(&self) -> bool {
        !self
            .settings
            .title_bar_style
            .trim()
            .eq_ignore_ascii_case("system")
    }

    pub(crate) fn add_missing_panels(&mut self) {
        for spec in self.app.panels() {
            let id = PanelId::new(spec.id);
            if self.layout.find_panel(&id).is_none() && !self.layout.is_hidden(&id) {
                let _ = self.layout.add_panel(id, spec.kind, spec.container, None);
            }
        }
    }

    /// Changes a setting, applies it to the window and writes it into the user file.
    pub(crate) fn set_setting(&mut self, key: &str, value: serde_json::Value) {
        let layer = Layer::parse(&serde_json::json!({ key: value }).to_string(), "change").0;
        if layer.is_empty() {
            self.message = Some(tf("status.setting_invalid", &[("key", key)]));
            return;
        }
        if let Some(dir) = &self.paths.config {
            if let Err(e) = write_setting(&user_settings_path(dir), key, &value) {
                tracing::error!("settings not saved: {e}");
            }
            self.user = load_user(Some(dir));
        }
        // Without a file (tests) the change still applies for this run.
        let user = self.user.clone();
        let mut resolved = resolve(&[&user, &layer]);
        if self.paths.config.is_none() {
            let mut merged: Vec<(&'static str, serde_json::Value)> = Vec::new();
            for def in kit_settings::schema() {
                if let Some(v) = layer.get(def.key).or_else(|| user.get(def.key)) {
                    merged.push((def.key, v.clone()));
                }
            }
            self.user = Layer::from_values(merged);
            resolved = resolve(&[&self.user]);
        }
        self.settings = resolved;
        self.apply_setting(key);
    }

    /// Puts every setting back to its default; the old file stays as `settings.json.bak`.
    fn reset_settings(&mut self) {
        // What an open dialog has collected belongs to the settings that go.
        if let Some(Dialog::Settings(state)) = &mut self.dialog {
            state.pending.clear();
        }
        if let Some(dir) = self.paths.config.clone() {
            let path = user_settings_path(&dir);
            if path.exists() {
                let backup = path.with_extension("json.bak");
                if let Err(e) = std::fs::copy(&path, &backup) {
                    tracing::error!("settings not backed up, left as they are: {e}");
                    self.message = Some(tf(
                        "status.settings_reset_failed",
                        &[("reason", &e.to_string())],
                    ));
                    return;
                }
            }
            if let Err(e) = std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(&path, kit_settings::template("User settings")))
            {
                tracing::error!("settings not reset: {e}");
                self.message = Some(tf(
                    "status.settings_reset_failed",
                    &[("reason", &e.to_string())],
                ));
                return;
            }
            self.user = load_user(Some(&dir));
        } else {
            self.user = Layer::default();
        }
        let user = self.user.clone();
        self.settings = resolve(&[&user]);
        for key in [
            "workbench.colorTheme",
            "window.language",
            "window.navigation",
            "window.activityBarPosition",
            "window.statusBar",
            "keybindings.layout",
        ] {
            self.apply_setting(key);
        }
        self.message = Some(t("status.settings_reset").to_owned());
    }

    /// Applies what a changed setting means for the window.
    fn apply_setting(&mut self, key: &str) {
        match key {
            "workbench.colorTheme" => {
                self.themes.select(&self.settings.color_theme);
            }
            "window.language" => set_language(Language::from_setting(&self.settings.language)),
            "window.navigation" => {
                self.ribbon =
                    !self.burger_only && self.settings.navigation.eq_ignore_ascii_case("ribbon");
            }
            "window.activityBarPosition" => {
                self.bar_side = BarSide::parse(&self.settings.activity_bar_position);
            }
            "window.statusBar" => self.status_visible = self.settings.status_bar,
            "keybindings.layout" => {
                self.keymap = load_keymap(
                    self.paths.config.as_deref(),
                    &self.settings.keybindings_layout,
                );
            }
            _ => {}
        }
    }

    fn set_language_to(&mut self, next: Language) {
        self.set_setting("window.language", next.code().into());
        self.message = Some(tf(
            "status.language_changed",
            &[("name", next.native_name())],
        ));
    }

    fn switch_language(&mut self) {
        let all = Language::ALL;
        let at = all.iter().position(|l| *l == kit_i18n::language());
        self.set_language_to(all[(at.unwrap_or(0) + 1) % all.len()]);
    }

    fn switch_theme(&mut self) {
        let name = self.themes.next_name();
        self.set_setting("workbench.colorTheme", name.clone().into());
        self.message = Some(tf("status.theme_changed", &[("name", &name)]));
    }

    pub(crate) fn status_items(&self) -> StatusItems {
        let mut items = StatusItems::default();
        let message = self
            .message
            .clone()
            .unwrap_or_else(|| t("status.ready").to_owned());
        items.set(StatusItem::new("message", StatusSide::Left).text(message));
        if let Some((text, tooltip)) = &self.pending_hint {
            items.set(
                StatusItem::new("keys.pending", StatusSide::Left)
                    .order(-100)
                    .text(text.clone())
                    .tooltip(tooltip.clone())
                    .important(true),
            );
        }
        if has_bottom_panel(&self.layout) {
            items.set(
                StatusItem::new("bottom", StatusSide::Right)
                    .order(-10)
                    .text(t("status.bottom"))
                    .tooltip(t("status.bottom_tip"))
                    .command("app.toggleBottomPanel")
                    .active(self.layout.is_visible(Container::Bottom)),
            );
        }
        items.set(
            StatusItem::new("language", StatusSide::Right)
                .order(10)
                .text(kit_i18n::language().native_name())
                .tooltip(t("status.language_tip"))
                .command("app.switchLanguage"),
        );
        self.app.status_items(&mut items);
        items
    }

    /// The tabs of the document group that has the focus, with the active one.
    fn document_group(&self) -> Option<(Vec<PanelId>, usize)> {
        let group = self.layout.group(self.layout.document_group()?)?;
        Some((group.tabs.clone(), group.active))
    }

    fn tab_count(&self) -> usize {
        self.document_group().map_or(0, |(tabs, _)| tabs.len())
    }

    fn cycle_tab(&mut self, step: isize) {
        if let Some((tabs, active)) = self.document_group()
            && tabs.len() > 1
        {
            let next = (active as isize + step).rem_euclid(tabs.len() as isize) as usize;
            let _ = self.layout.activate(&tabs[next]);
        }
    }

    fn owner(&self, panel: &PanelId) -> Option<usize> {
        self.modules.iter().position(|m| m.owns(panel))
    }

    fn close_panel(&mut self, panel: &PanelId) {
        if self.owner(panel).is_some() {
            let _ = self.layout.close_panel(panel);
        } else if self.app.unsaved().contains(panel) {
            self.ask_before_closing(panel.clone());
        } else if self.app.request_close(panel) {
            let _ = self.layout.close_panel(panel);
        }
    }

    fn close_active_tab(&mut self) {
        if let Some((tabs, active)) = self.document_group()
            && let Some(panel) = tabs.get(active)
        {
            self.close_panel(panel);
        }
    }

    fn close_all_tabs(&mut self) {
        let documents: Vec<PanelId> = self
            .layout
            .panels()
            .filter(|p| self.layout.kind_of(p) == Some(PanelKind::Document))
            .cloned()
            .collect();
        for panel in documents {
            self.close_panel(&panel);
        }
    }

    /// Opens a document tab in the center, or brings it to the front.
    pub(crate) fn open_document(&mut self, panel: PanelId) {
        if self.layout.find_panel(&panel).is_none() {
            let _ = self
                .layout
                .add_panel(panel.clone(), DOCUMENT, Container::Center, None);
        }
        let _ = self.layout.activate(&panel);
    }

    fn show_panel(&mut self, panel: &PanelId) {
        if self.layout.is_hidden(panel) {
            let _ = self.layout.show_panel(panel);
        }
        if let Some((container, _)) = self.layout.find_panel(panel) {
            self.layout.set_visible(container, true);
        }
        let _ = self.layout.activate(panel);
    }

    /// Carries out what was asked for, including what that asks for in turn.
    pub(crate) fn apply_requests(&mut self) {
        // Bounded, so that two parts answering each other cannot hang the window.
        for _ in 0..8 {
            if self.requests.is_empty() {
                return;
            }
            for request in std::mem::take(&mut self.requests) {
                self.apply_request(request);
            }
        }
        self.requests.clear();
    }

    fn apply_request(&mut self, request: Request) {
        match request {
            Request::OpenDocument(panel) => self.open_document(panel),
            Request::OpenPanel(panel, kind, container) => {
                if self.layout.find_panel(&panel).is_none() && !self.layout.is_hidden(&panel) {
                    let _ = self.layout.add_panel(panel.clone(), kind, container, None);
                }
                self.show_panel(&panel);
            }
            Request::ShowPanel(panel) => self.show_panel(&panel),
            Request::Close(panel) => self.close_panel(&panel),
            Request::SetSetting(key, value) => self.set_setting(&key, value),
            Request::ResetSettings => self.reset_settings(),
            Request::ShowView(view) => {
                if self.views().iter().any(|v| v.id == view) {
                    self.primary.view = Some(view);
                    self.primary.sidebar_visible = true;
                }
            }
            Request::SetFolder(folder) => self.folder = folder,
            Request::OpenFile { path, preview } => self.show_file(&path, preview),
            Request::FileChanged(change) => self.file_changed(&change),
        }
    }

    fn show_file(&mut self, path: &std::path::Path, preview: bool) {
        let mut cx = Context {
            queue: &mut self.queue,
            message: &mut self.message,
            user: &self.user,
            requests: &mut self.requests,
            folder: self.folder.as_deref(),
            keymap: self.keymap,
            registry: &self.registry,
            burger: &self.burger,
        };
        if self.app.open_file(path, preview, &mut cx)
            || self
                .modules
                .iter_mut()
                .any(|m| m.open_file(path, preview, &mut cx))
        {
            return;
        }
        let path = path.display().to_string();
        self.message = Some(tf("status.cannot_open", &[("path", &path)]));
    }

    /// Moves the tabs of renamed files along and closes those of deleted ones. A tab with
    /// unsaved changes stays, so that its content is not lost with the file.
    fn follow_files(&mut self, change: &FileChange) {
        let tabs: Vec<(PanelId, PathBuf)> = self
            .layout
            .panels()
            .filter_map(|p| Some((p.clone(), file_of(p)?)))
            .collect();
        let unsaved = self.app.unsaved();
        for (panel, path) in tabs {
            match change {
                FileChange::Renamed { from, to } => {
                    if let Ok(rest) = path.strip_prefix(from) {
                        let new = if rest.as_os_str().is_empty() {
                            to.clone()
                        } else {
                            to.join(rest)
                        };
                        let _ = self
                            .layout
                            .replace_panel(&panel, PanelId::new(file_tab(&new)));
                    }
                }
                FileChange::Removed(gone) => {
                    if path.starts_with(gone) && !unsaved.contains(&panel) {
                        let _ = self.layout.close_panel(&panel);
                    }
                }
            }
        }
    }

    fn file_changed(&mut self, change: &FileChange) {
        self.follow_files(change);
        let mut cx = Context {
            queue: &mut self.queue,
            message: &mut self.message,
            user: &self.user,
            requests: &mut self.requests,
            folder: self.folder.as_deref(),
            keymap: self.keymap,
            registry: &self.registry,
            burger: &self.burger,
        };
        self.app.file_changed(change, &mut cx);
        for module in &mut self.modules {
            module.file_changed(change, &mut cx);
        }
    }

    /// Reads the key strokes of the frame: the commands go to the queue, an open sequence shows
    /// in the status bar. Call it before anything is drawn.
    pub(crate) fn handle_keys(&mut self, ctx: &egui::Context) {
        // While a dialog is open nothing else can be operated, shortcuts included.
        if self.dialog.is_some() {
            self.pending_hint = None;
            return;
        }
        let mut key_ctx = key_context(&self.layout, ctx.egui_wants_keyboard_input());
        for name in self
            .modules
            .iter()
            .flat_map(|m| m.key_context())
            .chain(self.app.key_context())
        {
            key_ctx = key_ctx.with(name);
        }
        let captured = self.modules.iter().find_map(|m| m.captures_keyboard());
        let reduced = captured.map(|commands| passthrough(self.keymap, commands));
        let events = self
            .keys
            .process(ctx, reduced.as_ref().unwrap_or(self.keymap), &key_ctx);
        for event in events {
            self.pending_hint = None;
            match event {
                KeyEvent::Command(id) => self.queue.push(id),
                KeyEvent::Pending(first) => {
                    let options: Vec<String> = self
                        .keymap
                        .continuations(&first, &key_ctx)
                        .into_iter()
                        .map(|(second, command)| {
                            let title = self.registry.get(command).map(|d| d.title());
                            format!("{} {}", second.text(), title.unwrap_or(command.to_owned()))
                        })
                        .collect();
                    let text = tf("status.keys_pending", &[("keys", &first.text())]);
                    self.pending_hint = Some((text, options.join("\n")));
                }
                KeyEvent::Cancelled => {}
                KeyEvent::Unbound { first, second } => {
                    self.message = Some(tf(
                        "status.not_a_sequence",
                        &[("first", &first.text()), ("second", &second.text())],
                    ));
                }
            }
        }
    }

    fn is_enabled(&self, id: &str) -> bool {
        State {
            app: &self.app,
            modules: &self.modules,
            fullscreen: false,
            ribbon: self.ribbon,
            primary: &self.primary,
            layout: &self.layout,
            status_visible: self.status_visible,
            tabs: self.tab_count(),
        }
        .enabled(id)
    }

    pub(crate) fn run_commands(&mut self, ctx: &egui::Context) {
        for id in self.queue.drain() {
            if let Some(code) = id.strip_prefix(SET_LANGUAGE) {
                self.set_language_to(Language::from_setting(code));
                continue;
            }
            // A shortcut must not run what the menu shows as disabled.
            if self.registry.contains(&id) && !self.is_enabled(&id) {
                continue;
            }
            let mut cx = Context {
                queue: &mut self.queue,
                message: &mut self.message,
                user: &self.user,
                requests: &mut self.requests,
                folder: self.folder.as_deref(),
                keymap: self.keymap,
                registry: &self.registry,
                burger: &self.burger,
            };
            if self.app.run(&id, &mut cx) || self.modules.iter_mut().any(|m| m.run(&id, &mut cx)) {
                self.apply_requests();
                continue;
            }
            self.apply_requests();
            match id.as_str() {
                "app.quit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                "app.settings" => {
                    if !matches!(self.dialog, Some(Dialog::Settings(_))) {
                        // Whatever an earlier dialog left behind is dropped.
                        self.app.settings_closed();
                        self.dialog = Some(Dialog::settings());
                    }
                }
                "app.showShortcuts" => self.dialog = Some(Dialog::Shortcuts),
                "app.about" => self.dialog = Some(Dialog::About),
                "app.showWelcome" => self.open_document(PanelId::new(WELCOME_PANEL)),
                "app.toggleFullscreen" => window::toggle_fullscreen(ctx),
                "app.toggleSidebar" => self.primary.toggle_sidebar(),
                "app.toggleActivityBar" if self.app.activity_bar() => self.primary.toggle_bar(),
                "app.moveActivityBar" => {
                    let side = self.bar_side.other();
                    self.set_setting("window.activityBarPosition", side.id().into());
                }
                "app.toggleBottomPanel" => {
                    let visible = self.layout.is_visible(Container::Bottom);
                    self.layout.set_visible(Container::Bottom, !visible);
                }
                "app.toggleStatusBar" => self.status_visible = !self.status_visible,
                "app.toggleRibbon" if !self.burger_only => {
                    let next = if self.ribbon { "menu" } else { "ribbon" };
                    self.set_setting("window.navigation", next.into());
                }
                "app.switchLanguage" => self.switch_language(),
                "app.switchTheme" => self.switch_theme(),
                "app.closeTab" => self.close_active_tab(),
                "app.closeAllTabs" => self.close_all_tabs(),
                "app.nextTab" => self.cycle_tab(1),
                "app.previousTab" => self.cycle_tab(-1),
                _ => {}
            }
        }
    }

    fn tick_modules(&mut self, ctx: &egui::Context) {
        let existing: Vec<PanelId> = self.layout.panels().cloned().collect();
        for module in &mut self.modules {
            let own: Vec<PanelId> = existing
                .iter()
                .filter(|p| module.owns(p))
                .cloned()
                .collect();
            let mut cx = Context {
                queue: &mut self.queue,
                message: &mut self.message,
                user: &self.user,
                requests: &mut self.requests,
                folder: self.folder.as_deref(),
                keymap: self.keymap,
                registry: &self.registry,
                burger: &self.burger,
            };
            module.tick(ctx, &own, &mut cx);
        }
        let mut cx = Context {
            queue: &mut self.queue,
            message: &mut self.message,
            user: &self.user,
            requests: &mut self.requests,
            folder: self.folder.as_deref(),
            keymap: self.keymap,
            registry: &self.registry,
            burger: &self.burger,
        };
        self.app.tick(ctx, &mut cx);
        self.apply_requests();
    }

    fn show_overlays(&mut self, ctx: &egui::Context) {
        for module in &mut self.modules {
            let mut cx = Context {
                queue: &mut self.queue,
                message: &mut self.message,
                user: &self.user,
                requests: &mut self.requests,
                folder: self.folder.as_deref(),
                keymap: self.keymap,
                registry: &self.registry,
                burger: &self.burger,
            };
            module.overlay(ctx, &mut cx);
        }
        let mut cx = Context {
            queue: &mut self.queue,
            message: &mut self.message,
            user: &self.user,
            requests: &mut self.requests,
            folder: self.folder.as_deref(),
            keymap: self.keymap,
            registry: &self.registry,
            burger: &self.burger,
        };
        self.app.overlay(ctx, &mut cx);
    }

    /// The dock only hides tools that are closed; a tab of a module is gone for good.
    fn discard_closed_module_tabs(&mut self) {
        let closed: Vec<PanelId> = self
            .layout
            .panels()
            .filter(|p| self.layout.is_hidden(p) && self.owner(p).is_some())
            .cloned()
            .collect();
        for panel in closed {
            let _ = self.layout.close_panel(&panel);
        }
    }

    /// The text of a command with its shortcut, for tooltips.
    fn command_hint(&self, id: &str) -> String {
        let title = self.registry.get(id).map(|d| d.title()).unwrap_or_default();
        match self.keymap.bindings_for(id).next() {
            Some(binding) => format!("{title} ({})", binding.keys().text()),
            None => title,
        }
    }

    /// Draws one frame of the window.
    pub(crate) fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.handle_keys(&ctx);
        self.guard_window_close(&ctx);
        self.tick_modules(&ctx);
        self.track_window(&ctx);
        self.autosave(ctx.input(|i| i.time));
        // An idle window draws nothing; this wakes it up now and then to look for changes to save.
        ctx.request_repaint_after(AUTOSAVE_INTERVAL_DURATION);
        self.themes.apply(&ctx);
        self.fonts.sync(&ctx, &self.user);
        let palette = *self.themes.palette();
        let custom = self.custom_title_bar();
        let title = self.identity.name;
        self.sync.sync(&ctx, title, custom);
        window::edges(&ctx, custom);

        let state = State {
            app: &self.app,
            modules: &self.modules,
            fullscreen: window::is_fullscreen(&ctx),
            ribbon: self.ribbon,
            primary: &self.primary,
            layout: &self.layout,
            status_visible: self.status_visible,
            tabs: self.tab_count(),
        };
        let keymap = self.keymap;
        let shortcut = |id: &str| keymap.bindings_for(id).next().map(|b| b.keys().text());
        let dynamic = |id: &str| match id {
            "app.language" => Language::ALL
                .iter()
                .map(|l| {
                    (
                        l.native_name().to_owned(),
                        format!("{SET_LANGUAGE}{}", l.code()),
                    )
                })
                .collect(),
            _ => Vec::new(),
        };
        let current = |id: &str| {
            (id == "app.language").then(|| kit_i18n::language().native_name().to_owned())
        };
        let mut commands = Commands {
            registry: &self.registry,
            state: &state,
            shortcut: &shortcut,
            queue: &mut self.queue,
            dynamic: &dynamic,
            current: &current,
        };
        let menu_bar = !self.burger_only && self.settings.menu_bar && !self.ribbon;
        // Without a menu bar and a ribbon the burger menu is the only way, so it is there then.
        let burger = self.burger_only || self.settings.burger_menu || !(menu_bar || self.ribbon);
        let burger = (burger && !self.app.places_burger_menu()).then_some(self.burger.as_slice());
        if custom {
            let bar = TitleBar {
                title,
                menus: &self.menus,
                show_menu: menu_bar,
                burger,
                logo: None,
                colors: Some(title_colors(&palette)),
            };
            if bar.show_panel(ui, &mut commands).close_requested {
                commands.queue.push("app.quit");
            }
        } else if menu_bar || burger.is_some() {
            // The window manager draws the title bar; the menus get a bar of their own.
            egui::Panel::top("kit_menu_bar").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(entries) = burger {
                        kit_shell::burger_menu(ui, &mut commands, entries);
                    }
                    if menu_bar {
                        kit_shell::menubar::menu_bar(ui, &self.menus, &mut commands);
                    }
                });
            });
        }

        // What an open menu leaves free starts below the menu bar.
        let shield_top = if menu_bar {
            ui.available_rect_before_wrap().min.y
        } else {
            ctx.content_rect().min.y
        };

        if self.ribbon {
            let bar = RibbonBar {
                ribbon: &self.ribbon_def,
                colors: ribbon_colors(&palette),
            };
            let (icons, app) = (&mut self.icons, &self.app);
            let mut lookup = |id: &str| {
                app.command_icon(id)
                    .or_else(|| command_icon(id))
                    .and_then(|name| icons.texture(&ctx, name, 24.0))
            };
            bar.show_panel(ui, &mut self.ribbon_state, &mut commands, &mut lookup);
        }

        // A bar of the application spans the window too, so it comes before the side panels.
        if self.app.has_top_bar() {
            let mut cx = Context {
                queue: &mut self.queue,
                message: &mut self.message,
                user: &self.user,
                requests: &mut self.requests,
                folder: self.folder.as_deref(),
                keymap: self.keymap,
                registry: &self.registry,
                burger: &self.burger,
            };
            egui::Panel::top("kit_app_top")
                .frame(egui::Frame::NONE)
                .show_separator_line(false)
                .show(ui, |ui| self.app.top_ui(ui, &mut cx));
        }

        // The status bar spans the whole window width, so it comes before the side panels.
        if self.status_visible {
            let items = self.status_items();
            let bar = StatusBar {
                items: &items,
                colors: status_colors(&palette),
            };
            if let Some(command) = bar.show_panel(ui).clicked {
                self.queue.push(command);
            }
        }

        let views = self.views();
        let icons = &mut self.icons;
        let top: Vec<ActivityItem> = views
            .iter()
            .map(|view| {
                let mut item = ActivityItem::view(view.id, t(&format!("view.{}", view.id)));
                item.icon = icons.texture(&ctx, view.icon, 24.0);
                item
            })
            .collect();
        let mut gear = ActivityItem::command(
            "settings",
            "app.settings",
            self.command_hint("app.settings"),
        );
        gear.icon = self.icons.texture(&ctx, "activity.settings", 24.0);
        let bottom = [gear];
        let active = self.primary.shown_view().map(str::to_owned);
        let activity = ActivityBar {
            top: &top,
            bottom: &bottom,
            active: active.as_deref(),
            side: self.bar_side,
            colors: activity_colors(&palette),
        };
        let keymap = self.keymap;
        let (registry, burger) = (&self.registry, self.burger.as_slice());
        let (app, modules, folder, queue, message, user, requests) = (
            &mut self.app,
            &mut self.modules,
            self.folder.as_deref(),
            &mut self.queue,
            &mut self.message,
            &self.user,
            &mut self.requests,
        );
        let output = show_primary(ui, &mut self.primary, &activity, |ui, view| {
            let mut cx = Context {
                queue,
                message,
                user,
                requests,
                folder,
                keymap,
                registry,
                burger,
            };
            match modules
                .iter_mut()
                .find(|m| m.views().iter().any(|v| v.id == view))
            {
                Some(module) => module.view_ui(view, ui, &mut cx),
                None => app.view_ui(view, ui, &mut cx),
            }
        });
        match output.event {
            Some(ActivityEvent::Move(side)) => {
                self.set_setting("window.activityBarPosition", side.id().into());
            }
            Some(ActivityEvent::Command(id)) => self.queue.push(id),
            _ => {}
        }

        let mut panels = Panels {
            identity: self.identity,
            app: &mut self.app,
            modules: &mut self.modules,
            cx: Context {
                queue: &mut self.queue,
                message: &mut self.message,
                user: &self.user,
                requests: &mut self.requests,
                folder: self.folder.as_deref(),
                keymap,
                registry: &self.registry,
                burger: &self.burger,
            },
        };
        self.dock
            .show(ui, &mut self.layout, &mut panels, &dock_colors(&palette));
        self.discard_closed_module_tabs();
        self.show_overlays(&ctx);
        self.show_dialog(&ctx);
        crate::shield::popup_shield(&ctx, shield_top);
        self.apply_requests();
        self.run_commands(&ctx);
    }
}

/// The panels of a new window: the welcome page in the center plus the application's panels.
pub(crate) fn default_layout(app: &dyn Application) -> DockLayout {
    let mut layout = DockLayout::new();
    layout
        .add_panel(
            PanelId::new(WELCOME_PANEL),
            DOCUMENT,
            Container::Center,
            None,
        )
        .expect("the welcome page fits the center");
    for spec in app.panels() {
        layout
            .add_panel(PanelId::new(spec.id), spec.kind, spec.container, None)
            .expect("the panels of the application fit their containers");
    }
    layout
}

/// Whether there is a panel below, shown or hidden. Without one there is nothing to switch on
/// and off there.
fn has_bottom_panel(layout: &DockLayout) -> bool {
    !layout.tools_of(Container::Bottom).is_empty()
}

/// The icon of a command of the kit in the ribbon; commands without one show text only.
fn command_icon(id: &str) -> Option<&'static str> {
    Some(match id {
        "app.new" => "file.new",
        "app.open" => "file.open",
        "app.save" => "file.save",
        "app.undo" => "edit.undo",
        "app.redo" => "edit.redo",
        "app.showWelcome" => "panel.welcome",
        "app.showShortcuts" => "help.shortcuts",
        "app.about" => "help.about",
        "app.settings" => "activity.settings",
        "app.quit" => "app.quit",
        "app.toggleSidebar" => "view.sidebar",
        "app.toggleBottomPanel" => "status.bottom",
        "app.language" => "status.language",
        "app.switchTheme" => "view.theme",
        _ => return None,
    })
}

/// Draws the panels of the dock.
struct Panels<'a, A: Application> {
    identity: Identity,
    app: &'a mut A,
    modules: &'a mut Vec<Box<dyn Module>>,
    cx: Context<'a>,
}

impl<A: Application> PanelHost for Panels<'_, A> {
    fn title(&self, id: &PanelId) -> String {
        if let Some(module) = self.modules.iter().find(|m| m.owns(id)) {
            return module.panel_title(id);
        }
        let title = self
            .app
            .panel_title(id)
            .unwrap_or_else(|| t(&format!("panel.{}", id.0)).to_owned());
        if self.app.unsaved().contains(id) {
            tf("tab.unsaved", &[("title", &title)])
        } else {
            title
        }
    }

    fn ui(&mut self, id: &PanelId, ui: &mut egui::Ui) {
        if let Some(module) = self.modules.iter_mut().find(|m| m.owns(id)) {
            module.panel_ui(id, ui, &mut self.cx);
            return;
        }
        if id.0 != WELCOME_PANEL {
            self.app.panel_ui(id, ui, &mut self.cx);
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    ui.label(egui::RichText::new(self.identity.name).size(36.0).strong());
                    ui.weak(tf("welcome.version", &[("version", self.identity.version)]));
                    ui.add_space(20.0);
                    for command in ["app.settings", "app.showShortcuts"] {
                        if ui.link(t(&format!("command.{command}"))).clicked() {
                            self.cx.command(command);
                        }
                    }
                    ui.add_space(20.0);
                    self.app.welcome_ui(ui, &mut self.cx);
                });
            });
    }

    fn owns_center(&self) -> bool {
        self.app.owns_center()
    }

    fn center_ui(&mut self, ui: &mut egui::Ui) {
        self.app.center_ui(ui, &mut self.cx);
    }

    fn request_close(&mut self, id: &PanelId) -> bool {
        if self.app.unsaved().contains(id) {
            // The kit asks first and closes the tab after the answer.
            self.cx.close(id.0.clone());
            return false;
        }
        id.0 == WELCOME_PANEL
            || self.modules.iter().any(|m| m.owns(id))
            || self.app.request_close(id)
    }
}

impl<A: Application> eframe::App for KitApp<A> {
    fn on_exit(&mut self) {
        self.save_session();
        self.app.exit();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}
