use eframe::egui;

use crate::frame::{WELCOME_PANEL, default_layout};
use crate::{
    Answer, Application, Catalogs, CommandDef, Container, Context, Identity, KitApp, PanelId,
    PanelKind, PanelSpec, Paths, View, testing,
};

const IDENTITY: Identity = Identity {
    id: "kit-test",
    name: "Kit Test",
    version: "1.2.3",
};

const CATALOGS: Catalogs = Catalogs {
    en: r#"{ "command.test.run": "Run", "category.test": "Test", "view.list": "List", "panel.log": "Log" }"#,
    de: r#"{ "command.test.run": "Ausführen", "category.test": "Test", "view.list": "Liste", "panel.log": "Protokoll" }"#,
};

#[derive(Default)]
struct Sample {
    runs: usize,
    keep: bool,
    unsaved: Vec<PanelId>,
    saved: Vec<PanelId>,
    save_fails: bool,
}

impl Application for Sample {
    fn catalogs(&self) -> Catalogs {
        CATALOGS
    }

    fn commands(&self) -> &'static [CommandDef] {
        const COMMANDS: &[CommandDef] = &[CommandDef::new("test.run", "test")];
        COMMANDS
    }

    fn views(&self) -> &'static [View] {
        &[View {
            id: "list",
            icon: "activity.files",
        }]
    }

    fn panels(&self) -> &'static [PanelSpec] {
        &[PanelSpec {
            id: "log",
            kind: PanelKind::Tool,
            container: Container::Bottom,
        }]
    }

    fn unsaved(&self) -> Vec<PanelId> {
        self.unsaved.clone()
    }

    fn save(&mut self, id: &PanelId, _cx: &mut Context<'_>) -> bool {
        if self.save_fails {
            return false;
        }
        self.saved.push(id.clone());
        self.unsaved.retain(|u| u != id);
        true
    }

    fn discard(&mut self, id: &PanelId, _cx: &mut Context<'_>) {
        self.unsaved.retain(|u| u != id);
    }

    fn request_close(&mut self, _panel: &PanelId) -> bool {
        !self.keep
    }

    fn run(&mut self, command: &str, cx: &mut Context<'_>) -> bool {
        if command != "test.run" {
            return false;
        }
        self.runs += 1;
        cx.message("ran");
        cx.open_document("doc");
        true
    }
}

fn kit(paths: Paths) -> (KitApp<Sample>, egui::Context) {
    (
        KitApp::new(IDENTITY, Sample::default(), paths),
        egui::Context::default(),
    )
}

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("kit-app-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_catalogs_of_the_frame_are_complete_and_drawable() {
    let problems = testing::catalog_problems(Catalogs {
        en: crate::EN,
        // The German catalog also translates the settings, which are English in the schema.
        de: crate::DE,
    });
    let unexpected: Vec<_> = problems
        .iter()
        .filter(|p| !p.starts_with("\"setting."))
        .collect();
    assert!(unexpected.is_empty(), "{unexpected:?}");
}

#[test]
fn a_new_window_has_the_welcome_page_and_the_panels_of_the_application() {
    let layout = default_layout(&Sample::default());
    assert_eq!(layout.validate(), Ok(()));
    for (id, container) in [
        (WELCOME_PANEL, Container::Center),
        ("log", Container::Bottom),
    ] {
        assert_eq!(layout.find_panel(&PanelId::new(id)).unwrap().0, container);
    }
}

#[test]
fn frames_are_drawn_with_menu_ribbon_and_every_dialog() {
    let (mut app, ctx) = kit(Paths::default());
    testing::frame(&mut app, &ctx);
    app.execute("app.toggleRibbon", &ctx);
    for dialog in ["app.settings", "app.showShortcuts", "app.about"] {
        app.execute(dialog, &ctx);
        testing::frame(&mut app, &ctx);
        testing::frame(&mut app, &ctx);
        assert!(app.dialog.is_some(), "{dialog}");
        app.dialog = None;
    }
}

#[test]
fn the_commands_of_the_application_run_and_can_ask_the_kit_for_things() {
    let (mut app, ctx) = kit(Paths::default());
    app.execute("test.run", &ctx);
    assert_eq!(app.application().runs, 1);
    assert_eq!(app.message(), Some("ran"));
    assert!(app.layout().find_panel(&PanelId::new("doc")).is_some());
}

#[test]
fn the_application_can_keep_a_tab_open() {
    let (mut app, ctx) = kit(Paths::default());
    app.execute("test.run", &ctx);
    app.app.keep = true;
    app.execute("app.closeTab", &ctx);
    assert!(app.layout().find_panel(&PanelId::new("doc")).is_some());
    app.app.keep = false;
    app.execute("app.closeTab", &ctx);
    assert!(app.layout().find_panel(&PanelId::new("doc")).is_none());
}

