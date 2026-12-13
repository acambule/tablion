//! The dialog "About": what the application draws, or else what the kit knows.

use eframe::egui;
use kit_i18n::{t, tf};

use crate::frame::KitApp;
use crate::modal::{PADDING, action_bar, dialog_header, modal, push_button, room};
use crate::{Application, Context};

const SIZE: egui::Vec2 = egui::vec2(760.0, 460.0);
/// An application with its own content may be taller.
const HEIGHT: f32 = 640.0;

impl<A: Application> KitApp<A> {
    /// Draws the dialog; `true` while it stays open.
    pub(crate) fn about_dialog(&mut self, ctx: &egui::Context) -> bool {
        let room = room(ctx, 40.0 + 2.0 * f32::from(PADDING));
        let size = egui::vec2(SIZE.x, HEIGHT).min(room);
        let mut close = false;
        let response = modal(ctx, "kit_dialog").show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            close = dialog_header(ui, t("about.title").trim_end_matches('…'));
            egui::ScrollArea::vertical()
                .max_height((size.y - 112.0).max(80.0))
                .auto_shrink([false, true])
                .show(ui, |ui| self.about_body(ui));
            action_bar(ui, |ui| {
                close |= ui.add(push_button(t("common.close"))).clicked();
                self.about_actions(ui);
            });
        });
        !close && !response.should_close()
    }

    fn about_actions(&mut self, ui: &mut egui::Ui) {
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
        self.app.about_actions(ui, &mut cx);
    }

    /// What the application draws, or else name, version and the notes of the kit.
    fn about_body(&mut self, ui: &mut egui::Ui) {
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
        if self.app.about_dialog(ui, &mut cx) {
            return;
        }
        ui.label(egui::RichText::new(self.identity.name).size(24.0).strong());
        ui.label(tf("welcome.version", &[("version", self.identity.version)]));
        ui.add_space(12.0);
        ui.label(t("about.thirdParty"));
        ui.label(t("about.icons"));
        ui.label(t("about.fonts"));
        ui.add_space(12.0);
        self.app.about_ui(ui, &mut cx);
    }
}
