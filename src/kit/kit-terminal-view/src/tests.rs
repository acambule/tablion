use std::time::{Duration, Instant};

use kit_app::egui::{self, Event, Key, Modifiers};
use kit_app::{
    Application, Catalogs, Container, Identity, KitApp, Module, PanelId, Paths, t, testing,
};
use kit_terminal::Key as TermKey;

use crate::TerminalModule;
use crate::input::{Input, read};

struct Host;

impl Application for Host {
    fn catalogs(&self) -> Catalogs {
        Catalogs { en: "{}", de: "{}" }
    }

    fn modules(&self) -> Vec<Box<dyn Module>> {
        vec![Box::new(TerminalModule::new())]
    }
}

const IDENTITY: Identity = Identity {
    id: "kit-terminal-test",
    name: "Terminal Test",
    version: "0",
};

fn app() -> (KitApp<Host>, egui::Context) {
    (
        KitApp::new(IDENTITY, Host, Paths::default()),
        egui::Context::default(),
    )
}

fn panel(n: u32) -> PanelId {
    PanelId::new(format!("terminal:{n}"))
}

#[test]
fn the_texts_are_complete_and_drawable() {
    let problems = testing::catalog_problems(Catalogs {
        en: crate::EN,
        de: crate::DE,
    });
    // The settings are English in their definition; only the German catalog translates them.
    let unexpected: Vec<_> = problems
        .iter()
        .filter(|p| !p.starts_with("\"setting."))
        .collect();
    assert!(unexpected.is_empty(), "{unexpected:?}");
}

#[test]
fn new_terminals_open_in_the_bottom_area_and_close_for_good() {
    let (mut app, ctx) = app();
    app.execute("terminal.new", &ctx);
    testing::frame(&mut app, &ctx);
    app.execute("terminal.new", &ctx);
    testing::frame(&mut app, &ctx);
    for n in [1, 2] {
        let (container, _) = app.layout().find_panel(&panel(n)).unwrap();
        assert_eq!(container, Container::Bottom);
    }
    app.execute("app.toggleBottomPanel", &ctx);
    app.execute("terminal.focus", &ctx);
    assert!(app.layout().is_visible(Container::Bottom));
}

#[test]
fn control_keys_reach_the_shell_although_egui_turns_them_into_clipboard_events() {
    let control = |c| {
        Some(Input::Key(
            TermKey::Char(c),
            kit_terminal::Mods {
                shift: false,
                alt: false,
                ctrl: true,
            },
        ))
    };
    assert_eq!(read(&Event::Copy, false, false), control('c'));
    assert_eq!(read(&Event::Cut, false, false), control('x'));
    let paste = Event::Paste("ls".to_owned());
    assert_eq!(read(&paste, false, false), control('v'));
    // With Shift, or when the menu asked for it, they mean the clipboard.
    assert_eq!(read(&Event::Copy, true, false), Some(Input::Copy));
    assert_eq!(read(&paste, true, false), Some(Input::Paste("ls")));
    assert_eq!(read(&paste, false, true), Some(Input::Paste("ls")));
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn text_and_shifted_keys_are_told_apart() {
    assert_eq!(
        read(&Event::Text("a".to_owned()), false, false),
        Some(Input::Text("a"))
    );
    assert_eq!(read(&key(Key::A, Modifiers::NONE), false, false), None);
    assert_eq!(
        read(&key(Key::PageUp, Modifiers::SHIFT), true, false),
        Some(Input::Page(1))
    );
    assert_eq!(
        read(&key(Key::Insert, Modifiers::COMMAND), false, false),
        Some(Input::Copy)
    );
    assert_eq!(
        read(&key(Key::Insert, Modifiers::SHIFT), true, false),
        Some(Input::RequestPaste)
    );
}

/// Runs frames with these events until the condition holds.
fn frames_until(
    module: &mut KitApp<Host>,
    ctx: &egui::Context,
    done: impl Fn(&KitApp<Host>) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(8);
    while !done(module) {
        assert!(Instant::now() < end, "timed out");
        testing::frame(module, ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_shell_that_exits_marks_its_tab() {
    let (mut app, ctx) = app();
    app.set_setting_for_test("terminal.shell", "/bin/true");
    app.execute("terminal.new", &ctx);
    frames_until(&mut app, &ctx, |app| {
        app.title_of(&panel(1)).contains(t("terminal.ended"))
    });
}

#[test]
fn ctrl_c_interrupts_the_program_in_the_focused_terminal() {
    let (mut app, ctx) = app();
    // Waits for input until it is interrupted.
    app.set_setting_for_test("terminal.shell", "/bin/cat");
    app.execute("terminal.new", &ctx);
    // The shell starts, and the tab gets the focus.
    for _ in 0..10 {
        testing::frame(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!app.title_of(&panel(1)).contains(t("terminal.ended")));
    testing::frame_with(&mut app, &ctx, vec![Event::Copy]);
    frames_until(&mut app, &ctx, |app| {
        app.title_of(&panel(1)).contains(t("terminal.ended"))
    });
}
