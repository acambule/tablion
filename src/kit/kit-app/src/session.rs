//! Remembering and restoring the window arrangement: size and place of the window, the panels with
//! their sizes, the sidebar and the status bar. The session is written on exit and, while the
//! program runs, a moment after something changed, so that a crash loses little.

use eframe::egui;
use kit_session::{GlobalSession, UiSession, WindowGeometry};

use crate::Application;
use crate::frame::KitApp;

/// How often the arrangement is compared with what was saved last, in seconds.
const AUTOSAVE_INTERVAL: f64 = 1.5;

/// The same as a duration, for waking up an idle window.
pub(crate) const AUTOSAVE_INTERVAL_DURATION: std::time::Duration =
    std::time::Duration::from_millis((AUTOSAVE_INTERVAL * 1000.0) as u64);

/// The key of the application's own state among the states of the modules.
const APP_STATE: &str = "app";

pub(crate) const MIN_SIZE: (f32, f32) = (640.0, 400.0);
const MAX_SIZE: (f32, f32) = (8000.0, 6000.0);
pub(crate) const DEFAULT_SIZE: (f32, f32) = (1280.0, 800.0);

/// A stored window geometry made safe to use: the size inside sensible limits, a position that is
/// plausibly on a screen (a monitor may have been unplugged since) or none.
pub(crate) fn sanitize_geometry(g: WindowGeometry) -> WindowGeometry {
    let size = |v: f32, (min, max): (f32, f32), default: f32| {
        if v.is_finite() {
            v.clamp(min, max)
        } else {
            default
        }
    };
    let place = |v: Option<f32>, max: f32| v.filter(|v| v.is_finite() && (-50.0..=max).contains(v));
    let (x, y) = (place(g.x, 7680.0), place(g.y, 4320.0));
    WindowGeometry {
        width: size(g.width, (MIN_SIZE.0, MAX_SIZE.0), DEFAULT_SIZE.0),
        height: size(g.height, (MIN_SIZE.1, MAX_SIZE.1), DEFAULT_SIZE.1),
        // Only a complete position counts.
        x: x.filter(|_| y.is_some()),
        y: y.filter(|_| x.is_some()),
        maximized: g.maximized,
    }
}

impl<A: Application> KitApp<A> {
    /// Applies what the session remembers. Anything unusable is ignored, so that a damaged or
    /// outdated session never keeps the program from starting.
    pub(crate) fn restore_ui(&mut self, ui: &UiSession) {
        if let Some(layout) = &ui.layout {
            if layout.validate().is_ok() {
                self.layout = layout.clone();
                // Panels that came with a later version are added to an older saved layout.
                self.add_missing_panels();
            } else {
                tracing::warn!("session: the saved panel layout is invalid and ignored");
            }
        }
        if let Some(v) = ui.bar_visible {
            // An application without the bar has none, whatever was saved.
            self.primary.bar_visible = v && self.app.activity_bar();
        }
        if let Some(v) = ui.sidebar_visible {
            self.primary.sidebar_visible = v;
        }
        if let Some(w) = ui.sidebar_width.filter(|w| w.is_finite()) {
            self.primary.width = w;
        }
        let views = self.views();
        if let Some(view) = ui.sidebar_view.as_deref()
            && views.iter().any(|v| v.id == view)
        {
            self.primary.view = Some(view.to_owned());
        }
        if let Some(v) = ui.status_bar {
            self.status_visible = v;
        }
        // The dialog keeps it within its limits and the window.
        if let Some((width, height)) = ui.settings_size
            && width.is_finite()
            && height.is_finite()
        {
            self.settings_size = Some(egui::vec2(width, height));
        }
        self.restore_modules(&ui.modules);
        if let Some(state) = ui.modules.get(APP_STATE) {
            self.app.restore_state(state);
        }
    }

    /// The arrangement as it is now.
    fn ui_session(&self) -> UiSession {
        UiSession {
            layout: Some(self.layout.clone()),
            bar_visible: Some(self.primary.bar_visible),
            sidebar_visible: Some(self.primary.sidebar_visible),
            sidebar_width: Some(self.primary.width),
            sidebar_view: self.primary.view.clone(),
            status_bar: Some(self.status_visible),
            settings_size: self.settings_size.map(|size| (size.x, size.y)),
            // What a module remembered stays, also while the application runs without it.
            modules: {
                let mut states = self.global.ui.modules.clone();
                states.extend(self.module_states());
                if let Some(state) = self.app.save_state() {
                    states.insert(APP_STATE.to_owned(), state);
                }
                states
            },
        }
    }

    /// The whole global session as it is now: what was loaded (recent lists and the like stay)
    /// with the current window and arrangement.
    pub(crate) fn snapshot(&self) -> GlobalSession {
        let mut session = self.global.clone();
        session.version = kit_session::VERSION;
        session.window = self.geometry;
        session.ui = self.ui_session();
        session.folder = self.folder.clone();
        session
    }

    /// Writes the session now.
    pub(crate) fn save_session(&mut self) {
        let Some(store) = &self.store else {
            return;
        };
        let snapshot = self.snapshot();
        match store.save_global(&snapshot) {
            Ok(()) => {
                self.global = snapshot.clone();
                self.saved = snapshot;
            }
            Err(e) => tracing::error!("session not saved: {e}"),
        }
    }

    /// Saves if something changed since the last save; looks at most every
    /// [`AUTOSAVE_INTERVAL`] seconds (`now` is the time of the frame).
    pub(crate) fn autosave(&mut self, now: f64) {
        if now - self.last_autosave < AUTOSAVE_INTERVAL {
            return;
        }
        self.last_autosave = now;
        if self.snapshot() != self.saved {
            self.save_session();
        }
    }

    /// Notes size and place of the window. While it is maximized or full screen the last normal
    /// size stays, so that un-maximizing after a restart gives the old size back.
    pub(crate) fn track_window(&mut self, ctx: &egui::Context) {
        ctx.input(|i| {
            let viewport = i.viewport();
            let maximized = viewport.maximized.unwrap_or(false);
            let fullscreen = viewport.fullscreen.unwrap_or(false);
            let mut geometry = self.geometry.unwrap_or(WindowGeometry {
                width: DEFAULT_SIZE.0,
                height: DEFAULT_SIZE.1,
                x: None,
                y: None,
                maximized: false,
            });
            geometry.maximized = maximized;
            if !maximized
                && !fullscreen
                && let Some(inner) = viewport.inner_rect
            {
                geometry.width = inner.width();
                geometry.height = inner.height();
                let outer = viewport.outer_rect;
                geometry.x = outer.map(|r| r.min.x);
                geometry.y = outer.map(|r| r.min.y);
            }
            self.geometry = Some(sanitize_geometry(geometry));
        });
    }
}
