use egui::{
    Context as EguiContext, Event, Key, Modifiers, PointerButton, RawInput, ViewportCommand, pos2,
};
use kit_keymap::{Chord, Keymap};
use kit_layout::{Container, DockLayout, PanelId, PanelKind};

use super::keys::{KeyDispatcher, KeyEvent, key_context};

const KEYS: &str = r#"[
    { "key": "ctrl+s", "command": "app.save" },
    { "key": "ctrl+k ctrl+s", "command": "app.showShortcuts" },
    { "key": "ctrl+k", "command": "app.never" },
    { "key": "ctrl+z", "command": "app.undo", "when": "!textInputFocus" },
    { "key": "ctrl+shift+f", "command": "app.find", "when": "panelFocus" },
    { "key": "ctrl+c", "command": "app.copyThing" },
    { "key": "f11", "command": "app.toggleFullscreen" }
]"#;

fn keymap() -> Keymap {
    Keymap::parse_defaults(KEYS).unwrap()
}

fn chord(text: &str) -> Chord {
    Chord::parse(text).unwrap()
}

fn plain() -> kit_keymap::Context {
    kit_keymap::Context::new()
}

fn command(text: &str) -> Option<KeyEvent> {
    Some(KeyEvent::Command(text.to_owned()))
}

#[test]
fn a_single_stroke_runs_its_command_and_an_unknown_one_is_not_used() {
    let (map, mut d) = (keymap(), KeyDispatcher::default());
    assert_eq!(d.step(&map, &plain(), chord("ctrl+s")), command("app.save"));
    assert_eq!(
        d.step(&map, &plain(), chord("f11")),
        command("app.toggleFullscreen")
    );
    assert_eq!(d.step(&map, &plain(), chord("ctrl+q")), None);
    assert_eq!(d.pending(), None);
}

#[test]
fn a_sequence_waits_for_the_second_stroke_and_then_runs() {
    let (map, mut d) = (keymap(), KeyDispatcher::default());
    // Ctrl+K is bound alone too, but the sequence wins.
    assert_eq!(
        d.step(&map, &plain(), chord("ctrl+k")),
        Some(KeyEvent::Pending(chord("ctrl+k")))
    );
    assert_eq!(d.pending(), Some(chord("ctrl+k")));
    assert_eq!(
        d.step(&map, &plain(), chord("ctrl+s")),
        command("app.showShortcuts")
    );
    assert_eq!(d.pending(), None);
}

#[test]
fn a_wrong_second_stroke_is_reported_and_ends_the_sequence() {
    let (map, mut d) = (keymap(), KeyDispatcher::default());
    d.step(&map, &plain(), chord("ctrl+k"));
    assert_eq!(
        d.step(&map, &plain(), chord("ctrl+x")),
        Some(KeyEvent::Unbound {
            first: chord("ctrl+k"),
            second: chord("ctrl+x")
        })
    );
    assert_eq!(d.pending(), None);
    // The next stroke is judged on its own again.
    assert_eq!(d.step(&map, &plain(), chord("ctrl+s")), command("app.save"));
}

#[test]
fn escape_cancels_a_sequence_but_is_free_otherwise() {
    let (map, mut d) = (keymap(), KeyDispatcher::default());
    assert_eq!(d.step(&map, &plain(), chord("escape")), None);
    d.step(&map, &plain(), chord("ctrl+k"));
    assert_eq!(
        d.step(&map, &plain(), chord("escape")),
        Some(KeyEvent::Cancelled)
    );
    assert_eq!(d.pending(), None);
}

#[test]
fn conditions_decide_where_a_binding_applies() {
    let (map, mut d) = (keymap(), KeyDispatcher::default());
    let panel = plain().with("panelFocus");
    assert_eq!(d.step(&map, &plain(), chord("ctrl+shift+f")), None);
    assert_eq!(
        d.step(&map, &panel, chord("ctrl+shift+f")),
        command("app.find")
    );
    let typing = plain().with("textInputFocus");
    assert_eq!(
        d.step(&map, &typing, chord("ctrl+z")),
        None,
        "a text field keeps undo"
    );
    assert_eq!(d.step(&map, &plain(), chord("ctrl+z")), command("app.undo"));
}

