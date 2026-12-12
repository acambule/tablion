//! Docking: draws a [`DockLayout`] (the model of `kit-layout`) and turns mouse input into
//! changes of it.
//!
//! The areas, from the window edge inwards: the secondary sidebars (left and right, full height),
//! the bottom area (between them) and the center. Each holds a tree of tab groups and splits.
//! What a panel shows is not known here; the application implements [`PanelHost`].
//!
//! * Tabs: click activates, the cross or a middle click closes, double click on the free part of a
//!   tab bar in the center asks for a new tab.
//! * Dragging a tab shows where it would land: into a tab bar (insertion mark), at the edge of a
//!   group (split, the new half is previewed), in the middle of a group (as the last tab) or into
//!   an empty area. `Esc` cancels. What a container accepts is decided by `kit-layout`.
//! * Splits and the sizes of sidebars and bottom area follow the mouse and are stored in the layout.

mod drop;
mod group;

pub use drop::{EDGE_ZONE, Geometry, GroupGeo, Hit, Zone, drop_target};
pub use group::{TAB_BAR_HEIGHT, split_rects};

use egui::{
    Align2, Color32, Frame, Id, LayerId, Order, Panel, Rect, Stroke, StrokeKind, Ui, Vec2, Visuals,
    pos2, vec2,
};
use kit_layout::{Container, DockLayout, GroupId, PanelId, PanelKind};

use group::{Cx, node};

/// Smallest width of a secondary sidebar.
const MIN_SIDE: f32 = 120.0;
/// Smallest height of the bottom area.
const MIN_BOTTOM: f32 = 80.0;
/// Room that always stays for the center.
const MIN_CENTER: Vec2 = vec2(240.0, 120.0);
/// Size of the drop strip of an empty area while a tab is dragged.
const ZONE: f32 = 56.0;

/// Takes all the space of a panel. Without that a resizable panel would shrink to the size of its
/// content, which is nothing because the tab groups paint into rectangles of their own.
fn claim(ui: &mut Ui) -> Rect {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, egui::Sense::hover());
    rect
}

/// What the dock needs from the application.
pub trait PanelHost {
    /// The text of the tab.
    fn title(&self, id: &PanelId) -> String;

    /// Draws the content of a panel.
    fn ui(&mut self, id: &PanelId, ui: &mut Ui);

    /// Draws the center while it has no panel (a welcome page, a hint).
    fn empty_ui(&mut self, _ui: &mut Ui) {}

    /// Whether the host draws the whole center area itself ([`PanelHost::center_ui`]) instead of
    /// the dock. The panels in the center stay in the layout but are not shown.
    fn owns_center(&self) -> bool {
        false
    }

    /// Draws the center area when [`PanelHost::owns_center`] is true.
    fn center_ui(&mut self, _ui: &mut Ui) {}

    /// Does the tab have a close button?
    fn closable(&self, _id: &PanelId) -> bool {
        true
    }

    /// Called before a tab is closed; `false` keeps it (for example after "Cancel" on unsaved
    /// changes). A document panel is closed for good, any other panel is only hidden and can be
    /// shown again.
    fn request_close(&mut self, _id: &PanelId) -> bool {
        true
    }
}

/// The colors of the dock.
#[derive(Clone, Copy, Debug)]
pub struct DockColors {
    pub tab_bar: Color32,
    pub tab_active: Color32,
    pub tab_hovered: Color32,
    pub text_active: Color32,
    pub text_inactive: Color32,
    pub body: Color32,
    pub splitter: Color32,
    pub accent: Color32,
}

impl DockColors {
    /// Colors derived from the egui visuals, until a theme sets its own.
    pub fn from_visuals(v: &Visuals) -> Self {
        Self {
            tab_bar: v.extreme_bg_color,
            tab_active: v.panel_fill,
            tab_hovered: v.widgets.hovered.weak_bg_fill,
            text_active: v.strong_text_color(),
            text_inactive: v.weak_text_color(),
            body: v.panel_fill,
            splitter: v.widgets.noninteractive.bg_stroke.color,
            accent: v.selection.bg_fill,
        }
    }
}

