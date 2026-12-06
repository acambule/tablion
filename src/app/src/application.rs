//! Tablion: the application on top of the kit.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use kit_app::{Application, Catalogs, Context, eframe, egui, tf};
use kit_tasks::{Event, Outcome, Tasks};

/// Events handled per frame at most, so that a flood of reports cannot stall the window.
const EVENTS_PER_FRAME: usize = 200;

/// How long closing the window waits for background work before it gives up on it.
const SHUTDOWN_WAIT: Duration = Duration::from_millis(500);

/// What background tasks of Tablion report.
#[derive(Debug)]
pub enum Report {}

pub struct Tablion {
    pub tasks: Tasks<Report>,
    /// The egui context, known once the window exists; background threads wake the window by it.
    window: Arc<OnceLock<egui::Context>>,
}

impl Default for Tablion {
    fn default() -> Self {
        let window: Arc<OnceLock<egui::Context>> = Arc::default();
        let wake = window.clone();
        Self {
            tasks: Tasks::new(Arc::new(move || {
                if let Some(ctx) = wake.get() {
                    ctx.request_repaint();
                }
            })),
            window,
        }
    }
}

impl Tablion {
    /// Tells the user about a task that did not end well. Every failure reaches the user.
    fn report_outcome(outcome: &Outcome, cx: &mut Context<'_>) {
        let text = match outcome {
            Outcome::Done | Outcome::Cancelled => return,
            Outcome::Failed(reason) => tf("task.failed", &[("reason", reason)]),
            Outcome::Panicked(reason) => tf("task.panicked", &[("reason", reason)]),
            Outcome::TimedOut => tf("task.timed_out", &[]),
            Outcome::Rejected(reason) => tf("task.rejected", &[("reason", reason)]),
        };
        tracing::warn!("{text}");
        cx.message(text);
    }
}

impl Application for Tablion {
    fn catalogs(&self) -> Catalogs {
        Catalogs {
            en: include_str!("../catalogs/en.json"),
            de: include_str!("../catalogs/de.json"),
        }
    }

    fn start(&mut self, cc: &eframe::CreationContext<'_>) {
        let _ = self.window.set(cc.egui_ctx.clone());
    }

    fn tick(&mut self, _ctx: &egui::Context, cx: &mut Context<'_>) {
        for event in self.tasks.poll(EVENTS_PER_FRAME) {
            if let Event::Finished { outcome, .. } = &event {
                Self::report_outcome(outcome, cx);
            }
        }
    }

    fn exit(&mut self) {
        let alive = self.tasks.shutdown(SHUTDOWN_WAIT);
        if alive > 0 {
            tracing::warn!("{alive} background threads did not stop and are left behind");
        }
    }
}