#[test]
fn commands_nobody_carries_out_stay_disabled() {
    let (mut app, ctx) = kit(Paths::default());
    app.execute("app.save", &ctx);
    assert_eq!(app.message(), None);
}

#[test]
fn a_changed_setting_applies_and_lands_in_the_user_file() {
    let dir = temp("settings");
    let (mut app, ctx) = kit(Paths {
        config: Some(dir.clone()),
        data: None,
    });
    app.execute("app.toggleRibbon", &ctx);
    assert!(app.ribbon);
    let text = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    assert!(text.contains("\"window.navigation\": \"ribbon\""), "{text}");
    let (again, _) = kit(Paths {
        config: Some(dir.clone()),
        data: None,
    });
    assert!(again.ribbon);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn without_a_user_file_a_change_still_applies_for_the_run() {
    let (mut app, _) = kit(Paths::default());
    app.set_setting("window.statusBar", false.into());
    app.set_setting("window.activityBarPosition", "right".into());
    assert!(!app.status_visible);
    assert_eq!(app.settings.activity_bar_position, "right");
    assert!(!app.settings.status_bar, "the earlier change is kept");
    app.set_setting("window.activityBarPosition", "middle".into());
    assert_eq!(app.settings.activity_bar_position, "right");
}

#[test]
fn the_arrangement_comes_back_after_a_restart() {
    let dir = temp("session");
    let paths = Paths {
        config: None,
        data: Some(dir.clone()),
    };
    let (mut first, ctx) = kit(paths.clone());
    first.execute("app.toggleSidebar", &ctx);
    first.execute("app.toggleStatusBar", &ctx);
    first.execute("test.run", &ctx);
    first.save_session();
    let (second, _) = kit(paths);
    assert!(!second.primary.sidebar_visible && !second.status_visible);
    assert_eq!(second.layout, first.layout);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn every_status_item_has_a_text_and_a_known_command() {
    let (app, _) = kit(Paths::default());
    let items = app.status_items();
    for side in [crate::StatusSide::Left, crate::StatusSide::Right] {
        for item in items.side(side) {
            assert!(!item.text.is_empty(), "{}", item.id);
            if let Some(command) = &item.command {
                assert!(app.registry.contains(command), "{command}");
            }
        }
    }
}

#[test]
fn file_tabs_follow_renaming_and_deleting() {
    use crate::{FileChange, file_tab};
    use std::path::{Path, PathBuf};

    let mut app = KitApp::new(IDENTITY, Sample::default(), Paths::default());
    for path in ["/r/dir/a", "/r/dir/b", "/r/directory"] {
        app.open_document(PanelId::new(file_tab(Path::new(path))));
    }
    let has = |app: &KitApp<Sample>, path: &str| {
        let id = PanelId::new(file_tab(Path::new(path)));
        app.layout().find_panel(&id).is_some()
    };
    app.report(FileChange::Renamed {
        from: PathBuf::from("/r/dir"),
        to: PathBuf::from("/r/new"),
    });
    assert!(has(&app, "/r/new/a") && has(&app, "/r/new/b") && has(&app, "/r/directory"));
    app.report(FileChange::Removed(PathBuf::from("/r/new/a")));
    assert!(!has(&app, "/r/new/a") && has(&app, "/r/new/b"));
}

/// A window with two document tabs, the first of them with unsaved changes.
fn with_unsaved() -> (KitApp<Sample>, egui::Context, PanelId) {
    let (mut app, ctx) = kit(Paths::default());
    let a = PanelId::new("a");
    app.open_document(a.clone());
    app.open_document(PanelId::new("b"));
    app.app.unsaved.push(a.clone());
    testing::frame(&mut app, &ctx);
    (app, ctx, a)
}

#[test]
fn closing_an_unsaved_tab_asks_and_cancel_keeps_it() {
    let (mut app, ctx, a) = with_unsaved();
    app.execute("app.closeAllTabs", &ctx);
    assert_eq!(app.asks_about_unsaved(), Some(std::slice::from_ref(&a)));
    assert!(app.layout().find_panel(&a).is_some());
    assert!(app.layout().find_panel(&PanelId::new("b")).is_none());
    testing::frame(&mut app, &ctx);
    app.answer_unsaved(Answer::Cancel, &ctx);
    assert!(app.layout().find_panel(&a).is_some());
    assert_eq!(app.application().unsaved, [a]);
}

#[test]
fn saving_or_discarding_closes_the_tab_but_a_failed_save_does_not() {
    for (answer, fails, closed) in [
        (Answer::Save, false, true),
        (Answer::Save, true, false),
        (Answer::Discard, true, true),
    ] {
        let (mut app, ctx, a) = with_unsaved();
        app.app.save_fails = fails;
        app.execute("app.closeAllTabs", &ctx);
        app.answer_unsaved(answer, &ctx);
        assert_eq!(app.layout().find_panel(&a).is_none(), closed, "{answer:?}");
        assert_eq!(app.asks_about_unsaved(), None);
    }
}

#[test]
fn the_window_stays_open_until_unsaved_changes_are_dealt_with() {
    let (mut app, ctx, a) = with_unsaved();
    assert!(!testing::close_window(&mut app, &ctx));
    assert_eq!(app.asks_about_unsaved(), Some(std::slice::from_ref(&a)));
    app.answer_unsaved(Answer::Cancel, &ctx);
    assert!(!testing::close_window(&mut app, &ctx), "asks again");
    app.answer_unsaved(Answer::Save, &ctx);
    assert_eq!(app.application().saved, std::slice::from_ref(&a));
    assert!(testing::close_window(&mut app, &ctx));
    // The tab stays for the next start.
    assert!(app.layout().find_panel(&a).is_some());
}

#[test]
fn a_window_without_changes_closes_at_once() {
    let (mut app, ctx) = kit(Paths::default());
    assert!(testing::close_window(&mut app, &ctx));
    assert_eq!(app.asks_about_unsaved(), None);
}

#[test]
fn the_tab_of_a_deleted_file_stays_while_it_is_unsaved() {
    use crate::{FileChange, file_tab};
    use std::path::{Path, PathBuf};

    let (mut app, _ctx) = kit(Paths::default());
    let tab = PanelId::new(file_tab(Path::new("/r/a")));
    app.open_document(tab.clone());
    app.app.unsaved.push(tab.clone());
    app.report(FileChange::Removed(PathBuf::from("/r")));
    assert!(app.layout().find_panel(&tab).is_some());
}

#[derive(Default)]
struct Hooked {
    ticks: usize,
    overlays: usize,
    exited: bool,
    restored: Option<serde_json::Value>,
    state: Option<serde_json::Value>,
}

impl Application for Hooked {
    fn catalogs(&self) -> Catalogs {
        CATALOGS
    }

    fn tick(&mut self, _ctx: &egui::Context, cx: &mut Context<'_>) {
        self.ticks += 1;
        cx.message("ticked");
    }

    fn overlay(&mut self, _ctx: &egui::Context, _cx: &mut Context<'_>) {
        self.overlays += 1;
    }

    fn key_context(&self) -> &'static [&'static str] {
        &["fileViewFocus"]
    }

    fn save_state(&self) -> Option<serde_json::Value> {
        self.state.clone()
    }

    fn restore_state(&mut self, state: &serde_json::Value) {
        self.restored = Some(state.clone());
    }

    fn exit(&mut self) {
        self.exited = true;
    }

    fn icons(&self) -> &'static [(&'static str, &'static str)] {
        &[(
            "hooked.icon",
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16"/></svg>"#,
        )]
    }
}

