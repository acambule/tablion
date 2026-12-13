//! Unsaved changes: before a tab or the window with such changes is closed, the user is asked.
//! Here is what is asked about and what an answer does.

use eframe::egui;
use kit_layout::PanelId;

use crate::Application;
use crate::context::Context;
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
    /// Does what the answer to `question` asks for.
    pub(crate) fn resolve_unsaved(
        &mut self,
        question: Question,
        answer: Answer,
        ctx: &egui::Context,
    ) {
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
}
