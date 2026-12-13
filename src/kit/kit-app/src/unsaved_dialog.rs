//! The dialog that asks about unsaved changes. It only asks; what follows from the answer is
//! done in [`crate::unsaved`].

use eframe::egui;
use kit_i18n::{t, tf};

use crate::modal::{action_bar, dialog_header, modal, push_button};
use crate::unsaved::Answer;

/// Draws the question about the things called `names`; `quit` if the window is to be closed.
/// `Some` once it is answered.
pub(crate) fn show(ctx: &egui::Context, names: &[String], quit: bool) -> Option<Answer> {
    let mut answer = None;
    let response = modal(ctx, "kit_unsaved").show(ctx, |ui| {
        ui.set_width(460.0);
        if dialog_header(ui, t("unsaved.title")) {
            answer = Some(Answer::Cancel);
        }
        let text = if quit {
            t("unsaved.before_quit")
        } else {
            t("unsaved.before_close")
        };
        ui.label(text);
        egui::ScrollArea::vertical()
            .max_height(200.0)
            .show(ui, |ui| {
                for name in names {
                    ui.label(tf("unsaved.entry", &[("name", name)]));
                }
            });
        action_bar(ui, |ui| {
            // From right to left.
            for (key, value) in [
                ("unsaved.cancel", Answer::Cancel),
                ("unsaved.discard", Answer::Discard),
                ("unsaved.save", Answer::Save),
            ] {
                if ui.add(push_button(t(key))).clicked() {
                    answer = Some(value);
                }
            }
        });
    });
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
        answer = answer.or(Some(Answer::Save));
    }
    if response.should_close() {
        answer = answer.or(Some(Answer::Cancel));
    }
    answer
}
