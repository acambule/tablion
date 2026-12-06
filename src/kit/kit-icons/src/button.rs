//! A button that shows an icon: for tool bars and the small controls of a pane.

use egui::{Pos2, Rect, Response, Sense, Ui, pos2, vec2};

use crate::IconManager;

/// The side of a button in points.
pub const BUTTON: f32 = 26.0;
/// The side of the icon in a button.
pub const GLYPH: f32 = 16.0;

/// Draws the icon `name` around `center`, `size` points wide, in the colour of the text unless
/// `color` says otherwise. Nothing is drawn for a name that does not exist.
pub fn paint_icon(
    ui: &Ui,
    icons: &mut IconManager,
    name: &str,
    center: Pos2,
    size: f32,
    color: egui::Color32,
) {
    if let Some(texture) = icons.texture(ui.ctx(), name, size) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let rect = Rect::from_center_size(center, vec2(size, size));
        ui.painter().image(texture, rect, uv, color);
    }
}

/// A square button with an icon and a tip. `checked` shows it as switched on, a button that is
/// not `enabled` is dimmed and does not react.
pub fn icon_button(
    ui: &mut Ui,
    icons: &mut IconManager,
    name: &str,
    tip: &str,
    enabled: bool,
    checked: bool,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(BUTTON, BUTTON), sense);
    let visuals = ui.visuals();
    if enabled && (response.hovered() || response.has_focus()) {
        ui.painter()
            .rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
    } else if checked {
        ui.painter()
            .rect_filled(rect, 4.0, visuals.widgets.inactive.weak_bg_fill);
    }
    let color = if !enabled {
        visuals.weak_text_color().gamma_multiply(0.6)
    } else if checked {
        visuals.selection.bg_fill
    } else {
        visuals.text_color()
    };
    paint_icon(ui, icons, name, rect.center(), GLYPH, color);
    response.on_hover_text(tip)
}
