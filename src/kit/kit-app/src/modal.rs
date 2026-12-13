//! The building blocks of every dialog: the window over a dimmed frame (which the user can
//! resize, if wanted), the title row, the action bar and the buttons. Nothing here knows a
//! particular dialog; the dialogs use it, and so do crates and applications of their own.

use eframe::egui;
use kit_i18n::t;

/// The space between the edge of a dialog and its content.
pub(crate) const PADDING: i8 = 16;
/// The space a resizable dialog keeps from the edges of the window.
const WINDOW_GAP: f32 = 36.0;

/// The height of a [`push_button`].
const HEIGHT: f32 = 32.0;

/// The border of a [`push_button`], a gray that shows on light and on dark surfaces.
fn border() -> egui::Color32 {
    egui::Color32::from_gray(128).gamma_multiply(0.55)
}

/// A button of a dialog or a form: at least 80 by 32, with a border and rounded corners, the
/// label in the middle. Menus, lists and tool bars keep the plain button of egui.
pub fn push_button<'a>(label: impl Into<egui::WidgetText>) -> PushButton<'a> {
    let label: egui::WidgetText = label.into();
    let button = egui::Button::new((egui::Atom::grow(), label, egui::Atom::grow()))
        .min_size(egui::vec2(80.0, HEIGHT))
        .corner_radius(5);
    PushButton {
        button,
        border: None,
    }
}

/// A [`push_button`] with a small picture before its label.
pub(crate) fn push_button_with_icon<'a>(
    icon: Option<egui::TextureId>,
    color: egui::Color32,
    label: &'a str,
) -> PushButton<'a> {
    let mut atoms = egui::Atoms::new(egui::Atom::grow());
    if let Some(icon) = icon {
        let size = egui::vec2(ICON_SIZE, ICON_SIZE);
        atoms.push_right(egui::Image::new((icon, size)).tint(color));
    }
    atoms.push_right(label);
    atoms.push_right(egui::Atom::grow());
    let button = egui::Button::new(atoms)
        .min_size(egui::vec2(90.0, HEIGHT))
        .corner_radius(5);
    PushButton {
        button,
        border: None,
    }
}

/// What [`push_button`] gives. It keeps its size under the pointer: egui works out the space
/// inside a button from the border of the color theme, so the border is set there and not on
/// the button.
pub struct PushButton<'a> {
    button: egui::Button<'a>,
    /// The border of the button that stands out.
    border: Option<egui::Color32>,
}

impl PushButton<'_> {
    /// The button the dialog is for: filled and bordered in the color of the selection.
    pub(crate) fn primary(mut self, selection: egui::Color32) -> Self {
        self.button = self.button.fill(selection.gamma_multiply(0.45));
        self.border = Some(selection);
        self
    }
}

impl egui::Widget for PushButton<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let before = ui.visuals().widgets.clone();
        let strong = ui.visuals().selection.bg_fill;
        let widgets = &mut ui.visuals_mut().widgets;
        for (look, color) in [
            (&mut widgets.noninteractive, border()),
            (&mut widgets.inactive, border()),
            (&mut widgets.hovered, strong),
            (&mut widgets.active, strong),
            (&mut widgets.open, strong),
        ] {
            look.bg_stroke = egui::Stroke::new(1.0, self.border.unwrap_or(color));
            look.expansion = 0.0;
        }
        // egui places the content of a button by the layout around it, which would put it at
        // the top of the button in most. Padding that fills the height puts it in the middle.
        let padding = ui.spacing().button_padding;
        let content = ui
            .text_style_height(&egui::TextStyle::Button)
            .max(ICON_SIZE);
        ui.spacing_mut().button_padding.y = ((HEIGHT - content) / 2.0).max(padding.y);
        let response = ui.add(self.button);
        ui.spacing_mut().button_padding = padding;
        ui.visuals_mut().widgets = before;
        response
    }
}

/// The picture of the close button, from the icons of the kit.
fn close_icon(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let pixels = (ICON_SIZE * ctx.pixels_per_point()).round().max(1.0) as u32;
    let id = egui::Id::new(("kit_dialog_close", pixels));
    if let Some(icon) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(id)) {
        return Some(icon);
    }
    let raster = kit_icons::render(kit_icons::svg("window.close")?, pixels).ok()?;
    let size = [raster.size, raster.size];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &raster.rgba);
    let icon = ctx.load_texture("kit_dialog_close", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(id, icon.clone()));
    Some(icon)
}