const BINDINGS: &str =
    r#"[{ "key": "ctrl+shift+9", "command": "app.about", "when": "fileViewFocus" }]"#;

#[test]
fn the_application_is_called_every_frame_and_when_the_window_closes() {
    use eframe::App as _;
    let mut kit = KitApp::new(IDENTITY, Hooked::default(), Paths::default());
    let ctx = egui::Context::default();
    testing::frame(&mut kit, &ctx);
    testing::frame(&mut kit, &ctx);
    assert_eq!(kit.application().ticks, 2);
    assert_eq!(kit.application().overlays, 2);
    assert_eq!(kit.message(), Some("ticked"));
    assert!(!kit.application().exited);
    kit.on_exit();
    assert!(kit.application().exited);
    // The icons of the application are there.
    assert!(kit_icons::IconManager::new().has("hooked.icon"));
}

#[test]
fn the_state_of_the_application_survives_a_restart() {
    let dir = temp("app-state");
    let paths = || Paths {
        config: None,
        data: Some(dir.clone()),
    };
    let mut first = KitApp::new(IDENTITY, Hooked::default(), paths());
    assert!(first.application().restored.is_none());
    first.application_mut().state = Some(serde_json::json!({ "tabs": [1, 2, 3] }));
    first.save_session();
    let second = KitApp::new(IDENTITY, Hooked::default(), paths());
    assert_eq!(
        second.application().restored,
        Some(serde_json::json!({ "tabs": [1, 2, 3] }))
    );
}

