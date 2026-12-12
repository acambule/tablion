use kit_app::egui::{self, Color32, Context, CursorIcon, Id, LayerId, Order, TextStyle, vec2};
use kit_app::{t, tf};

use crate::{Action, Offer, Payload};

/// The hint next to the pointer: what is dragged, and what a drop here would do.
pub(crate) fn paint(
    ctx: &Context,
    payload: &Payload,
    offer: Option<&(Offer, bool)>,
    action: Action,
) {
    let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    draw(ctx, pos, payload, offer, action, false);
}

/// The same for files that another program drags over the window.
pub(crate) fn paint_external(
    ctx: &Context,
    offer: Option<&(Offer, bool)>,
    pos: Option<egui::Pos2>,
    action: Action,
) {
    if let Some(pos) = pos {
        draw(
            ctx,
            pos,
            &Payload { items: Vec::new() },
            offer,
            action,
            true,
        );
    }
}

fn draw(
    ctx: &Context,
    pos: egui::Pos2,
    payload: &Payload,
    offer: Option<&(Offer, bool)>,
    action: Action,
    external: bool,
) {
    let count = payload.items.len();
    let what = match payload.items.first() {
        None if external => t("dnd.external").to_owned(),
        Some(first) if count == 1 => first
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        _ => tf(
            if count == 1 {
                "dnd.items.one"
            } else {
                "dnd.items.other"
            },
            &[("count", &count.to_string())],
        ),
    };
    let (line, cursor, ok) = match offer {
        Some((offer, true)) => {
            let action = action.settle(&payload.items, offer.device);
            let key = match action {
                Action::Auto => "dnd.auto",
                Action::Copy => "dnd.copy",
                Action::Move => "dnd.move",
                Action::Link => "dnd.link",
            };
            let cursor = match action {
                Action::Copy => CursorIcon::Copy,
                Action::Link => CursorIcon::Alias,
                _ => CursorIcon::Grabbing,
            };
            (tf(key, &[("target", &offer.label)]), cursor, true)
        }
        Some((_, false)) => (t("dnd.refused").to_owned(), CursorIcon::NotAllowed, false),
        None => (String::new(), CursorIcon::Grabbing, true),
    };
    if !external {
        ctx.set_cursor_icon(cursor);
    }

    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("kit_dnd_hint")));
    let visuals = ctx.global_style().visuals.clone();
    let strong = painter.layout_no_wrap(
        what,
        TextStyle::Body.resolve(&ctx.global_style()),
        visuals.strong_text_color(),
    );
    let weak = (!line.is_empty()).then(|| {
        let color = if ok {
            visuals.text_color()
        } else {
            Color32::from_rgb(0xd9, 0x53, 0x4f)
        };
        painter.layout_no_wrap(line, TextStyle::Small.resolve(&ctx.global_style()), color)
    });
    let width = strong
        .size()
        .x
        .max(weak.as_ref().map_or(0.0, |w| w.size().x));
    let height = strong.size().y + weak.as_ref().map_or(0.0, |w| w.size().y + 2.0);
    let rect = egui::Rect::from_min_size(pos + vec2(16.0, 16.0), vec2(width, height)).expand(6.0);
    // Keep it on the screen.
    let screen = ctx.content_rect();
    let shift = vec2(
        (screen.max.x - rect.max.x).min(0.0),
        (screen.max.y - rect.max.y).min(0.0),
    );
    let rect = rect.translate(shift);
    painter.rect_filled(rect, 6.0, visuals.window_fill.gamma_multiply(0.96));
    painter.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(1.0, visuals.window_stroke.color),
        egui::StrokeKind::Inside,
    );
    let mut y = rect.min.y + 6.0;
    let x = rect.min.x + 6.0;
    let h = strong.size().y;
    painter.galley(egui::pos2(x, y), strong, visuals.strong_text_color());
    y += h + 2.0;
    if let Some(weak) = weak {
        painter.galley(egui::pos2(x, y), weak, visuals.text_color());
    }
}