#[test]
fn the_context_follows_the_focused_area_and_the_text_field() {
    let mut layout = DockLayout::new();
    layout
        .add_panel(
            PanelId::new("a"),
            PanelKind::Document,
            Container::Center,
            None,
        )
        .unwrap();
    layout
        .add_panel(
            PanelId::new("chat"),
            PanelKind::Flex,
            Container::Bottom,
            None,
        )
        .unwrap();
    let group = |p: &str| layout.find_panel(&PanelId::new(p)).unwrap().1;
    let (center, bottom) = (group("a"), group("chat"));
    layout.focus_group(center);
    let ctx = key_context(&layout, false);
    assert!(ctx.has("documentFocus") && !ctx.has("panelFocus") && !ctx.has("textInputFocus"));
    layout.focus_group(bottom);
    let ctx = key_context(&layout, true);
    assert!(ctx.has("panelFocus") && !ctx.has("documentFocus") && ctx.has("textInputFocus"));
}

// --- with egui input ---

fn key(k: Key, pressed: bool, repeat: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key: k,
        physical_key: Some(k),
        pressed,
        repeat,
        modifiers,
    }
}

/// Runs one frame with the events; returns what the dispatcher found and what is left of the
/// input afterwards.
fn frame(
    ctx: &EguiContext,
    d: &mut KeyDispatcher,
    events: Vec<Event>,
) -> (Vec<KeyEvent>, Vec<Event>) {
    let map = keymap();
    let mut result = (Vec::new(), Vec::new());
    let mut output = ctx.run_ui(
        RawInput {
            events,
            ..Default::default()
        },
        |ui| {
            result.0 = d.process(ui.ctx(), &map, &plain());
            result.1 = ui.input(|i| i.events.clone());
        },
    );
    output.textures_delta.clear();
    result
}

#[test]
fn a_used_stroke_is_taken_out_of_the_input() {
    let (ctx, mut d) = (EguiContext::default(), KeyDispatcher::default());
    let typed = Event::Text("a".into());
    let (found, left) = frame(
        &ctx,
        &mut d,
        vec![
            key(Key::S, true, false, Modifiers::COMMAND),
            Event::Text("s".into()),
            key(Key::A, true, false, Modifiers::NONE),
            typed.clone(),
        ],
    );
    assert_eq!(found, [KeyEvent::Command("app.save".into())]);
    // Ctrl+S and the text that came with it are gone; a plain letter and its text stay.
    assert_eq!(left, [key(Key::A, true, false, Modifiers::NONE), typed]);
}

#[test]
fn ctrl_c_as_a_command_also_removes_the_clipboard_event() {
    let (ctx, mut d) = (EguiContext::default(), KeyDispatcher::default());
    let (found, left) = frame(
        &ctx,
        &mut d,
        vec![key(Key::C, true, false, Modifiers::COMMAND), Event::Copy],
    );
    assert_eq!(found, [KeyEvent::Command("app.copyThing".into())]);
    assert!(left.is_empty(), "{left:?}");
    // Without a binding the clipboard event is left alone.
    let (found, left) = frame(
        &ctx,
        &mut d,
        vec![key(Key::X, true, false, Modifiers::COMMAND), Event::Cut],
    );
    assert!(found.is_empty());
    assert_eq!(left.len(), 2);
}

#[test]
fn held_keys_and_releases_do_not_trigger_again() {
    let (ctx, mut d) = (EguiContext::default(), KeyDispatcher::default());
    let (found, _) = frame(
        &ctx,
        &mut d,
        vec![key(Key::S, true, false, Modifiers::COMMAND)],
    );
    assert_eq!(found, [KeyEvent::Command("app.save".into())]);
    // The key stays down: auto-repeat does not run the command again, nor does the release.
    let (found, left) = frame(
        &ctx,
        &mut d,
        vec![key(Key::S, true, true, Modifiers::COMMAND)],
    );
    assert!(found.is_empty());
    assert_eq!(left.len(), 1);
    let (found, _) = frame(
        &ctx,
        &mut d,
        vec![key(Key::S, false, false, Modifiers::COMMAND)],
    );
    assert!(found.is_empty());
}

/// Presses and releases a key in two frames; returns what the press meant.
fn tap(ctx: &EguiContext, d: &mut KeyDispatcher, k: Key) -> Vec<KeyEvent> {
    let (found, _) = frame(ctx, d, vec![key(k, true, false, Modifiers::COMMAND)]);
    frame(ctx, d, vec![key(k, false, false, Modifiers::COMMAND)]);
    found
}

