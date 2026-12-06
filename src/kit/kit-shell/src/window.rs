//! Window frame handling for a window without the decorations of the window manager: the
//! application moves, resizes, maximizes and closes the window itself.

use egui::{Context, CursorIcon, Id, Pos2, Rect, ResizeDirection, Stroke, ViewportCommand};

/// Width of the strip at the window edge in which the size is changed.
const EDGE: f32 = 5.0;
/// Edge length of the corners in which the size is changed diagonally.
const CORNER: f32 = 12.0;

/// Which window edge or corner is at this position? `None` in the interior.
pub fn resize_direction(rect: Rect, p: Pos2) -> Option<ResizeDirection> {
    if !rect.contains(p) {
        return None;
    }
    let (left, right) = (p.x - rect.min.x, rect.max.x - p.x);
    let (top, bottom) = (p.y - rect.min.y, rect.max.y - p.y);
    let (w, e, n, s) = (left < EDGE, right < EDGE, top < EDGE, bottom < EDGE);
    // Corners: inside an edge strip and near a corner.
    if (n && left < CORNER) || (w && top < CORNER) {
        Some(ResizeDirection::NorthWest)
    } else if (n && right < CORNER) || (e && top < CORNER) {
        Some(ResizeDirection::NorthEast)
    } else if (s && left < CORNER) || (w && bottom < CORNER) {
        Some(ResizeDirection::SouthWest)
    } else if (s && right < CORNER) || (e && bottom < CORNER) {
        Some(ResizeDirection::SouthEast)
    } else if w {
        Some(ResizeDirection::West)
    } else if e {
        Some(ResizeDirection::East)
    } else if n {
        Some(ResizeDirection::North)
    } else if s {
        Some(ResizeDirection::South)
    } else {
        None
    }
}

/// The mouse cursor for resizing in a direction.
pub fn cursor_for(dir: ResizeDirection) -> CursorIcon {
    match dir {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    }
}

pub fn is_maximized(ctx: &Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

pub fn toggle_maximized(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ctx)));
}

pub fn is_fullscreen(ctx: &Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

pub fn toggle_fullscreen(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!is_fullscreen(ctx)));
}

/// What was last told the window, so that commands are sent only when something changes.
#[derive(Default)]
pub struct WindowSync {
    decorations: Option<bool>,
    title: Option<String>,
}

impl WindowSync {
    /// Brings the window title and the decorations of the window manager in line with what is
    /// wanted. With a custom title bar the window manager draws no frame.
    pub fn sync(&mut self, ctx: &Context, title: &str, custom_title_bar: bool) {
        if self.title.as_deref() != Some(title) {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.to_owned()));
            self.title = Some(title.to_owned());
        }
        let decorations = !custom_title_bar;
        if self.decorations != Some(decorations) {
            ctx.send_viewport_cmd(ViewportCommand::Decorations(decorations));
            self.decorations = Some(decorations);
        }
    }
}

/// Resizing at the window edges while the window has no frame of the window manager and is neither
/// maximized nor full screen; plus a fine border around the window. Does nothing with `custom`
/// false.
pub fn edges(ctx: &Context, custom: bool) {
    if !custom || is_maximized(ctx) || is_fullscreen(ctx) {
        return;
    }
    let rect = ctx.content_rect();
    let border = ctx
        .global_style()
        .visuals
        .widgets
        .noninteractive
        .bg_stroke
        .color;
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        Id::new("kit_shell_window_border"),
    ))
    .rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    if let Some(dir) = resize_direction(rect, p) {
        ctx.set_cursor_icon(cursor_for(dir));
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}
