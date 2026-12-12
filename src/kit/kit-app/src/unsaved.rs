//! Unsaved changes: before a tab or the window with such changes is closed, the user is asked.

use eframe::egui;
use kit_i18n::{t, tf};
use kit_layout::PanelId;

use crate::Application;
use crate::context::Context;
use crate::dialogs::Dialog;
use crate::frame::KitApp;

/// The answer to the question about unsaved changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Save,
    Discard,
    Cancel,
}

/// The question that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Question {
    pub ids: Vec<PanelId>,
    /// The window is to be closed afterwards, not only the tabs.
    pub quit: bool,
}

impl<A: Application> KitApp<A> {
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
            Some(Dialog::Unsaved(question)) => self.resolve(question, answer, ctx),
            other => self.dialog = other,
        }
    }

    fn resolve(&mut self, question: Question, answer: Answer, ctx: &egui::Context) {
        if answer == Answer::Cancel {
            return;
        }
        for id in &question.ids {
            // It may have been saved in the meantime.
            if self.app.unsaved().contains(id) {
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
                if answer == Answer::Save {
                    if !self.app.save(id, &mut cx) {
                        self.apply_requests();
                        return;
                    }
                } else {
                    self.app.discard(id, &mut cx);
                }
                self.apply_requests();
            }
            if !question.quit && self.app.request_close(id) {
                let _ = self.layout.close_panel(id);
            }
        }
        if question.quit {
            self.quit_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub(crate) fn unsaved_dialog(&mut self, question: Question, ctx: &egui::Context) {
        let names: Vec<String> = question.ids.iter().map(|id| self.title_of(id)).collect();
        let mut answer = None;
        let response = crate::dialogs::modal(ctx, "kit_unsaved").show(ctx, |ui| {
            ui.set_width(460.0);
            if crate::dialogs::dialog_header(ui, t("unsaved.title")) {
                answer = Some(Answer::Cancel);
            }
            let text = if question.quit {
                t("unsaved.before_quit")
            } else {
                t("unsaved.before_close")
            };
            ui.label(text);
            egui::ScrollArea::vertical()
                .max_height(200.0)
                .show(ui, |ui| {
                    for name in &names {
                        ui.label(tf("unsaved.entry", &[("name", name)]));
                    }
                });
            crate::dialogs::action_bar(ui, |ui| {
                // From right to left.
                for (key, value) in [
                    ("unsaved.cancel", Answer::Cancel),
                    ("unsaved.discard", Answer::Discard),
                    ("unsaved.save", Answer::Save),
                ] {
                    if ui.add(crate::dialogs::push_button(t(key))).clicked() {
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
        match answer {
            Some(answer) => self.resolve(question, answer, ctx),
            None => self.dialog = Some(Dialog::Unsaved(question)),
        }
    }
}
