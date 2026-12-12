//! The custom title bar (as in VS Code): menu, title and window buttons in one bar that the
//! application draws itself. Moving the window, maximizing and closing are done here; what the
//! menu entries do is the business of the application (they only queue commands).

use egui::{
    Align2, Color32, Id, Rect, Sense, Stroke, TextureId, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};
use kit_commands::menu::Menu;

use crate::menubar::{BURGER, BurgerEntry, Commands, burger_menu, menu_bar};
use crate::window::{is_maximized, toggle_maximized};

/// Height of the title bar in points.
pub const HEIGHT: f32 = 36.0;
const BUTTON_WIDTH: f32 = 46.0;
/// Edge length of the logo in points.
const LOGO_SIZE: f32 = 22.0;
/// Room to the left of the menu for the logo.
const LOGO_SLOT: f32 = 38.0;
/// Room to the left of the menu without a logo.
const NO_LOGO_SLOT: f32 = 8.0;

/// The colors of the title bar.
#[derive(Clone, Copy, Debug)]
pub struct TitleColors {
    pub background: Color32,
    pub foreground: Color32,
    /// The text color while the window is not the active one.
    pub inactive_foreground: Color32,
}

impl TitleColors {
    /// Colors derived from the egui visuals, until a theme sets its own.
    pub fn from_visuals(v: &egui::Visuals) -> Self {
        Self {
            background: v.panel_fill,
            foreground: v.widgets.noninteractive.fg_stroke.color,
            inactive_foreground: v.weak_text_color(),
        }
    }
}

/// What the title bar shows.
pub struct TitleBar<'a> {
    /// The window title, centered between menu and buttons and shortened if needed.
    pub title: &'a str,
    pub menus: &'a [Menu],
    /// Show the menu (setting `window.menuBar`); false for a ribbon-only window.
    pub show_menu: bool,
    /// The entries of the burger menu at the left of the bar, if the window has one here.
    pub burger: Option<&'a [BurgerEntry]>,
    /// The logo at the left edge, if there is one.
    pub logo: Option<TextureId>,
    /// The colors; `None` takes them from the egui visuals.
    pub colors: Option<TitleColors>,
}

/// Where the controls were in the last frame (for tests and for hit tests of other parts).
#[derive(Clone, Copy, Debug)]
pub struct TitleRects {
    pub bar: Rect,
    pub title: Rect,
    pub minimize: Rect,
    pub maximize: Rect,
    pub close: Rect,
}

/// What happened in the title bar.
#[derive(Clone, Copy, Debug)]
pub struct TitleBarOutput {
    pub rects: TitleRects,
    /// The close button was clicked. The application decides (it may ask about unsaved work) and
    /// then sends `ViewportCommand::Close`.
    pub close_requested: bool,
}

#[derive(Clone, Copy)]
enum Control {
    Minimize,
    Maximize { maximized: bool },
    Close,
}

