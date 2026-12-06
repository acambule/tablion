//! Files dragged over tabs and groups: a tab or a group chip takes them into the folder it
//! shows, and a tab or group that is hovered for a moment comes to the front, so that files can
//! be dropped into a place that is not shown.

use std::path::PathBuf;

use kit_app::egui::{self, Rect, Ui};

use crate::view::WorkspacesView;

/// How long the pointer rests on a tab until it is shown.
const DWELL: f64 = 0.7;

impl WorkspacesView {
    /// Call for every tab and group chip while it is drawn. `target` is the folder it shows, if
    /// it shows one; `hidden` is whether activating it makes sense (it is not shown now).
    /// Returns `true` once the pointer has rested on it long enough: activate it.
    pub(crate) fn file_drop(
        &mut self,
        ui: &Ui,
        rect: Rect,
        key: (u8, u64),
        target: Option<(PathBuf, String)>,
        hidden: bool,
    ) -> bool {
        let ctx = ui.ctx();
        if !kit_dnd::is_active(ctx) {
            return false;
        }
        let over = kit_dnd::pointer(ctx).is_some_and(|p| rect.contains(p));
        if !over {
            if self.dwell.is_some_and(|(k, _)| k == key) {
                self.dwell = None;
            }
            return false;
        }
        if let Some((folder, label)) = target {
            let ok = kit_dnd::offer(
                ctx,
                kit_dnd::Offer {
                    folder,
                    label,
                    device: None,
                },
            );
            let accent = if ok {
                ui.visuals().selection.bg_fill
            } else {
                egui::Color32::from_rgb(0xd9, 0x53, 0x4f)
            };
            ui.painter()
                .rect_filled(rect, 3.0, accent.gamma_multiply(0.35));
            ui.painter().rect_stroke(
                rect,
                3.0,
                egui::Stroke::new(1.5, accent),
                egui::StrokeKind::Inside,
            );
        }
        if !hidden {
            return false;
        }
        let now = ui.input(|i| i.time);
        match self.dwell {
            Some((k, since)) if k == key => {
                if now - since >= DWELL {
                    self.dwell = None;
                    return true;
                }
            }
            _ => self.dwell = Some((key, now)),
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        false
    }
}
