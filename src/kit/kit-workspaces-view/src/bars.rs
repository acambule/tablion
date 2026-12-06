//! Small drawn symbols: the character "×" and others are missing in the fonts.

use kit_app::egui::{Color32, Painter, Rect, Stroke, pos2, vec2};
use kit_workspaces::Split;

fn hover_fill(p: &Painter, rect: Rect, hovered: bool, fill: Color32) {
    if hovered {
        p.rect_filled(rect, 3.0, fill);
    }
}

pub fn cross(p: &Painter, rect: Rect, hovered: bool, color: Color32, fill: Color32) {
    hover_fill(p, rect, hovered, fill);
    let c = rect.center();
    let d = 3.5;
    let s = Stroke::new(1.2, color);
    p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], s);
    p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], s);
}

pub fn plus(p: &Painter, rect: Rect, hovered: bool, color: Color32, fill: Color32) {
    hover_fill(p, rect, hovered, fill);
    let c = rect.center();
    let d = 4.5;
    let s = Stroke::new(1.3, color);
    p.line_segment([c + vec2(-d, 0.0), c + vec2(d, 0.0)], s);
    p.line_segment([c + vec2(0.0, -d), c + vec2(0.0, d)], s);
}

/// A downward chevron.
pub fn chevron(p: &Painter, rect: Rect, hovered: bool, color: Color32, fill: Color32) {
    hover_fill(p, rect, hovered, fill);
    let c = rect.center();
    let s = Stroke::new(1.3, color);
    p.line_segment([c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0)], s);
    p.line_segment([c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)], s);
}

/// A pin: a head and a needle.
pub fn pin(p: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    p.circle_filled(c + vec2(0.0, -2.0), 3.0, color);
    p.line_segment(
        [c + vec2(0.0, 1.0), c + vec2(0.0, 5.0)],
        Stroke::new(1.2, color),
    );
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
