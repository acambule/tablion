//! The activity bar: the narrow column of icons at the left or right window edge. A click on a
//! view icon shows or hides that view in the primary sidebar; other icons run a command (the gear
//! for the settings). The bar moves to the other side by right click or by dragging.

use egui::{
    Align2, Color32, LayerId, Order, Rect, Sense, Stroke, TextureId, Ui, Visuals, pos2, vec2,
};
use kit_i18n::t;

use crate::side::{BarSide, side_at};

/// Width of the bar.
pub const WIDTH: f32 = 48.0;
const ICON: f32 = 24.0;

/// What a click on an item does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    /// Shows the view with the item's id in the primary sidebar.
    View,
    /// Runs a command.
    Command(String),
}

/// An icon of the bar.
#[derive(Clone, Debug)]
pub struct ActivityItem {
    pub id: String,
    /// The tooltip, already translated and with the shortcut.
    pub title: String,
    /// The icon; without one the first letter of the id is shown.
    pub icon: Option<TextureId>,
    pub kind: ItemKind,
}

impl ActivityItem {
    pub fn view(id: &str, title: impl Into<String>) -> Self {
        Self {
            id: id.to_owned(),
            title: title.into(),
            icon: None,
            kind: ItemKind::View,
        }
    }

    pub fn command(id: &str, command: &str, title: impl Into<String>) -> Self {
        Self {
            id: id.to_owned(),
            title: title.into(),
            icon: None,
            kind: ItemKind::Command(command.to_owned()),
        }
    }
}

/// The colors of the bar.
#[derive(Clone, Copy, Debug)]
pub struct ActivityColors {
    pub background: Color32,
    pub foreground: Color32,
    pub inactive: Color32,
    pub active_border: Color32,
}

impl ActivityColors {
    /// Colors derived from the egui visuals, until a theme sets its own.
    pub fn from_visuals(visuals: &Visuals) -> Self {
        Self {
            background: visuals.extreme_bg_color,
            foreground: visuals.strong_text_color(),
            inactive: visuals.weak_text_color(),
            active_border: visuals.selection.bg_fill,
        }
    }
}

/// What happened in the bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActivityEvent {
    /// A view item was clicked.
    View(String),
    /// A command item was clicked.
    Command(String),
    /// The bar is to move to this side (menu or dragging).
    Move(BarSide),
}

/// The result of drawing the bar.
#[derive(Clone, Debug, Default)]
pub struct ActivityOutput {
    pub event: Option<ActivityEvent>,
    /// Where the items and the menu entries were (for tests).
    pub rects: Vec<(String, Rect)>,
}

/// The bar to draw.
pub struct ActivityBar<'a> {
    /// Items from the top.
    pub top: &'a [ActivityItem],
    /// Items from the bottom (the first one is the lowest).
    pub bottom: &'a [ActivityItem],
    /// The view shown in the sidebar, `None` when the sidebar is closed.
    pub active: Option<&'a str>,
    pub side: BarSide,
    pub colors: ActivityColors,
}

impl ActivityBar<'_> {
    /// Draws the bar into the space `ui` has left and reports what happened.
    pub fn show(&self, ui: &mut Ui) -> ActivityOutput {
        let mut out = ActivityOutput::default();
        let full = ui.available_rect_before_wrap();
        ui.painter().rect_filled(full, 0.0, self.colors.background);
        let mut responses = vec![ui.interact(
            full,
            egui::Id::new("kit_activity_bg"),
            Sense::click_and_drag(),
        )];
        let mut clicked = None;
        let placed = self
            .top
            .iter()
            .enumerate()
            .map(|(i, item)| (item, full.min.y + WIDTH * i as f32))
            .chain(
                self.bottom
                    .iter()
                    .enumerate()
                    .map(|(i, item)| (item, full.max.y - WIDTH * (i + 1) as f32)),
            );
        for (item, top) in placed {
            let response = self.item(ui, item, top, full, &mut out.rects);
            if response.clicked() {
                clicked = Some(match &item.kind {
                    ItemKind::View => ActivityEvent::View(item.id.clone()),
                    ItemKind::Command(c) => ActivityEvent::Command(c.clone()),
                });
            }
            responses.push(response);
        }

        // Right click: choose the side.
        let mut moved = None;
        for response in &responses {
            kit_icons::context_menu(response, |ui| {
                for side in [BarSide::Left, BarSide::Right] {
                    let entry = ui.selectable_label(self.side == side, t(side.menu_key()));
                    out.rects.push((format!("menu:{}", side.id()), entry.rect));
                    if entry.clicked() {
                        moved = Some(ActivityEvent::Move(side));
                        ui.close();
                    }
                }
            });
        }

        // Dragging: show one half of the window as the target; move there on release.
        let window = ui.ctx().content_rect();
        let pointer = ui.ctx().pointer_latest_pos();
        if responses.iter().any(|r| r.dragged())
            && let Some(p) = pointer
        {
            let target = side_at(p.x, window);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            let zone = match target {
                BarSide::Left => {
                    Rect::from_min_size(pos2(window.min.x, full.min.y), vec2(WIDTH, full.height()))
                }
                BarSide::Right => Rect::from_min_size(
                    pos2(window.max.x - WIDTH, full.min.y),
                    vec2(WIDTH, full.height()),
                ),
            };
            let accent = self.colors.active_border;
            let painter = ui.ctx().layer_painter(LayerId::new(
                Order::Foreground,
                egui::Id::new("kit_activity_drop"),
            ));
            painter.rect_filled(
                zone,
                0.0,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 70),
            );
            painter.rect_stroke(
                zone,
                0.0,
                Stroke::new(2.0, accent),
                egui::StrokeKind::Inside,
            );
            out.rects.push((format!("drop:{}", target.id()), zone));
        }
        if responses.iter().any(|r| r.drag_stopped())
            && let Some(p) = pointer
        {
            let target = side_at(p.x, window);
            if target != self.side {
                moved = Some(ActivityEvent::Move(target));
            }
        }
        out.event = moved.or(clicked);
        out
    }

    fn item(
        &self,
        ui: &mut Ui,
        item: &ActivityItem,
        top: f32,
        full: Rect,
        rects: &mut Vec<(String, Rect)>,
    ) -> egui::Response {
        let rect = Rect::from_min_size(pos2(full.min.x, top), vec2(full.width(), WIDTH));
        let response = ui
            .interact(
                rect,
                egui::Id::new(("kit_activity", &item.id)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&item.title);
        rects.push((item.id.clone(), rect));
        let is_active = item.kind == ItemKind::View && self.active == Some(item.id.as_str());
        let color = if is_active || response.hovered() {
            self.colors.foreground
        } else {
            self.colors.inactive
        };
        if is_active {
            // The stripe sits at the window edge of the bar.
            let stripe = match self.side {
                BarSide::Left => Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
                BarSide::Right => Rect::from_min_size(
                    pos2(rect.max.x - 2.0, rect.min.y),
                    vec2(2.0, rect.height()),
                ),
            };
            ui.painter()
                .rect_filled(stripe, 0.0, self.colors.active_border);
        }
        let icon_rect = Rect::from_center_size(rect.center(), vec2(ICON, ICON));
        match item.icon {
            Some(texture) => {
                ui.painter().image(
                    texture,
                    icon_rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    color,
                );
            }
            None => {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    item.id
                        .chars()
                        .next()
                        .unwrap_or('?')
                        .to_uppercase()
                        .to_string(),
                    egui::TextStyle::Heading.resolve(ui.style()),
                    color,
                );
            }
        }
        response
    }
}
