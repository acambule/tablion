//! Checks that every application should run in its own tests.

use eframe::egui;
use kit_i18n::{check_parity, parse};

use crate::Catalogs;

/// What is wrong with the catalogs: keys missing in one language, differing placeholders, and
/// characters the built-in fonts cannot draw (they would show as empty boxes).
pub fn catalog_problems(catalogs: Catalogs) -> Vec<String> {
    let mut problems = check_parity(catalogs.en, catalogs.de);
    let ctx = egui::Context::default();
    // The fonts are set up in the first frame.
    let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
    output.textures_delta.clear();
    let font = egui::FontId::proportional(14.0);
    for json in [catalogs.en, catalogs.de] {
        let Ok(catalog) = parse(json) else {
            continue;
        };
        for (key, text) in catalog {
            for c in text.chars().filter(|c| !c.is_control()) {
                if !ctx.fonts_mut(|f| f.has_glyph(&font, c)) {
                    problems.push(format!("{key}: no glyph for {c:?}"));
                }
            }
        }
    }
    problems
}

/// Draws one frame of an application without a window.
pub fn frame<A: crate::Application>(app: &mut crate::KitApp<A>, ctx: &egui::Context) {
    frame_with(app, ctx, Vec::new());
}

/// Draws one frame in which the window is asked to close; `true` if it would close.
pub fn close_window<A: crate::Application>(
    app: &mut crate::KitApp<A>,
    ctx: &egui::Context,
) -> bool {
    let mut input = egui::RawInput::default();
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    let mut output = ctx.run_ui(input, |ui| app.frame(ui));
    output.textures_delta.clear();
    !output.viewport_output.values().any(|viewport| {
        viewport
            .commands
            .contains(&egui::ViewportCommand::CancelClose)
    })
}

/// Draws one frame that receives these input events.
pub fn frame_with<A: crate::Application>(
    app: &mut crate::KitApp<A>,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 800.0),
        )),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.frame(ui));
    output.textures_delta.clear();
}
