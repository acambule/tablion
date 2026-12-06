use std::path::PathBuf;

use kit_app::egui::{self, Modifiers};

use super::*;

fn item(path: &str, device: u64) -> Item {
    Item {
        path: PathBuf::from(path),
        ident: Some((device, 1)),
        is_dir: false,
    }
}

#[test]
fn the_keys_choose_the_action() {
    let m = |ctrl, shift, alt| Modifiers {
        ctrl,
        shift,
        alt,
        ..Modifiers::NONE
    };
    assert_eq!(
        Action::from_modifiers(&m(false, false, false)),
        Action::Auto
    );
    assert_eq!(Action::from_modifiers(&m(true, false, false)), Action::Copy);
    assert_eq!(Action::from_modifiers(&m(false, true, false)), Action::Move);
    assert_eq!(Action::from_modifiers(&m(false, false, true)), Action::Link);
    assert_eq!(Action::from_modifiers(&m(true, true, true)), Action::Link);
}

#[test]
fn without_a_key_the_same_device_moves_and_another_copies() {
    let items = [item("/a/x", 7), item("/a/y", 7)];
    assert_eq!(Action::Auto.settle(&items, Some(7)), Action::Move);
    assert_eq!(Action::Auto.settle(&items, Some(8)), Action::Copy);
    assert_eq!(Action::Auto.settle(&items, None), Action::Auto);
    let unknown = [Item {
        ident: None,
        ..item("/a/x", 7)
    }];
    assert_eq!(Action::Auto.settle(&unknown, Some(7)), Action::Auto);
    assert_eq!(Action::Link.settle(&items, Some(8)), Action::Link);
}

#[test]
fn a_folder_does_not_go_into_itself_and_nothing_moves_where_it_is() {
    let items = [item("/a/dir", 1)];
    assert!(!accepts(
        &items,
        std::path::Path::new("/a/dir"),
        Action::Copy
    ));
    assert!(!accepts(
        &items,
        std::path::Path::new("/a/dir/sub"),
        Action::Move
    ));
    assert!(!accepts(&items, std::path::Path::new("/a"), Action::Auto));
    assert!(!accepts(&items, std::path::Path::new("/a"), Action::Move));
    assert!(accepts(&items, std::path::Path::new("/a"), Action::Copy));
    assert!(accepts(&items, std::path::Path::new("/b"), Action::Auto));
    // A name that only starts like the folder is another folder.
    assert!(accepts(
        &items,
        std::path::Path::new("/a/dir2"),
        Action::Auto
    ));
    assert!(!accepts(&[], std::path::Path::new("/b"), Action::Auto));
}

/// One frame with the pointer at `pos`, the button down or not.
fn frame(ctx: &egui::Context, down: bool, f: impl FnOnce(&egui::Context)) -> Option<Drop> {
    let mut input = egui::RawInput::default();
    input
        .events
        .push(egui::Event::PointerMoved(egui::pos2(20.0, 20.0)));
    input.events.push(egui::Event::PointerButton {
        pos: egui::pos2(20.0, 20.0),
        button: egui::PointerButton::Primary,
        pressed: down,
        modifiers: Modifiers::NONE,
    });
    let mut out = None;
    let mut f = Some(f);
    let mut output = ctx.run_ui(input, |ui| {
        if let Some(f) = f.take() {
            f(ui.ctx());
        }
        out = end_frame(ui.ctx());
    });
    output.textures_delta.clear();
    out
}

#[test]
fn releasing_over_a_place_that_takes_the_files_drops_them() {
    let ctx = egui::Context::default();
    let payload = Payload {
        items: vec![item("/a/x", 7)],
    };
    let target = Offer {
        folder: PathBuf::from("/b"),
        label: "b".into(),
        device: Some(7),
    };
    assert_eq!(frame(&ctx, true, |c| begin(c, payload.clone())), None);
    assert!(is_active(&ctx));
    assert_eq!(
        frame(&ctx, true, |c| {
            assert!(offer(c, target.clone()));
        }),
        None
    );
    let dropped = frame(&ctx, false, |c| {
        offer(c, target.clone());
    })
    .expect("a drop");
    assert_eq!(dropped.folder, PathBuf::from("/b"));
    assert_eq!(dropped.action, Action::Move);
    assert!(!is_active(&ctx));
}

#[test]
fn releasing_over_nothing_or_a_refused_place_drops_nothing() {
    let ctx = egui::Context::default();
    let payload = Payload {
        items: vec![item("/a/dir", 7)],
    };
    frame(&ctx, true, |c| begin(c, payload.clone()));
    let refused = Offer {
        folder: PathBuf::from("/a/dir/sub"),
        label: "sub".into(),
        device: None,
    };
    assert_eq!(
        frame(&ctx, false, |c| {
            assert!(!offer(c, refused.clone()));
        }),
        None
    );
    assert!(!is_active(&ctx));
    frame(&ctx, true, |c| begin(c, payload.clone()));
    assert_eq!(frame(&ctx, false, |_| {}), None);
}

#[test]
fn files_from_another_program_are_offered_places_and_end_with_the_last_one() {
    let ctx = egui::Context::default();
    assert_eq!(pointer(&ctx), None);
    let target = Offer {
        folder: PathBuf::from("/b"),
        label: "b".into(),
        device: None,
    };
    frame(&ctx, false, |c| {
        set_external(c, egui::pos2(30.0, 40.0), Action::Move)
    });
    assert!(is_active(&ctx));
    // The widgets look at the reported position, not at the mouse.
    assert_eq!(pointer(&ctx), Some(egui::pos2(30.0, 40.0)));
    assert_eq!(external_accepted(&ctx), Some(false));
    frame(&ctx, false, |c| {
        assert!(offer(c, target.clone()));
    });
    assert_eq!(external_accepted(&ctx), Some(true));
    let (offered, ok) = end_external(&ctx).expect("it was over a place");
    assert_eq!((offered.folder, ok), (PathBuf::from("/b"), true));
    assert!(!is_active(&ctx));
    assert_eq!(end_external(&ctx), None);
}

#[test]
fn a_drag_that_leaves_the_window_is_handed_on_once() {
    let ctx = egui::Context::default();
    let payload = Payload {
        items: vec![item("/a/x", 7)],
    };
    frame(&ctx, true, |c| begin(c, payload.clone()));
    assert_eq!(frame_leaving(&ctx, true), None, "inside: not leaving");
    let mut input = egui::RawInput::default();
    input
        .events
        .push(egui::Event::PointerMoved(egui::pos2(-50.0, 20.0)));
    input.events.push(egui::Event::PointerButton {
        pos: egui::pos2(-50.0, 20.0),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(800.0, 600.0),
    ));
    let mut out = None;
    let mut output = ctx.run_ui(input, |ui| out = leaving(ui.ctx()));
    output.textures_delta.clear();
    assert_eq!(out, Some(payload));
    assert!(!is_active(&ctx));
}

fn frame_leaving(ctx: &egui::Context, down: bool) -> Option<Payload> {
    let mut out = None;
    frame(ctx, down, |c| out = leaving(c));
    out
}
