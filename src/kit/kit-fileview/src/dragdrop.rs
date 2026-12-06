//! The part of dragging that table and grid share: starting a drag with the selected entries,
//! offering the folder under the pointer as a place to drop, and marking it.

use std::path::Path;

use kit_app::egui::{self, Rect, Ui};
use kit_dnd::{Item, Offer, Payload};
use kit_fs::{Kind, Link, Row};

/// How near to the edge of the list the pointer scrolls it, and how fast at most (points per
/// frame at 60 frames a second).
const EDGE: f32 = 28.0;
const MAX_STEP: f32 = 16.0;

pub(crate) fn item_of(row: &Row) -> Item {
    Item {
        path: row.path.clone(),
        ident: row.ident,
        is_dir: row.kind == Kind::Dir,
    }
}

/// Starts dragging these entries.
pub(crate) fn begin<'a>(ctx: &egui::Context, rows: impl Iterator<Item = &'a Row>) {
    kit_dnd::begin(
        ctx,
        Payload {
            items: rows.map(item_of).collect(),
        },
    );
}

/// What the pointer is over.
pub(crate) struct Over {
    /// A folder entry (else the folder the list shows).
    pub on_row: bool,
    pub ok: bool,
}

/// Offers the folder under the pointer: the entry if it is a folder, else the shown folder.
pub(crate) fn offer(ctx: &egui::Context, row: Option<&Row>, root: &Path) -> Over {
    if let Some(row) = row.filter(|r| r.kind == Kind::Dir) {
        let device = match row.link {
            // The identity is the one of the link, not of the folder it leads to.
            Link::None => row.ident.map(|(d, _)| d),
            _ => None,
        };
        let ok = kit_dnd::offer(
            ctx,
            Offer {
                folder: row.path.clone(),
                label: row.label.clone(),
                device,
            },
        );
        return Over { on_row: true, ok };
    }
    let label = root.file_name().map_or_else(
        || root.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let ok = kit_dnd::offer(
        ctx,
        Offer {
            folder: root.to_owned(),
            label,
            device: None,
        },
    );
    Over { on_row: false, ok }
}

/// Marks the place that would take the drop: the entry, or a frame around the list.
pub(crate) fn mark(ui: &Ui, view: Rect, row: Option<Rect>, ok: bool) {
    let visuals = ui.visuals();
    let accent = if ok {
        visuals.selection.bg_fill
    } else {
        egui::Color32::from_rgb(0xd9, 0x53, 0x4f)
    };
    let painter = ui.painter_at(view);
    match row {
        Some(rect) => {
            painter.rect_filled(rect, 3.0, accent.gamma_multiply(0.35));
            painter.rect_stroke(
                rect.shrink(0.5),
                3.0,
                egui::Stroke::new(1.5, accent),
                egui::StrokeKind::Inside,
            );
        }
        None => {
            painter.rect_stroke(
                view.shrink(1.0),
                2.0,
                egui::Stroke::new(2.0, accent),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// How far to scroll this frame (negative: up or left) because the pointer is near the edge of
/// the list while entries are dragged. `along_y`: the list scrolls vertically.
pub(crate) fn edge_scroll(ui: &Ui, view: Rect, along_y: bool) -> f32 {
    let Some(p) = kit_dnd::pointer(ui.ctx()) else {
        return 0.0;
    };
    if !view.contains(p) {
        return 0.0;
    }
    let (pos, min, max) = if along_y {
        (p.y, view.min.y, view.max.y)
    } else {
        (p.x, view.min.x, view.max.x)
    };
    let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1) * 60.0;
    if pos < min + EDGE {
        -MAX_STEP * dt * ((min + EDGE - pos) / EDGE).clamp(0.1, 1.0)
    } else if pos > max - EDGE {
        MAX_STEP * dt * ((pos - (max - EDGE)) / EDGE).clamp(0.1, 1.0)
    } else {
        0.0
    }
}