#[test]
fn a_key_context_of_the_application_enables_its_bindings() {
    struct Keys(bool);
    impl Application for Keys {
        fn catalogs(&self) -> Catalogs {
            CATALOGS
        }
        fn keybindings(&self) -> Option<&'static str> {
            Some(BINDINGS)
        }
        fn key_context(&self) -> &'static [&'static str] {
            if self.0 { &["fileViewFocus"] } else { &[] }
        }
    }
    let press = || {
        vec![egui::Event::Key {
            key: egui::Key::Num9,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                ctrl: true,
                shift: true,
                command: true,
                ..Default::default()
            },
        }]
    };
    for (has_context, shows_about) in [(false, false), (true, true)] {
        let mut kit = KitApp::new(IDENTITY, Keys(has_context), Paths::default());
        let ctx = egui::Context::default();
        testing::frame_with(&mut kit, &ctx, press());
        assert_eq!(kit.dialog.is_some(), shows_about, "context: {has_context}");
    }
}

#[test]
fn resetting_the_settings_restores_the_defaults_and_keeps_the_old_file() {
    let dir = temp("reset");
    let (mut app, ctx) = kit(Paths {
        config: Some(dir.clone()),
        data: None,
    });
    app.execute("app.toggleRibbon", &ctx);
    app.set_setting("window.statusBar", false.into());
    assert!(app.ribbon && !app.status_visible);
    app.requests.push(crate::context::Request::ResetSettings);
    app.apply_requests();
    assert!(!app.ribbon && app.status_visible, "the window follows");
    let now = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    assert!(!now.contains("\"window.navigation\": \"ribbon\""), "{now}");
    let old = std::fs::read_to_string(dir.join("settings.json.bak")).unwrap();
    assert!(old.contains("\"window.navigation\": \"ribbon\""), "{old}");
    let _ = std::fs::remove_dir_all(dir);
}

#[derive(Default)]
struct WithPages {
    drawn: std::rc::Rc<std::cell::Cell<(u32, u32)>>,
}

impl Application for WithPages {
    fn catalogs(&self) -> Catalogs {
        CATALOGS
    }

    fn settings_pages(&self) -> &'static [&'static str] {
        &["tools"]
    }

    fn settings_page_ui(&mut self, page: &str, ui: &mut egui::Ui, _cx: &mut Context<'_>) {
        assert_eq!(page, "tools");
        ui.label("tools page");
        let (p, a) = self.drawn.get();
        self.drawn.set((p + 1, a));
    }

    fn about_ui(&mut self, ui: &mut egui::Ui, _cx: &mut Context<'_>) {
        ui.label("about text");
        let (p, a) = self.drawn.get();
        self.drawn.set((p, a + 1));
    }
}

#[test]
fn the_application_can_add_a_page_to_the_settings_and_a_text_to_about() {
    let drawn = std::rc::Rc::new(std::cell::Cell::new((0, 0)));
    let app = WithPages {
        drawn: drawn.clone(),
    };
    let mut kit = KitApp::new(IDENTITY, app, Paths::default());
    let ctx = egui::Context::default();
    kit.execute("app.about", &ctx);
    testing::frame(&mut kit, &ctx);
    assert_eq!(drawn.get(), (0, 1));
    kit.execute("app.settings", &ctx);
    testing::frame(&mut kit, &ctx);
    assert_eq!(drawn.get().0, 0, "the page is drawn once it is chosen");
    if let Some(crate::dialog_host::Dialog::Settings(state)) = &mut kit.dialog {
        state.group = Some("tools");
    }
    testing::frame(&mut kit, &ctx);
    assert_eq!(drawn.get().0, 1);
}

#[test]
fn the_size_of_the_settings_dialog_is_kept_in_the_session() {
    let (mut app, _) = kit(Paths::default());
    assert_eq!(app.snapshot().ui.settings_size, None);
    app.settings_size = Some(egui::vec2(900.0, 700.0));
    let saved = app.snapshot().ui;
    assert_eq!(saved.settings_size, Some((900.0, 700.0)));
    let (mut next, _) = kit(Paths::default());
    next.restore_ui(&saved);
    assert_eq!(next.settings_size, Some(egui::vec2(900.0, 700.0)));
}

