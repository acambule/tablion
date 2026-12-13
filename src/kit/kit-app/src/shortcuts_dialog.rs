//! The dialog that lists the keyboard shortcuts.

use eframe::egui;
use kit_i18n::t;

use crate::Application;
use crate::frame::KitApp;
use crate::modal::{PADDING, action_bar, dialog_header, modal, push_button, room};

const SIZE: egui::Vec2 = egui::vec2(760.0, 460.0);

impl<A: Application> KitApp<A> {
    /// Draws the dialog; `true` while it stays open.
    pub(crate) fn shortcuts_dialog(&mut self, ctx: &egui::Context) -> bool {
        let size = SIZE.min(room(ctx, 40.0 + 2.0 * f32::from(PADDING)));
        let mut close = false;
        let response = modal(ctx, "kit_dialog").show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            let title = t("command.app.showShortcuts").trim_end_matches('…');
            close = dialog_header(ui, title);
            self.shortcuts_body(ui, (size.y - 112.0).max(80.0));
            action_bar(ui, |ui| {
                close |= ui.add(push_button(t("common.close"))).clicked();
            });
        });
        !close && !response.should_close()
    }

    fn shortcuts_body(&self, ui: &mut egui::Ui, height: f32) {
        egui::ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("kit_shortcuts")
                    .striped(true)
                    .num_columns(2)
                    .min_col_width(300.0)
                    .show(ui, |ui| {
                        for def in self.registry.all() {
                            let keys: Vec<String> = self
                                .keymap
                                .bindings_for(def.id)
                                .map(|b| b.keys().text())
                                .collect();
                            if keys.is_empty() {
                                continue;
                            }
                            ui.label(def.title());
                            ui.label(keys.join(", "));
                            ui.end_row();
                        }
                    });
            });
    }
}