/// Icons are drawn at the size they are designed for.
const ICON_SIZE: f32 = 16.0;
/// The height of the row with icon, title and close button.
const HEADER_HEIGHT: f32 = 24.0;

fn icon_id() -> egui::Id {
    egui::Id::new("kit_dialog_icon")
}

/// The picture at the left of the title of every dialog, usually the icon of the application.
pub fn set_dialog_icon(ctx: &egui::Context, icon: egui::TextureHandle) {
    ctx.data_mut(|data| data.insert_temp(icon_id(), icon));
}

/// The first row of a dialog: icon at the left, title in the middle, close button at the
/// right, and a line below. `true` if the close button was clicked. The width of the dialog
/// has to be set before.
pub fn dialog_header(ui: &mut egui::Ui, title: &str) -> bool {
    let size = egui::vec2(ui.available_width(), HEADER_HEIGHT);
    let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let square = egui::vec2(HEADER_HEIGHT, HEADER_HEIGHT);
    let icon: Option<egui::TextureHandle> = ui.ctx().data(|data| data.get_temp(icon_id()));
    if let Some(icon) = icon {
        let place = egui::Rect::from_min_size(row.min, square);
        egui::Image::new((icon.id(), square)).paint_at(ui, place);
    }
    let text = egui::RichText::new(title).heading();
    let middle = row.shrink2(egui::vec2(HEADER_HEIGHT + 8.0, 0.0));
    ui.put(middle, egui::Label::new(text).truncate());

    let place = egui::Rect::from_min_size(egui::pos2(row.max.x - square.x, row.min.y), square);
    let close = ui.interact(place, ui.id().with("close"), egui::Sense::click());
    close.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, t("common.close"))
    });
    let visuals = ui.style().interact(&close);
    if close.hovered() || close.has_focus() {
        ui.painter().rect_filled(place, 4.0, visuals.weak_bg_fill);
    }
    let color = visuals.fg_stroke.color;
    if let Some(icon) = close_icon(ui.ctx()) {
        let size = egui::vec2(ICON_SIZE, ICON_SIZE);
        egui::Image::new((icon.id(), size))
            .tint(color)
            .paint_at(ui, egui::Rect::from_center_size(place.center(), size));
    }
    ui.separator();
    close.clicked()
}

/// The last part of a dialog: a line, then the buttons with the same space on every side as
/// the dialog has around its content. The buttons stand at the right; `add` adds them from
/// right to left, so the one for leaving the dialog comes first.
pub fn action_bar<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let gap = f32::from(PADDING);
    let spacing = ui.spacing().item_spacing.y;
    ui.add_space((gap / 2.0 - spacing).max(0.0));
    let size = egui::vec2(ui.available_width(), 1.0);
    let (line, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(line.x_range(), line.center().y, stroke);
    ui.add_space((gap - spacing).max(0.0));
    let size = egui::vec2(ui.available_width(), 32.0);
    let layout = egui::Layout::right_to_left(egui::Align::Min).with_main_wrap(true);
    ui.allocate_ui_with_layout(size, layout, add).inner
}

/// A dialog in the middle of the window, with the inner padding every dialog has. A click beside
/// it does nothing: a dialog is left with its buttons or with Escape, so that nothing typed in it
/// is lost by a stray click.
pub fn modal(ctx: &egui::Context, id: &'static str) -> Modal {
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(PADDING);
    let id = egui::Id::new(id);
    Modal {
        id,
        inner: egui::Modal::new(id).frame(frame),
        size: None,
    }
}

/// See [`modal`].
pub struct Modal {
    id: egui::Id,
    inner: egui::Modal,
    /// The wanted and the smallest size of a dialog the user can resize.
    size: Option<(egui::Vec2, egui::Vec2)>,
}

impl Modal {
    /// Gives the dialog a size the user can change with a grip in its lower right corner:
    /// `size` is the one wanted, `min` the smallest the grip allows. In a small window the
    /// dialog is smaller than both. The content reads its size from `ui.max_rect()`.
    ///
    /// The dialog does not remember anything: a change is reported in
    /// [`ModalResponse::resized`], to be given as `size` from the next frame on.
    #[must_use]
    pub fn resizable(mut self, size: egui::Vec2, min: egui::Vec2) -> Self {
        self.size = Some((size, min));
        self
    }

