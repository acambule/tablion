//! The color an icon can have of its own.
//!
//! A color is stored as text, `"#rrggbb"`; empty means none, and the icon takes the color of the
//! text around it. Only icons of one gray color can be tinted, colored pictures keep theirs.

use kit_app::egui::{self, Color32, CornerRadius, Sense, Stroke, StrokeKind, Ui, vec2};
use kit_app::t;

/// The colors offered beside the free choice: readable on light and on dark grounds.
const PALETTE: [&str; 8] = [
    "#e5534b", "#e0823d", "#c9a227", "#3fa45b", "#2aa3a3", "#3b8eea", "#9a6dd7", "#d95f9f",
];
const SWATCH: f32 = 20.0;

/// The color stored as `color`; `fallback` if there is none or it cannot be read.
pub fn color_of(color: &str, fallback: Color32) -> Color32 {
    Color32::from_hex(color).unwrap_or(fallback)
}

/// The row for choosing a color: none, the offered ones and a free one.
pub(crate) fn color_row(ui: &mut Ui, color: &mut String) {
    ui.horizontal(|ui| {
        ui.label(t("iconpicker.color"))
            .on_hover_text(t("iconpicker.color.hint"));
        if ui
            .selectable_label(color.is_empty(), t("iconpicker.color.default"))
            .clicked()
        {
            color.clear();
        }
        for offered in PALETTE {
            if swatch(ui, offered, color == offered).clicked() {
                offered.clone_into(color);
            }
        }
        ui.add_space(4.0);
        let now = color_of(color, ui.visuals().text_color());
        let mut rgb = [now.r(), now.g(), now.b()];
        let custom = ui
            .color_edit_button_srgb(&mut rgb)
            .on_hover_text(t("iconpicker.color.custom"));
        if custom.changed() {
            let [r, g, b] = rgb;
            *color = format!("#{r:02x}{g:02x}{b:02x}");
        }
    });
}

fn swatch(ui: &mut Ui, color: &str, chosen: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(SWATCH, SWATCH), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, chosen, color));
    if ui.is_rect_visible(rect) {
        let visuals = ui.visuals();
        let fill = color_of(color, visuals.text_color());
        let stroke = if chosen {
            Stroke::new(2.0, visuals.strong_text_color())
        } else if response.hovered() || response.has_focus() {
            Stroke::new(1.0, visuals.strong_text_color())
        } else {
            Stroke::NONE
        };
        ui.painter().rect(
            rect.shrink(1.0),
            CornerRadius::same(4),
            fill,
            stroke,
            StrokeKind::Outside,
        );
    }
    response
}