impl TitleBar<'_> {
    fn colors(&self, ui: &Ui) -> TitleColors {
        self.colors
            .unwrap_or_else(|| TitleColors::from_visuals(ui.visuals()))
    }

    /// Draws the bar as a top panel of exactly [`HEIGHT`] without margins, spanning the window.
    pub fn show_panel(&self, ui: &mut Ui, cmds: &mut Commands<'_>) -> TitleBarOutput {
        let colors = self.colors(ui);
        let frame = egui::Frame::new().fill(colors.background);
        egui::Panel::top("kit_title_bar")
            .exact_size((ui.text_style_height(&egui::TextStyle::Body) + 12.0).max(HEIGHT))
            .frame(frame)
            .show(ui, |ui| self.show(ui, cmds))
            .inner
    }

    /// Draws the bar into `ui`, which should be exactly [`HEIGHT`] high and as wide as the window.
    pub fn show(&self, ui: &mut Ui, cmds: &mut Commands<'_>) -> TitleBarOutput {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        // The text is dimmed while the window is not the active one.
        let colors = self.colors(ui);
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let text_color = if focused {
            colors.foreground
        } else {
            colors.inactive_foreground
        };
        {
            // Menu buttons and their text take their color from the widget visuals.
            let widgets = &mut ui.visuals_mut().widgets;
            for w in [&mut widgets.noninteractive, &mut widgets.inactive] {
                w.fg_stroke.color = text_color;
            }
        }

        // Dragging and double click on the whole bar; what comes later (menu, buttons) lies on top.
        let drag = ui.interact(rect, Id::new("kit_title_drag"), Sense::click_and_drag());
        if drag.double_clicked() {
            toggle_maximized(&ctx);
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        // Window buttons on the right.
        let maximized = is_maximized(&ctx);
        let button = |i: f32| {
            Rect::from_min_size(
                pos2(rect.max.x - BUTTON_WIDTH * (i + 1.0), rect.min.y),
                vec2(BUTTON_WIDTH, rect.height()),
            )
        };
        let (close, maximize, minimize) = (button(0.0), button(1.0), button(2.0));
        let mut close_requested = false;
        for (r, kind, id) in [
            (minimize, Control::Minimize, "kit_title_min"),
            (maximize, Control::Maximize { maximized }, "kit_title_max"),
            (close, Control::Close, "kit_title_close"),
        ] {
            let response = ui.interact(r, Id::new(id), Sense::click());
            paint_control(ui, r, kind, &response, text_color);
            if response.clicked() {
                match kind {
                    Control::Minimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                    Control::Maximize { .. } => toggle_maximized(&ctx),
                    Control::Close => close_requested = true,
                }
            }
        }

        // Logo on the left.
        let slot = match self.logo {
            Some(texture) => {
                let logo_rect = Rect::from_center_size(
                    pos2(rect.min.x + LOGO_SLOT / 2.0 + 2.0, rect.center().y),
                    vec2(LOGO_SIZE, LOGO_SIZE),
                );
                ui.painter().image(
                    texture,
                    logo_rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                LOGO_SLOT
            }
            None => NO_LOGO_SLOT,
        };

        // Burger and menu on the left.
        let mut left = rect.min.x + slot;
        if let Some(entries) = self.burger {
            let area = Rect::from_min_max(pos2(left, rect.min.y), pos2(minimize.min.x, rect.max.y));
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(area)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    burger_menu(ui, cmds, entries);
                },
            );
            left += BURGER + 4.0;
        }
        let mut menu_right = left + 8.0;
        if self.show_menu {
            let menu_rect =
                Rect::from_min_max(pos2(left, rect.min.y), pos2(minimize.min.x, rect.max.y));
            let mut used_right = menu_rect.min.x;
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(menu_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| used_right = used_right.max(menu_bar(ui, self.menus, cmds)),
            );
            menu_right = used_right + 12.0;
        }

        // Title in the room between menu and buttons, centered and shortened.
        let free = Rect::from_min_max(
            pos2(menu_right, rect.min.y),
            pos2(minimize.min.x - 8.0, rect.max.y),
        );
        if free.width() > 40.0 {
            let painter = ui.painter_at(free);
            let color = text_color.gamma_multiply(0.8);
            let galley = painter.layout(
                self.title.to_owned(),
                egui::TextStyle::Body.resolve(ui.style()),
                color,
                free.width(),
            );
            let at = Align2::CENTER_CENTER.align_size_within_rect(galley.size(), free);
            painter.galley(at.min, galley, color);
        }

        TitleBarOutput {
            rects: TitleRects {
                bar: rect,
                title: free,
                minimize,
                maximize,
                close,
            },
            close_requested,
        }
    }
}

/// Draws a window button (the characters "–", "□" and "×" are missing in the fonts).
fn paint_control(ui: &Ui, rect: Rect, kind: Control, response: &egui::Response, color: Color32) {
    let close = matches!(kind, Control::Close);
    let mut fg = color;
    if response.hovered() {
        let fill = if close {
            fg = Color32::WHITE;
            Color32::from_rgb(0xe8, 0x11, 0x23)
        } else {
            ui.visuals().widgets.hovered.bg_fill
        };
        ui.painter().rect_filled(rect, 0.0, fill);
    }
    let stroke = Stroke::new(1.2, fg);
    let c = rect.center();
    let p = ui.painter();
    let d = 5.0;
    match kind {
        Control::Minimize => {
            p.hline(c.x - d..=c.x + d, c.y + 2.0, stroke);
        }
        Control::Maximize { maximized: false } => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(2.0 * d, 2.0 * d)),
                0.0,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Control::Maximize { maximized: true } => {
            let side = vec2(2.0 * d - 2.0, 2.0 * d - 2.0);
            let back = Rect::from_center_size(c + vec2(1.5, -1.5), side);
            let front = Rect::from_center_size(c + vec2(-1.0, 1.5), side);
            p.rect_stroke(back, 0.0, stroke, egui::StrokeKind::Middle);
            p.rect_filled(front, 0.0, ui.visuals().panel_fill);
            p.rect_stroke(front, 0.0, stroke, egui::StrokeKind::Middle);
        }
        Control::Close => {
            p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], stroke);
            p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], stroke);
        }
    }
}
