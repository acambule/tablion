//! The small symbols of the bars.

use kit_app::egui::{Color32, Painter, Rect, Stroke, pos2, vec2};
use kit_workspaces::Split;

fn hover_fill(p: &Painter, rect: Rect, hovered: bool, fill: Color32) {
    if hovered {
        p.rect_filled(rect, 3.0, fill);
    }
}

pub fn cross(p: &Painter, rect: Rect, hovered: bool, color: Color32, fill: Color32) {
    hover_fill(p, rect, hovered, fill);
    kit_icons::icon_at(p, "tab.close", rect.center(), 14.0, color);
}

pub fn plus(p: &Painter, rect: Rect, hovered: bool, color: Color32, fill: Color32) {
    hover_fill(p, rect, hovered, fill);
    kit_icons::icon_at(p, "add", rect.center(), 16.0, color);
}

/// A downward chevron.
pub fn chevron(p: &Painter, rect: Rect, hovered: bool, color: Color32, fill: Color32) {
    hover_fill(p, rect, hovered, fill);
    kit_icons::icon_at(p, "tree.chevronDown", rect.center(), 16.0, color);
}

/// The sign of a pinned tab.
pub fn pin(p: &Painter, rect: Rect, color: Color32) {
    kit_icons::icon_at(p, "tab.pinned", rect.center(), 14.0, color);
}

/// The picture of a split: a frame, divided as the split is.
pub fn split(p: &Painter, rect: Rect, kind: Split, active: bool, color: Color32, fill: Color32) {
    if active {
        p.rect_filled(rect, 3.0, fill);
    }
    let r = Rect::from_center_size(rect.center(), vec2(12.0, 10.0));
    let s = Stroke::new(1.2, color);
    p.rect_stroke(r, 1.0, s, kit_app::egui::StrokeKind::Inside);
    match kind {
        Split::One => {}
        Split::Two => {
            p.line_segment(
                [pos2(r.center().x, r.min.y), pos2(r.center().x, r.max.y)],
                s,
            );
        }
        Split::Four => {
            p.line_segment(
                [pos2(r.center().x, r.min.y), pos2(r.center().x, r.max.y)],
                s,
            );
            p.line_segment(
                [pos2(r.min.x, r.center().y), pos2(r.max.x, r.center().y)],
                s,
            );
        }
    }
}
