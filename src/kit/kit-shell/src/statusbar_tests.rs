use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

use super::statusbar::{HEIGHT, StatusItem, StatusItems, StatusSide as S};
use super::*;

const WINDOW: egui::Vec2 = vec2(1000.0, 600.0);

fn items() -> StatusItems {
    let mut items = StatusItems::default();
    items.set(StatusItem::new("message", S::Left).text("Ready"));
    items.set(StatusItem::new("mode", S::Left).text("Mode").order(-1));
    items.set(
        StatusItem::new("bottom", S::Right)
            .text("Panel")
            .command("app.toggleBottomPanel")
            .tooltip("Toggle the bottom panel"),
    );
    items.set(
        StatusItem::new("language", S::Right)
            .text("English")
            .command("app.switchLanguage")
            .order(5),
    );
    items
}

struct Harness {
    ctx: Context,
    items: StatusItems,
    out: StatusOutput,
}

impl Harness {
    fn new(items: StatusItems) -> Self {
        Self {
            ctx: Context::default(),
            items,
            out: StatusOutput::default(),
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            events,
            ..Default::default()
        };
        let Self { ctx, items, out } = self;
        let mut output = ctx.run_ui(input, |ui| {
            let bar = StatusBar {
                items,
                colors: StatusColors::from_visuals(ui.visuals()),
            };
            *out = bar.show_panel(ui);
        });
        output.textures_delta.clear();
    }

    fn rect(&self, id: &str) -> Rect {
        self.out
            .rects
            .iter()
            .find(|(k, _)| k == id)
            .unwrap_or_else(|| panic!("no item {id}: {:?}", self.out.rects))
            .1
    }

    fn click(&mut self, at: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
    }
}

#[test]
fn items_are_ordered_by_number_then_registration_and_split_by_side() {
    let items = items();
    let ids = |side| {
        items
            .side(side)
            .iter()
            .map(|i| i.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(S::Left), ["mode", "message"]);
    assert_eq!(ids(S::Right), ["bottom", "language"]);
}

#[test]
fn setting_replaces_in_place_and_removing_drops_the_item() {
    let mut items = items();
    items.set(StatusItem::new("message", S::Left).text("Saved"));
    assert_eq!(items.get("message").unwrap().text, "Saved");
    assert_eq!(items.side(S::Left).len(), 2);
    items.remove("message");
    assert!(items.get("message").is_none());
}

#[test]
fn a_hidden_item_disappears_unless_it_is_important() {
    let mut items = items();
    items.set(StatusItem::new("keep", S::Left).text("!").important(true));
    items.set_hidden("message", true);
    items.set_hidden("keep", true);
    let shown: Vec<_> = items.side(S::Left).iter().map(|i| i.id.clone()).collect();
    assert_eq!(shown, ["mode", "keep"]);
    items.set_hidden("message", false);
    assert_eq!(items.side(S::Left).len(), 3);
    items.set_hidden_ids(["mode".to_owned()]);
    assert!(items.side(S::Left).iter().all(|i| i.id != "mode"));
}

#[test]
fn the_bar_sits_at_the_bottom_with_left_items_left_and_right_items_right() {
    let mut h = Harness::new(items());
    h.frame(vec![]);
    h.frame(vec![]);
    let (mode, message) = (h.rect("mode"), h.rect("message"));
    let (bottom, language) = (h.rect("bottom"), h.rect("language"));
    assert!((HEIGHT - 1.5..=HEIGHT).contains(&mode.height()), "{mode:?}");
    assert!(mode.max.y <= WINDOW.y + 0.5 && mode.min.y >= WINDOW.y - HEIGHT - 1.0);
    assert!(mode.min.x < 20.0, "left items start at the left edge");
    assert!(
        mode.max.x <= message.min.x + 0.5,
        "in order, without overlap"
    );
    assert!(
        language.max.x > WINDOW.x - 20.0,
        "right items end at the right edge"
    );
    assert!(bottom.max.x <= language.min.x + 0.5);
}

#[test]
fn clicking_an_item_with_a_command_reports_it() {
    let mut h = Harness::new(items());
    h.frame(vec![]);
    h.frame(vec![]);
    h.click(h.rect("language").center());
    assert_eq!(h.out.clicked.as_deref(), Some("app.switchLanguage"));
}

#[test]
fn plain_text_items_do_not_report_clicks() {
    let mut h = Harness::new(items());
    h.frame(vec![]);
    h.frame(vec![]);
    h.click(h.rect("message").center());
    assert_eq!(h.out.clicked, None);
}

#[test]
fn an_empty_bar_still_draws() {
    let mut h = Harness::new(StatusItems::default());
    h.frame(vec![]);
    h.frame(vec![]);
    assert!(h.out.rects.is_empty());
}
