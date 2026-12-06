//! The primary side: the activity bar at the window edge and, next to it towards the window
//! center, the primary sidebar that shows one view at a time. There is exactly one of each.

use egui::{Frame, Panel, Ui};

use crate::activity::{ActivityBar, ActivityEvent, WIDTH};
use crate::side::BarSide;

/// Default width of the sidebar.
pub const DEFAULT_WIDTH: f32 = 260.0;
/// Narrowest sidebar.
pub const MIN_WIDTH: f32 = 160.0;
/// Room that always stays for the content area next to the sidebar.
pub const MIN_CENTER: f32 = 240.0;

/// What the user can change about the primary side; the session stores it.
#[derive(Clone, Debug, PartialEq)]
pub struct PrimaryState {
    pub bar_visible: bool,
    pub sidebar_visible: bool,
    pub width: f32,
    /// The view in the sidebar; `None` until the first one is chosen.
    pub view: Option<String>,
}

impl Default for PrimaryState {
    fn default() -> Self {
        Self {
            bar_visible: true,
            sidebar_visible: true,
            width: DEFAULT_WIDTH,
            view: None,
        }
    }
}

impl PrimaryState {
    /// A click on a view icon: the shown view closes the sidebar, any other view (or a closed
    /// sidebar) opens it with that view.
    pub fn select(&mut self, view: &str) {
        if self.sidebar_visible && self.view.as_deref() == Some(view) {
            self.sidebar_visible = false;
        } else {
            self.view = Some(view.to_owned());
            self.sidebar_visible = true;
        }
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_visible = !self.sidebar_visible;
    }

    pub fn toggle_bar(&mut self) {
        self.bar_visible = !self.bar_visible;
    }

    /// The view that is on screen, if any.
    pub fn shown_view(&self) -> Option<&str> {
        self.view.as_deref().filter(|_| self.sidebar_visible)
    }

    /// The widest the sidebar may be in a window of this width.
    pub fn max_width(&self, window_width: f32) -> f32 {
        let bar = if self.bar_visible { WIDTH } else { 0.0 };
        (window_width - bar - MIN_CENTER).max(MIN_WIDTH)
    }

    /// The stored width kept inside the limits.
    pub fn clamped_width(&self, window_width: f32) -> f32 {
        self.width.clamp(MIN_WIDTH, self.max_width(window_width))
    }
}

/// What happened on the primary side.
#[derive(Clone, Debug, Default)]
pub struct PrimaryOutput {
    /// What the bar reported; a view click has already been applied to the state.
    pub event: Option<ActivityEvent>,
    pub bar_rect: Option<egui::Rect>,
    pub sidebar_rect: Option<egui::Rect>,
    /// Item and menu rectangles of the bar (for tests).
    pub rects: Vec<(String, egui::Rect)>,
}

/// Draws the activity bar and the sidebar as panels at the edge of `ui`. Call it before the other
/// panels so that both stay outermost. `content` draws the view with the given id.
pub fn show_primary(
    ui: &mut Ui,
    state: &mut PrimaryState,
    bar: &ActivityBar<'_>,
    content: impl FnOnce(&mut Ui, &str),
) -> PrimaryOutput {
    let mut out = PrimaryOutput::default();
    let panel = |id: &'static str| match bar.side {
        BarSide::Left => Panel::left(id),
        BarSide::Right => Panel::right(id),
    };
    let window_width = ui.ctx().content_rect().width();
    if state.bar_visible {
        let frame = Frame::new().fill(bar.colors.background);
        let response = panel("kit_activity_bar")
            .exact_size(WIDTH)
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| bar.show(ui));
        out.bar_rect = Some(response.response.rect);
        out.rects = response.inner.rects;
        if let Some(ActivityEvent::View(id)) = &response.inner.event {
            state.select(id);
        }
        out.event = response.inner.event;
    }
    if let Some(view) = state.shown_view().map(str::to_owned) {
        let frame = Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::same(10));
        let response = panel("kit_sidebar")
            .frame(frame)
            .resizable(true)
            .default_size(state.clamped_width(window_width))
            .size_range(MIN_WIDTH..=state.max_width(window_width))
            .show(ui, |ui| {
                // Without this the panel would shrink to the width of its content.
                ui.set_min_width(ui.available_width());
                content(ui, &view)
            });
        state.width = response.response.rect.width();
        out.sidebar_rect = Some(response.response.rect);
    }
    out
}