    /// Draws the dialog over a dimmed window.
    pub fn show<T>(
        self,
        ctx: &egui::Context,
        content: impl FnOnce(&mut egui::Ui) -> T,
    ) -> ModalResponse<T> {
        let Self { id, inner, size } = self;
        let mut resized = None;
        let shown = inner.show(ctx, |ui| {
            let Some((wanted, min)) = size else {
                return content(ui);
            };
            let room = room(ui.ctx(), 2.0 * WINDOW_GAP);
            let size = wanted.max(min).min(room);
            ui.set_width(size.x);
            ui.set_height(size.y);
            let result = content(ui);
            resized = resize_grip(ui, id, size, min.min(room), room);
            result
        });
        ModalResponse {
            inner: shown.inner,
            is_top_modal: shown.is_top_modal,
            any_popup_open: shown.any_popup_open,
            response: shown.response,
            resized,
        }
    }
}

/// The size there is for a dialog that keeps `gap` in total from the edges of the window.
pub(crate) fn room(ctx: &egui::Context, gap: f32) -> egui::Vec2 {
    ctx.content_rect().size() - egui::vec2(gap, gap)
}

/// The grip in the padding at the lower right corner; the new size while it is dragged.
fn resize_grip(
    ui: &mut egui::Ui,
    id: egui::Id,
    size: egui::Vec2,
    min: egui::Vec2,
    max: egui::Vec2,
) -> Option<egui::Vec2> {
    let padding = f32::from(PADDING);
    let place = egui::Rect::from_min_size(ui.min_rect().max, egui::vec2(padding, padding));
    let grip = ui.interact(place, id.with("resize"), egui::Sense::drag());
    let visuals = ui.style().interact(&grip);
    let stroke = egui::Stroke::new(1.0, visuals.fg_stroke.color);
    let corner = place.max - egui::vec2(3.0, 3.0);
    for length in [4.0, 8.0, 12.0] {
        let ends = [
            corner - egui::vec2(length, 0.0),
            corner - egui::vec2(0.0, length),
        ];
        ui.painter().line_segment(ends, stroke);
    }
    if grip.hovered() || grip.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
    }
    let start_id = id.with("resize_start");
    if grip.drag_started() {
        ui.data_mut(|data| data.insert_temp(start_id, size));
    }
    if !grip.dragged() {
        return None;
    }
    let start: egui::Vec2 = ui.data(|data| data.get_temp(start_id))?;
    let (from, to) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
    // The dialog stays in the middle, so it grows on both sides: twice the way of the pointer
    // keeps the corner under it.
    let new = (start + 2.0 * (to? - from?)).max(min).min(max);
    (new != size).then(|| {
        ui.ctx().request_repaint();
        new
    })
}

/// What became of a dialog in this frame.
pub struct ModalResponse<T> {
    /// What the content returned.
    pub inner: T,
    /// No other dialog lies above this one.
    pub is_top_modal: bool,
    any_popup_open: bool,
    response: egui::Response,
    /// The size the user has just given a [resizable](Modal::resizable) dialog.
    pub resized: Option<egui::Vec2>,
}

impl<T> ModalResponse<T> {
    /// Whether the user asked to leave the dialog: with Escape (which first closes an open
    /// dropdown), or because the content called `ui.close()`.
    pub fn should_close(&self) -> bool {
        // A closure, so that Escape is taken only by the dialog on top.
        let escape = || {
            self.response
                .ctx
                .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        };
        self.response.should_close() || (self.is_top_modal && !self.any_popup_open && escape())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rectangle of the button and of its label, with the pointer at `pointer`, in a
    /// layout that puts things at the top (like the action bar).
    fn drawn(pointer: egui::Pos2) -> (egui::Rect, egui::Rect) {
        let ctx = egui::Context::default();
        let mut button = egui::Rect::NOTHING;
        let mut label = egui::Rect::NOTHING;
        for frame in 0..4 {
            let input = egui::RawInput {
                events: vec![egui::Event::PointerMoved(pointer)],
                time: Some(f64::from(frame)),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let layout = egui::Layout::right_to_left(egui::Align::Min);
                ui.with_layout(layout, |ui| {
                    button = ui.add(push_button("Close")).rect;
                });
            });
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape {
                    label = text.galley.rect.translate(text.pos.to_vec2());
                }
            }
            output.textures_delta.clear();
        }
        (button, label)
    }

    #[test]
    fn a_button_has_its_label_in_the_middle_and_stays_in_place_under_the_pointer() {
        let away = drawn(egui::pos2(900.0, 900.0));
        let over = drawn(away.0.center());
        assert_eq!(over, away);
        let (button, label) = away;
        assert_eq!(button.height(), HEIGHT);
        let off = label.center() - button.center();
        assert!(off.x.abs() <= 1.0 && off.y.abs() <= 1.0, "{off:?}");
    }
}

