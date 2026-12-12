//! While a menu or a dropdown is open, nothing behind it reacts to the pointer: a click beside it
//! only closes it, as menus of the desktop do.
//!
//! egui lets the pointer through to what lies behind a popup. An unseen area between the popup and
//! the rest takes it instead. A modal dialog needs no help by itself, but a dropdown in it does:
//! then the area lies directly above the dialog. A click on the area gives the keyboard back to
//! what had it, which egui takes away on any press beside it.

use eframe::egui::{self, Order, Rect, Sense};

/// Covers what lies behind an open popup, from the height `top` downwards (a menu bar above it
/// stays free, so that the pointer can move from one menu to the next). Call it once a frame.
pub(crate) fn popup_shield(ctx: &egui::Context, top: f32) {
    let had_keyboard = egui::Id::new("kit_popup_shield_focus");
    let was_open = egui::Id::new("kit_popup_shield_open");
    let open = egui::Popup::is_any_open(ctx);
    // The frame in which the popup closes still needs the area: it is the one with the click.
    if !open && !ctx.data(|d| d.get_temp::<bool>(was_open).unwrap_or(false)) {
        ctx.data_mut(|d| d.remove::<egui::Id>(had_keyboard));
        return;
    }
    ctx.data_mut(|d| d.insert_temp(was_open, open));
    // Noted while no button is down: a press has already taken the keyboard away.
    if !ctx.input(|i| i.pointer.any_down() || i.pointer.any_released())
        && let Some(id) = ctx.memory(|m| m.focused())
    {
        ctx.data_mut(|d| d.insert_temp(had_keyboard, id));
    }
    let modal = ctx.memory(|m| m.top_modal_layer());
    let mut rect = ctx.content_rect();
    let order = match modal {
        // The dialog covers the menu bar already.
        Some(_) => Order::Foreground,
        None => {
            rect = Rect::from_min_max(egui::pos2(rect.min.x, top.max(rect.min.y)), rect.max);
            Order::Middle
        }
    };
    let shield = egui::Area::new(egui::Id::new(("kit_popup_shield", order)))
        .order(order)
        .fixed_pos(rect.min)
        .fade_in(false)
        .show(ctx, |ui| {
            // Not focusable: the keyboard stays with what had it.
            ui.allocate_exact_size(rect.size(), Sense::CLICK | Sense::DRAG)
                .1
        });
    if (shield.inner.clicked() || shield.inner.drag_stopped())
        && let Some(id) = ctx.data(|d| d.get_temp::<egui::Id>(had_keyboard))
    {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    if let Some(modal) = modal {
        ctx.set_sublayer(modal, shield.response.layer_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, PointerButton, Pos2, RawInput, pos2, vec2};

    const BEHIND: Pos2 = pos2(20.0, 20.0);

    /// What the button behind saw in a frame.
    #[derive(Default, Debug)]
    struct Seen {
        hovered: bool,
        clicked: bool,
        covered_free: bool,
    }

    /// One frame: a button at the top left (in a dialog, if `modal`) and a popup beside it.
    fn frame(ctx: &Context, events: Vec<Event>, modal: bool) -> Seen {
        let mut seen = Seen::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
            events,
            ..Default::default()
        };
        ctx.run_ui(input, |ui| {
            let content = |ui: &mut egui::Ui, seen: &mut Seen| {
                let response = ui.add_sized([200.0, 40.0], egui::Button::new("behind"));
                // What has the keyboard, like a list.
                let typed = ui.interact(
                    Rect::from_min_size(pos2(0.0, 350.0), vec2(10.0, 10.0)),
                    egui::Id::new("typed"),
                    Sense::focusable_noninteractive(),
                );
                typed.widget_info(|| egui::WidgetInfo::new(egui::WidgetType::Other));
                seen.hovered = response.hovered();
                seen.clicked = response.clicked();
                seen.covered_free = ui.rect_contains_pointer(response.rect);
                response
            };
            if modal {
                egui::Modal::new(egui::Id::new("dialog")).show(ui.ctx(), |ui| {
                    content(ui, &mut seen);
                });
            } else {
                content(ui, &mut seen);
            }
            egui::Popup::new(
                egui::Id::new("popup"),
                ui.ctx().clone(),
                pos2(400.0, 300.0),
                ui.layer_id(),
            )
            .open_memory(None)
            .show(|ui| {
                ui.label("menu");
            });
            popup_shield(ui.ctx(), 0.0);
        })
        .textures_delta
        .clear();
        seen
    }

    fn check(modal: bool) {
        let ctx = Context::default();
        // Where the button is: in a dialog it lies in the middle.
        frame(&ctx, vec![], modal);
        let at = if modal { pos2(300.0, 200.0) } else { BEHIND };
        let moved = || vec![Event::PointerMoved(at)];
        for _ in 0..3 {
            frame(&ctx, moved(), modal);
        }
        assert!(frame(&ctx, moved(), modal).hovered, "free without a popup");

        let typed = egui::Id::new("typed");
        ctx.memory_mut(|m| m.request_focus(typed));
        egui::Popup::open_id(&ctx, egui::Id::new("popup"));
        for _ in 0..3 {
            frame(&ctx, moved(), modal);
        }
        let seen = frame(&ctx, moved(), modal);
        assert!(!seen.hovered && !seen.covered_free, "{seen:?}");

        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let press = frame(&ctx, vec![button(true)], modal);
        let release = frame(&ctx, vec![button(false)], modal);
        assert!(
            !press.clicked && !release.clicked,
            "the click stays in front"
        );
        frame(&ctx, vec![], modal);
        assert!(!egui::Popup::is_any_open(&ctx), "and closes the popup");
        assert_eq!(ctx.memory(|m| m.focused()), Some(typed));
    }

    #[test]
    fn a_popup_keeps_the_window_behind_it_still() {
        check(false);
    }

    #[test]
    fn a_popup_in_a_dialog_keeps_the_dialog_still() {
        check(true);
    }
}
