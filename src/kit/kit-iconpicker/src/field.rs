//! The button that shows a chosen icon and leads to choosing another one.

use kit_app::egui::{
    self, CornerRadius, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::color::color_of;
use crate::store::paint;

/// The side of [`icon_button`].
pub const ICON_BUTTON: f32 = 32.0;
const ICON: f32 = 18.0;
const BADGE: f32 = 14.0;

/// A square button showing the icon `value`, with a small pencil in its corner as the sign
/// that it can be changed. Without an icon it shows a faint plus. `hint` is shown under the
/// pointer and names the button. Open an [`IconPicker`](crate::IconPicker) when it is clicked.
pub fn icon_button(ui: &mut Ui, value: &str, hint: &str) -> Response {
    icon_button_in(ui, value, "", hint)
}

/// Like [`icon_button`], the icon in the color stored as `color` (see [`color_of`]).
pub fn icon_button_in(ui: &mut Ui, value: &str, color: &str, hint: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ICON_BUTTON, ICON_BUTTON), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, hint));
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let active = response.hovered() || response.has_focus();
        let border = if active {
            visuals.selection.bg_fill
        } else {
            visuals.widgets.noninteractive.bg_stroke.color
        };
        let round = CornerRadius::same(5);
        let fill = visuals.widgets.inactive.weak_bg_fill;
        let stroke = Stroke::new(1.0, border);
        ui.painter()
            .rect(rect, round, fill, stroke, StrokeKind::Inside);
        let square = Rect::from_center_size(rect.center(), vec2(ICON, ICON));
        if value.is_empty() {
            kit_icons::icon_at(
                ui.painter(),
                "add",
                square.center(),
                ICON,
                visuals.weak_text_color(),
            );
        } else {
            paint(ui, value, square, color_of(color, visuals.text_color()));
        }
        // The pencil sits over the lower right corner, on its own round ground.
        let corner = pos2(rect.right() - 3.0, rect.bottom() - 3.0);
        let ground = if active {
            visuals.selection.bg_fill
        } else {
            visuals.widgets.hovered.bg_fill
        };
        ui.painter().circle_filled(corner, BADGE / 2.0, ground);
        kit_icons::icon_at(
            ui.painter(),
            "path.edit",
            corner,
            BADGE - 4.0,
            visuals.strong_text_color(),
        );
    }
    response.on_hover_text(hint)
}