#[cfg(test)]
mod modal_tests {
    use super::*;
    use eframe::egui::{Context, Event, Key, PointerButton, Pos2, RawInput, pos2, vec2};

    fn frame(ctx: &Context, events: Vec<Event>) -> bool {
        let mut left = false;
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            let shown = modal(ui.ctx(), "dialog").show(ui.ctx(), |ui| {
                ui.label("content");
            });
            left = shown.should_close();
        })
        .textures_delta
        .clear();
        left
    }

    #[test]
    fn a_click_beside_a_dialog_does_not_leave_it_but_escape_does() {
        let ctx = Context::default();
        let beside = pos2(5.0, 5.0);
        for _ in 0..3 {
            frame(&ctx, vec![Event::PointerMoved(beside)]);
        }
        let button = |pressed| Event::PointerButton {
            pos: beside,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        assert!(!frame(&ctx, vec![button(true)]));
        assert!(!frame(&ctx, vec![button(false)]));
        assert!(!frame(&ctx, vec![]));
        let escape = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        assert!(frame(&ctx, vec![escape]));
    }
}

#[cfg(test)]
mod resize_tests {
    use super::*;
    use eframe::egui::{Context, Event, PointerButton, Pos2, RawInput, Rect, Vec2, pos2, vec2};

    const MIN: Vec2 = vec2(200.0, 100.0);

    /// One frame of a resizable dialog; its size is kept in `size`. Where the content is.
    fn frame(ctx: &Context, size: &mut Vec2, events: Vec<Event>) -> Rect {
        let mut content = Rect::NOTHING;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            let shown = modal(ui.ctx(), "dialog")
                .resizable(*size, MIN)
                .show(ui.ctx(), |ui| content = ui.max_rect());
            if let Some(new) = shown.resized {
                *size = new;
            }
        })
        .textures_delta
        .clear();
        content
    }

    /// Drags the grip by `way` and gives the size afterwards.
    fn dragged(way: Vec2) -> Vec2 {
        let ctx = Context::default();
        let mut size = vec2(400.0, 300.0);
        let mut content = Rect::NOTHING;
        for _ in 0..3 {
            content = frame(&ctx, &mut size, vec![]);
        }
        assert_eq!(content.size(), size);
        let grip = content.max + Vec2::splat(f32::from(PADDING) / 2.0);
        let button = |pos: Pos2, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&ctx, &mut size, vec![Event::PointerMoved(grip)]);
        frame(&ctx, &mut size, vec![button(grip, true)]);
        for part in [0.5, 1.0] {
            frame(
                &ctx,
                &mut size,
                vec![Event::PointerMoved(grip + part * way)],
            );
        }
        frame(&ctx, &mut size, vec![button(grip + way, false)]);
        for _ in 0..2 {
            content = frame(&ctx, &mut size, vec![]);
        }
        assert_eq!(content.size(), size);
        assert!(
            (content.center() - pos2(500.0, 400.0)).length() < 2.0,
            "{content:?}"
        );
        size
    }

    #[test]
    fn the_grip_makes_a_dialog_larger_and_smaller_within_its_limits() {
        assert_eq!(dragged(vec2(50.0, 20.0)), vec2(500.0, 340.0));
        assert_eq!(dragged(vec2(-50.0, -20.0)), vec2(300.0, 260.0));
        assert_eq!(dragged(vec2(-400.0, -400.0)), MIN);
        let largest = vec2(1000.0, 800.0) - Vec2::splat(2.0 * WINDOW_GAP);
        assert_eq!(dragged(vec2(900.0, 900.0)), largest);
    }
}
