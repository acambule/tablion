//! Which dialog of the kit is open: it is opened, drawn and closed here. The dialogs
//! themselves are modules of their own that do not know this one.

use eframe::egui;
use kit_layout::PanelId;

use crate::Application;
use crate::frame::KitApp;
use crate::settings_dialog::SettingsState;
use crate::unsaved::{Answer, Question};
use crate::unsaved_dialog;

#[derive(Debug)]
pub(crate) enum Dialog {
    Settings(Box<SettingsState>),
    Shortcuts,
    About,
    Unsaved(Question),
}

impl Dialog {
    pub fn settings() -> Self {
        Dialog::Settings(Box::default())
    }
}

impl<A: Application> KitApp<A> {
    pub(crate) fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let open = match &mut dialog {
            Dialog::Settings(state) => self.settings_dialog(ctx, state),
            Dialog::Shortcuts => self.shortcuts_dialog(ctx),
            Dialog::About => self.about_dialog(ctx),
            Dialog::Unsaved(question) => {
                let names: Vec<String> = question.ids.iter().map(|id| self.title_of(id)).collect();
                match unsaved_dialog::show(ctx, &names, question.quit) {
                    Some(answer) => {
                        self.resolve_unsaved(question.clone(), answer, ctx);
                        false
                    }
                    None => true,
                }
            }
        };
        if open {
            self.dialog = Some(dialog);
        }
    }

    /// What the open question is about, if there is one.
    pub fn asks_about_unsaved(&self) -> Option<&[PanelId]> {
        match &self.dialog {
            Some(Dialog::Unsaved(question)) => Some(&question.ids),
            _ => None,
        }
    }

    /// Asks before closing these tabs; further tabs join a question that is already open.
    pub(crate) fn ask_before_closing(&mut self, id: PanelId) {
        match &mut self.dialog {
            Some(Dialog::Unsaved(question)) => {
                if !question.ids.contains(&id) {
                    question.ids.push(id);
                }
            }
            _ => {
                self.dialog = Some(Dialog::Unsaved(Question {
                    ids: vec![id],
                    quit: false,
                }));
            }
        }
    }

    /// Keeps the window open and asks if it is to be closed while something is unsaved.
    pub(crate) fn guard_window_close(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || self.quit_confirmed {
            return;
        }
        let ids = self.app.unsaved();
        if ids.is_empty() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        self.dialog = Some(Dialog::Unsaved(Question { ids, quit: true }));
    }

    /// Answers the open question, as its buttons do.
    pub fn answer_unsaved(&mut self, answer: Answer, ctx: &egui::Context) {
        match self.dialog.take() {
            Some(Dialog::Unsaved(question)) => self.resolve_unsaved(question, answer, ctx),
            other => self.dialog = other,
        }
    }
}
