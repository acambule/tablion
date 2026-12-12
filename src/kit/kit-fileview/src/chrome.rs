//! What the table and the tiles have in common beyond the entries: the tip of an entry, the
//! state of a folder that is being read or cannot be read, the hover colour.

use kit_app::egui::{self, Align2, Color32, Rect, Ui, vec2};
use kit_app::{t, tf};
use kit_fs::{FolderTree, LoadError, Row, Status};

use crate::format::{date_text, kind_text, size_text};

/// The text of a reason why a folder could not be read.
pub(crate) fn error_text(error: &LoadError) -> String {
    match error {
        LoadError::NotFound => t("table.error.not_found").to_owned(),
        LoadError::PermissionDenied => t("table.error.permission").to_owned(),
        LoadError::TimedOut => t("table.error.timed_out").to_owned(),
        LoadError::Rejected(_) => t("table.error.rejected").to_owned(),
        LoadError::Failed(text) => tf("table.error.failed", &[("text", text)]),
        LoadError::Panicked(_) => t("table.error.internal").to_owned(),
    }
}

/// The content of the tip over an entry.
pub(crate) fn row_tip(ui: &mut Ui, row: &Row) {
    ui.label(egui::RichText::new(&row.label).strong());
    ui.label(kind_text(row));
    if let Some(size) = row.size {
        ui.label(size_text(size));
    }
    if let Some(time) = row.modified {
        ui.label(date_text(time));
    }
}

/// A line above the list for a folder that could not be read or only in part. `true` if the
/// user asks to try again.
pub(crate) fn banner(ui: &mut Ui, tree: &FolderTree) -> bool {
    let root = tree.root();
    let key = match tree.status(root) {
        Status::Failed => "table.failed",
        Status::Incomplete => "table.incomplete",
        Status::Ready | Status::Loading => return false,
    };
    let reason = tree.error(root).map(error_text).unwrap_or_default();
    let mut retry = false;
    let visuals = ui.visuals();
    egui::Frame::new()
        .fill(visuals.warn_fg_color.gamma_multiply(0.18))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(t(key));
                if !reason.is_empty() {
                    ui.weak(reason);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    retry = ui.button(t("table.retry")).clicked();
                });
            });
        });
    retry
}

/// What is shown in the middle of an empty list: the reading, or that there is nothing.
pub(crate) fn empty_state(ui: &mut Ui, view: Rect, tree: &FolderTree) {
    let status = tree.status(tree.root());
    let top = view.center_top() + vec2(0.0, 28.0);
    if status == Status::Loading {
        let spinner = Rect::from_center_size(top, vec2(18.0, 18.0));
        ui.put(spinner, egui::Spinner::new().size(18.0));
        ui.painter().text(
            top + vec2(0.0, 18.0),
            Align2::CENTER_TOP,
            t("table.loading"),
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
        return;
    }
    // The banner says why a folder cannot be read; the list itself only says it is empty.
    let key = if status == Status::Failed {
        return;
    } else {
        "table.empty"
    };
    ui.painter().text(
        top,
        Align2::CENTER_TOP,
        t(key),
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().weak_text_color(),
    );
}

/// The colour under a row or tile the pointer is over, if it is not selected.
pub(crate) fn hover_fill(ui: &Ui) -> Color32 {
    ui.visuals()
        .widgets
        .hovered
        .weak_bg_fill
        .gamma_multiply(0.7)
}

/// Whether the pointer is over `rect` and over the visible part of the list.
pub(crate) fn pointer_over(ui: &Ui, rect: Rect) -> bool {
    ui.input(|i| i.pointer.hover_pos())
        .is_some_and(|p| rect.contains(p) && ui.clip_rect().contains(p))
}
