//! The arithmetic of the view, without drawing: where panes go and which tabs fit.

use kit_app::egui::{Rect, pos2};
use kit_workspaces::Split;

/// Space between panes.
pub const GAP: f32 = 1.0;
pub const TAB_MIN: f32 = 56.0;
pub const TAB_MAX: f32 = 180.0;

/// The areas of the shown panes, in slot order, inside `area`.
pub fn pane_rects(area: Rect, split: Split) -> Vec<Rect> {
    let (cols, rows) = match split {
        Split::One => (1, 1),
        Split::Two => (2, 1),
        Split::Four => (2, 2),
    };
    let w = (area.width() - GAP * (cols - 1) as f32) / cols as f32;
    let h = (area.height() - GAP * (rows - 1) as f32) / rows as f32;
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            let min = pos2(
                area.min.x + c as f32 * (w + GAP),
                area.min.y + r as f32 * (h + GAP),
            );
            out.push(Rect::from_min_max(min, pos2(min.x + w, min.y + h)));
        }
    }
    out
}

/// Which tabs are drawn and how wide, for tabs of the given wanted widths in `available` space.
/// Tabs shrink evenly, down to [`TAB_MIN`]. If even that is too much, only as many as fit are
/// drawn, and the active one is always among them. Returns `(index, width)` in order.
pub fn plan_tabs(wanted: &[f32], active: Option<usize>, available: f32) -> Vec<(usize, f32)> {
    let n = wanted.len();
    if n == 0 || available <= 0.0 {
        return Vec::new();
    }
    let wanted: Vec<f32> = wanted.iter().map(|w| w.clamp(TAB_MIN, TAB_MAX)).collect();
    let total: f32 = wanted.iter().sum();
    if total <= available {
        return wanted.into_iter().enumerate().collect();
    }
    let fit = ((available / TAB_MIN).floor() as usize).max(1);
    if n > fit {
        let mut shown: Vec<usize> = (0..fit).collect();
        if let Some(a) = active.filter(|a| *a < n && *a >= fit)
            && let Some(last) = shown.last_mut()
        {
            *last = a;
        }
        let each = (available / shown.len() as f32).min(TAB_MAX);
        return shown.into_iter().map(|i| (i, each)).collect();
    }
    // Scale evenly; tabs that are already short keep their width.
    let mut widths = wanted.clone();
    for _ in 0..4 {
        let sum: f32 = widths.iter().sum();
        if sum <= available + 0.01 {
            break;
        }
        let over = sum - available;
        let flexible: f32 = widths.iter().map(|w| w - TAB_MIN).sum();
        if flexible <= 0.0 {
            break;
        }
        for w in &mut widths {
            *w -= over * (*w - TAB_MIN) / flexible;
        }
    }
    widths.into_iter().enumerate().collect()
}