#[test]
fn a_sequence_works_across_frames_and_a_mouse_click_ends_it() {
    let (ctx, mut d) = (EguiContext::default(), KeyDispatcher::default());
    assert_eq!(
        tap(&ctx, &mut d, Key::K),
        [KeyEvent::Pending(chord("ctrl+k"))]
    );
    assert_eq!(
        tap(&ctx, &mut d, Key::S),
        [KeyEvent::Command("app.showShortcuts".into())]
    );

    tap(&ctx, &mut d, Key::K);
    assert!(d.pending().is_some());
    let click = Event::PointerButton {
        pos: pos2(5.0, 5.0),
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    let (found, _) = frame(
        &ctx,
        &mut d,
        vec![Event::PointerMoved(pos2(5.0, 5.0)), click],
    );
    assert_eq!(found, [KeyEvent::Cancelled]);
    assert_eq!(d.pending(), None);
}

#[test]
fn clipboard_events_without_a_key_press_trigger_the_binding() {
    let (ctx, mut d) = (EguiContext::default(), KeyDispatcher::default());
    // This is what egui-winit delivers for Ctrl+C: the event only.
    let (found, left) = frame(&ctx, &mut d, vec![Event::Copy]);
    assert_eq!(found, [KeyEvent::Command("app.copyThing".into())]);
    assert!(left.is_empty(), "{left:?}");
    // Cut and paste have no binding: the widgets keep their events.
    let (found, left) = frame(&ctx, &mut d, vec![Event::Cut, Event::Paste("a".into())]);
    assert!(found.is_empty());
    assert_eq!(left.len(), 2);
}

#[test]
fn clipboard_events_in_a_text_field_stay_with_the_field() {
    let ctx = EguiContext::default();
    let map = Keymap::parse_defaults(
        r#"[{ "key": "ctrl+c", "command": "files.copy", "when": "!textInputFocus" }]"#,
    )
    .unwrap();
    let typing = kit_keymap::Context::new().with("textInputFocus");
    let run = |context: &kit_keymap::Context| {
        let mut d = KeyDispatcher::default();
        let mut result = (Vec::new(), Vec::new());
        let mut output = ctx.run_ui(
            RawInput {
                events: vec![Event::Copy],
                ..Default::default()
            },
            |ui| {
                result.0 = d.process(ui.ctx(), &map, context);
                result.1 = ui.input(|i| i.events.clone());
            },
        );
        output.textures_delta.clear();
        result
    };
    let (found, left) = run(&typing);
    assert!(found.is_empty());
    assert_eq!(left, [Event::Copy]);
    let (found, left) = run(&plain());
    assert_eq!(found, [KeyEvent::Command("files.copy".into())]);
    assert!(left.is_empty());
}

/// Runs a frame with a text field or nothing that has the keyboard, and the dispatcher at its
/// start; returns what was asked of the window and the events the widgets still see.
fn insert_frame(text_field: bool, modifiers: Modifiers) -> (Vec<ViewportCommand>, usize) {
    let ctx = EguiContext::default();
    let (map, mut d) = (keymap(), KeyDispatcher::default());
    let mut text = String::new();
    let draw = |ui: &mut egui::Ui, text: &mut String| {
        if text_field {
            ui.text_edit_singleline(text).request_focus();
        }
    };
    // The field gets the focus in a first frame.
    let mut first = ctx.run_ui(RawInput::default(), |ui| draw(ui, &mut text));
    first.textures_delta.clear();
    let mut left = 0;
    let input = RawInput {
        events: vec![key(Key::Insert, true, false, modifiers)],
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        d.process(ui.ctx(), &map, &plain());
        left = ui.input(|i| i.events.len());
        draw(ui, &mut text);
    });
    output.textures_delta.clear();
    let asked = output
        .viewport_output
        .values()
        .flat_map(|v| v.commands.iter())
        .filter(|c| {
            matches!(
                c,
                ViewportCommand::RequestCopy | ViewportCommand::RequestPaste
            )
        })
        .cloned()
        .collect();
    (asked, left)
}

#[test]
fn the_insert_strokes_copy_and_paste_in_a_text_field() {
    assert_eq!(
        insert_frame(true, Modifiers::COMMAND),
        (vec![ViewportCommand::RequestCopy], 0)
    );
    assert_eq!(
        insert_frame(true, Modifiers::SHIFT),
        (vec![ViewportCommand::RequestPaste], 0)
    );
    // Insert alone is no clipboard stroke.
    assert_eq!(insert_frame(true, Modifiers::NONE), (vec![], 1));
}

#[test]
fn the_insert_strokes_are_left_alone_without_a_text_field() {
    assert_eq!(insert_frame(false, Modifiers::COMMAND), (vec![], 1));
    assert_eq!(insert_frame(false, Modifiers::SHIFT), (vec![], 1));
}