#[test]
fn a_change_in_the_settings_waits_for_ok_or_apply() {
    use crate::settings_dialog::{SettingsAnswer, SettingsState};
    let (mut app, _) = kit(Paths::default());
    let mut state = SettingsState::default();
    state.pending.insert("window.statusBar", false.into());
    assert!(!app.answer_settings(SettingsAnswer::Cancel, &mut state));
    assert!(app.status_visible, "cancel changes nothing");
    assert!(app.answer_settings(SettingsAnswer::Apply, &mut state));
    assert!(!app.status_visible);
    assert!(state.pending.is_empty());
    state.pending.insert("window.statusBar", true.into());
    assert!(!app.answer_settings(SettingsAnswer::Ok, &mut state));
    assert!(app.status_visible);
}

#[test]
fn settings_are_grouped_as_asked_and_nothing_is_left_out() {
    use crate::settings_dialog::{SettingsGroup, SettingsTab, arrange, search};
    const GROUPS: &[SettingsGroup] = &[SettingsGroup {
        id: "mine",
        icon: "activity.settings",
        tabs: &[
            SettingsTab {
                id: "first",
                items: &["window.language", "tools"],
                titled: false,
            },
            SettingsTab {
                id: "second",
                items: &["Window"],
                titled: false,
            },
        ],
    }];
    let (_app, _) = kit(Paths::default());
    let all = kit_settings::schema();
    let groups = arrange(GROUPS, &all, &["tools", "other"]);
    assert_eq!(groups[0].id, "mine");
    let first: Vec<&str> = groups[0].tabs[0].items.iter().map(|i| i.name()).collect();
    assert_eq!(first, ["window.language", "tools"]);
    let second: Vec<&str> = groups[0].tabs[1].items.iter().map(|i| i.name()).collect();
    assert!(second.contains(&"window.statusBar"));
    assert!(
        !second.contains(&"window.language"),
        "named by key elsewhere"
    );
    let mut shown: Vec<&str> = groups
        .iter()
        .flat_map(|g| &g.tabs)
        .flat_map(|t| &t.items)
        .map(|i| i.name())
        .collect();
    let mut expected: Vec<&str> = all
        .iter()
        .map(|d| d.key)
        .chain(["tools", "other"])
        .collect();
    shown.sort_unstable();
    expected.sort_unstable();
    assert_eq!(shown, expected, "every setting and page exactly once");

    let found = search(arrange(GROUPS, &all, &[]), "STATUSBAR.no-such", |_| &[]);
    assert!(found.is_empty());
    let title = lookup_status_bar();
    let found = search(arrange(GROUPS, &all, &[]), &title, |_| &[]);
    let names: Vec<&str> = found
        .iter()
        .flat_map(|g| &g.tabs)
        .flat_map(|t| &t.items)
        .map(|i| i.name())
        .collect();
    assert!(names.contains(&"window.statusBar"), "{names:?}");
    assert!(!names.contains(&"window.language"), "{names:?}");
}

/// The title of the setting for the status bar in the language of the run.
fn lookup_status_bar() -> String {
    kit_i18n::lookup(kit_i18n::language(), "setting.window.statusBar")
        .unwrap_or("Show status bar")
        .to_owned()
}

/// An application that does without the activity bar.
#[derive(Default)]
struct NoBar;

impl Application for NoBar {
    fn catalogs(&self) -> crate::Catalogs {
        crate::Catalogs { en: "{}", de: "{}" }
    }

    fn activity_bar(&self) -> bool {
        false
    }

    fn views(&self) -> &'static [crate::View] {
        &[crate::View {
            id: "files",
            icon: "activity.files",
        }]
    }
}

#[test]
fn without_a_panel_below_there_is_no_button_and_no_command_for_it() {
    let ctx = egui::Context::default();
    let mut kit = KitApp::new(IDENTITY, NoBar, Paths::default());
    assert!(kit.status_items().get("bottom").is_none());
    let visible = kit.layout.is_visible(kit_layout::Container::Bottom);
    kit.execute("app.toggleBottomPanel", &ctx);
    ctx.run_ui(egui::RawInput::default(), |ui| kit.frame(ui))
        .textures_delta
        .clear();
    assert_eq!(
        kit.layout.is_visible(kit_layout::Container::Bottom),
        visible
    );
}

#[test]
fn an_application_can_do_without_the_activity_bar() {
    let mut kit = KitApp::new(IDENTITY, NoBar, Paths::default());
    let ctx = egui::Context::default();
    kit.restore_ui(&kit_session::UiSession {
        bar_visible: Some(true),
        ..Default::default()
    });
    assert!(!kit.primary.bar_visible, "not even from a saved session");
    assert_eq!(kit.primary.shown_view(), Some("files"));
    kit.execute("app.toggleActivityBar", &ctx);
    ctx.run_ui(egui::RawInput::default(), |ui| kit.frame(ui))
        .textures_delta
        .clear();
    assert!(!kit.primary.bar_visible);
}