/// What changed in the layout during a frame; the application may react (save the session, update
/// its own state).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockEvent {
    Activated(PanelId),
    Closed(PanelId),
    Moved(PanelId),
    /// A double click on the free part of a tab bar in the center.
    NewTabRequested(GroupId),
}

/// A change asked for while drawing, applied after the frame so that the layout is not changed
/// under the drawing code.
pub(crate) enum Action {
    Activate(PanelId),
    Focus(GroupId),
    Close(PanelId),
    Ratio {
        container: Container,
        path: Vec<bool>,
        ratio: f32,
    },
    NewTab(GroupId),
}

/// The drawing state of the dock: the tab being dragged and where everything was drawn.
#[derive(Default)]
pub struct DockUi {
    drag: Option<PanelId>,
    /// Where groups, tab bars, tabs and drop zones were in the last frame.
    pub geometry: Geometry,
}

impl DockUi {
    /// The panel that is being dragged, if any.
    pub fn dragging(&self) -> Option<&PanelId> {
        self.drag.as_ref()
    }

    /// Draws all areas into the space `ui` has left (call it after the primary side and the bars)
    /// and applies what the user did.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        layout: &mut DockLayout,
        host: &mut dyn PanelHost,
        colors: &DockColors,
    ) -> Vec<DockEvent> {
        let area = ui.available_rect_before_wrap();
        let shown = |layout: &DockLayout, c| layout.is_visible(c) && layout.root(c).is_some();
        let mut cx = Cx::new(host, *colors, layout.focused_group(), self.drag.clone());
        let frame = Frame::new().fill(colors.body);
        let mut widths = Vec::new();
        let mut bottom_height = None;

        for c in [Container::Left, Container::Right] {
            if !shown(layout, c) {
                continue;
            }
            let other = if c == Container::Left {
                Container::Right
            } else {
                Container::Left
            };
            let other_width = if shown(layout, other) {
                layout.sidebar_width(other)
            } else {
                0.0
            };
            let max = (area.width() - MIN_CENTER.x - other_width).max(MIN_SIDE);
            let root = layout.root(c).cloned().expect("shown container has a root");
            let panel = match c {
                Container::Left => Panel::left("kit_dock_left"),
                _ => Panel::right("kit_dock_right"),
            };
            let response = panel
                .resizable(true)
                .default_size(layout.sidebar_width(c).clamp(MIN_SIDE, max))
                .size_range(MIN_SIDE..=max)
                .frame(frame)
                .show(ui, |ui| {
                    let rect = claim(ui);
                    node(ui, &mut cx, c, &root, rect, &mut Vec::new());
                });
            widths.push((c, response.response.rect.width()));
        }

        if layout.bottom_shown() {
            let root = layout
                .root(Container::Bottom)
                .cloned()
                .expect("shown container has a root");
            let max = (area.height() - MIN_CENTER.y).max(MIN_BOTTOM);
            let response = Panel::bottom("kit_dock_bottom")
                .resizable(true)
                .default_size(layout.bottom_height().clamp(MIN_BOTTOM, max))
                .size_range(MIN_BOTTOM..=max)
                .frame(frame)
                .show(ui, |ui| {
                    let rect = claim(ui);
                    node(ui, &mut cx, Container::Bottom, &root, rect, &mut Vec::new());
                });
            bottom_height = Some(response.response.rect.height());
        }

        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            if cx.host.owns_center() {
                cx.host.center_ui(ui);
                return;
            }
            match layout.root(Container::Center).cloned() {
                Some(root) => node(ui, &mut cx, Container::Center, &root, rect, &mut Vec::new()),
                None => {
                    cx.geo.zones.push(Zone {
                        container: Container::Center,
                        rect,
                    });
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    cx.host.empty_ui(&mut child);
                }
            }
        });

        // Empty areas offer a strip at their window edge while a tab is dragged.
        if self.drag.is_some() {
            let strips = [
                (
                    Container::Left,
                    Rect::from_min_size(area.min, vec2(ZONE, area.height())),
                ),
                (
                    Container::Right,
                    Rect::from_min_size(
                        pos2(area.max.x - ZONE, area.min.y),
                        vec2(ZONE, area.height()),
                    ),
                ),
                (
                    Container::Bottom,
                    Rect::from_min_size(
                        pos2(area.min.x, area.max.y - ZONE),
                        vec2(area.width(), ZONE),
                    ),
                ),
            ];
            for (container, rect) in strips {
                if layout.root(container).is_none() {
                    cx.geo.zones.push(Zone { container, rect });
                }
            }
        }

        let Cx {
            host,
            actions,
            geo,
            begin_drag,
            ..
        } = cx;
        self.geometry = geo;
        if begin_drag.is_some() {
            self.drag = begin_drag;
        }

        let mut events = Vec::new();
        for (c, width) in widths {
            layout.set_sidebar_width(c, width);
        }
        if let Some(height) = bottom_height {
            layout.set_bottom_height(height);
        }
        for action in actions {
            match action {
                Action::Activate(p) => {
                    if layout.activate(&p).is_ok() {
                        events.push(DockEvent::Activated(p));
                    }
                }
                Action::Focus(g) => layout.focus_group(g),
                Action::Close(p) => {
                    if host.request_close(&p) {
                        let done = if layout.kind_of(&p) == Some(PanelKind::Document) {
                            layout.close_panel(&p)
                        } else {
                            layout.hide_panel(&p)
                        };
                        if done.is_ok() {
                            events.push(DockEvent::Closed(p));
                        }
                    }
                }
                Action::Ratio {
                    container,
                    path,
                    ratio,
                } => layout.set_split_ratio(container, &path, ratio),
                Action::NewTab(g) => events.push(DockEvent::NewTabRequested(g)),
            }
        }
        self.finish_drag(ui, layout, host, colors, &mut events);
        events
    }

    /// Shows what a dragged tab would do and applies the drop.
    fn finish_drag(
        &mut self,
        ui: &Ui,
        layout: &mut DockLayout,
        host: &dyn PanelHost,
        colors: &DockColors,
        events: &mut Vec<DockEvent>,
    ) {
        let Some(panel) = self.drag.clone() else {
            return;
        };
        let ctx = ui.ctx();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.drag = None;
            return;
        }
        let Some(pos) = ctx.pointer_latest_pos() else {
            self.drag = None;
            return;
        };
        let hit = layout
            .kind_of(&panel)
            .and_then(|kind| drop_target(&self.geometry, pos, kind))
            .filter(|hit| layout.can_move(&panel, hit.target).is_ok());
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        ctx.request_repaint();
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("kit_dock_drag")));
        if let Some(hit) = hit {
            let a = colors.accent;
            painter.rect_filled(
                hit.preview,
                0.0,
                Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 80),
            );
            painter.rect_stroke(hit.preview, 0.0, Stroke::new(2.0, a), StrokeKind::Inside);
        }
        let galley = painter.layout_no_wrap(
            host.title(&panel),
            egui::TextStyle::Body.resolve(&ctx.global_style()),
            colors.text_active,
        );
        let at = pos + vec2(12.0, 12.0);
        let label = Align2::LEFT_TOP.anchor_size(at, galley.size()).expand(4.0);
        painter.rect_filled(label, 3.0, colors.tab_bar);
        painter.galley(label.min + vec2(4.0, 4.0), galley, colors.text_active);

        if ctx.input(|i| i.pointer.any_released()) {
            if let Some(hit) = hit
                && layout.move_panel(&panel, hit.target).is_ok()
            {
                events.push(DockEvent::Moved(panel));
            }
            self.drag = None;
        }
    }
}

#[cfg(test)]
mod tests;
