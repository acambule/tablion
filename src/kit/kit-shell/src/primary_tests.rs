use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

use super::*;

const WINDOW: egui::Vec2 = vec2(1000.0, 600.0);

fn items() -> (Vec<ActivityItem>, Vec<ActivityItem>) {
    (
        vec![
            ActivityItem::view("prompts", "Prompts"),
            ActivityItem::view("references", "References"),
        ],
        vec![ActivityItem::command(
            "settings",
            "app.settings",
            "Settings",
        )],
    )
}

struct Harness {
    ctx: Context,
    state: PrimaryState,
    side: BarSide,
    last: PrimaryOutput,
    events: Vec<ActivityEvent>,
}

impl Harness {
    fn new(side: BarSide) -> Self {
        crate::register_catalogs();
        Self {
            ctx: Context::default(),
            state: PrimaryState::default(),
            side,
            last: PrimaryOutput::default(),
            events: Vec::new(),
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            events,
            ..Default::default()
        };
        let (top, bottom) = items();
        let Self {
            ctx,
            state,
            side,
            last,
            events: seen,
        } = self;
        let mut output = ctx.run_ui(input, |ui| {
            let active = state.shown_view().map(str::to_owned);
            let bar = ActivityBar {
                top: &top,
                bottom: &bottom,
                active: active.as_deref(),
                side: *side,
                colors: ActivityColors::from_visuals(ui.visuals()),
            };
            *last = show_primary(ui, state, &bar, |ui, view| {
                ui.label(view);
            });
            egui::CentralPanel::default().show(ui, |_| {});
        });
        output.textures_delta.clear();
        if let Some(event) = last.event.clone() {
            if let ActivityEvent::Move(to) = event {
                *side = to;
            }
            seen.push(event);
        }
    }

    fn settle(&mut self) {
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn rect(&self, id: &str) -> Rect {
        self.last
            .rects
            .iter()
            .find(|(k, _)| k == id)
            .unwrap_or_else(|| panic!("no rect for {id}: {:?}", self.last.rects))
            .1
    }

    fn button(at: Pos2, pressed: bool, button: PointerButton) -> Event {
        Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click_with(&mut self, at: Pos2, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Self::button(at, true, button)]);
        self.frame(vec![Self::button(at, false, button)]);
        self.frame(vec![]);
    }

    fn click(&mut self, at: Pos2) {
        self.click_with(at, PointerButton::Primary);
    }
}

#[test]
fn state_clicking_the_shown_view_closes_the_sidebar_and_another_opens_it() {
    let mut s = PrimaryState::default();
    s.select("a");
    assert_eq!(s.shown_view(), Some("a"));
    s.select("a");
    assert_eq!(s.shown_view(), None);
    assert_eq!(s.view.as_deref(), Some("a"));
    s.select("b");
    assert_eq!(s.shown_view(), Some("b"));
    s.select("a");
    assert_eq!(s.shown_view(), Some("a"));
}

#[test]
fn state_width_stays_inside_the_limits_and_leaves_room_for_the_content() {
    let mut s = PrimaryState::default();
    assert_eq!(s.clamped_width(1000.0), primary::DEFAULT_WIDTH);
    s.width = 50.0;
    assert_eq!(s.clamped_width(1000.0), primary::MIN_WIDTH);
    s.width = 900.0;
    assert_eq!(
        s.clamped_width(1000.0),
        1000.0 - activity::WIDTH - primary::MIN_CENTER
    );
    // A tiny window never makes the limit smaller than the narrowest sidebar.
    assert_eq!(s.clamped_width(300.0), primary::MIN_WIDTH);
    s.bar_visible = false;
    assert_eq!(s.max_width(1000.0), 1000.0 - primary::MIN_CENTER);
}

#[test]
fn the_bar_sits_at_the_chosen_edge_with_the_sidebar_next_to_it() {
    let mut h = Harness::new(BarSide::Left);
    h.state.select("prompts");
    h.settle();
    let (bar, side) = (h.last.bar_rect.unwrap(), h.last.sidebar_rect.unwrap());
    assert_eq!(bar.min.x, 0.0);
    assert_eq!(bar.width(), activity::WIDTH);
    assert!((side.min.x - bar.max.x).abs() < 0.5, "{bar:?} {side:?}");

    let mut h = Harness::new(BarSide::Right);
    h.state.select("prompts");
    h.settle();
    let (bar, side) = (h.last.bar_rect.unwrap(), h.last.sidebar_rect.unwrap());
    assert_eq!(bar.max.x, WINDOW.x);
    assert!((side.max.x - bar.min.x).abs() < 0.5, "{bar:?} {side:?}");
}

#[test]
fn the_sidebar_keeps_its_width_however_narrow_its_content_is() {
    let mut h = Harness::new(BarSide::Left);
    h.state.select("prompts");
    h.settle();
    h.frame(vec![]);
    let width = h.last.sidebar_rect.unwrap().width();
    assert!(
        (width - primary::DEFAULT_WIDTH).abs() <= 1.5,
        "the content is one short label, the panel is {width} wide"
    );
    assert!((h.state.width - primary::DEFAULT_WIDTH).abs() <= 1.5);
}

#[test]
fn a_hidden_bar_or_sidebar_takes_no_room() {
    let mut h = Harness::new(BarSide::Left);
    h.state.select("prompts");
    h.state.toggle_bar();
    h.settle();
    assert!(h.last.bar_rect.is_none());
    assert_eq!(h.last.sidebar_rect.unwrap().min.x, 0.0);
    h.state.toggle_sidebar();
    h.settle();
    assert!(h.last.sidebar_rect.is_none());
}

#[test]
fn clicking_view_icons_switches_and_closes_the_sidebar() {
    let mut h = Harness::new(BarSide::Left);
    h.settle();
    assert_eq!(h.state.shown_view(), None);
    let prompts = h.rect("prompts").center();
    h.click(prompts);
    assert_eq!(h.state.shown_view(), Some("prompts"));
    assert!(h.events.contains(&ActivityEvent::View("prompts".into())));
    h.click(h.rect("references").center());
    assert_eq!(h.state.shown_view(), Some("references"));
    h.click(h.rect("references").center());
    assert_eq!(h.state.shown_view(), None);
}

#[test]
fn a_command_icon_reports_its_command_and_leaves_the_sidebar_alone() {
    let mut h = Harness::new(BarSide::Left);
    h.state.select("prompts");
    h.settle();
    let gear = h.rect("settings");
    assert!(
        gear.max.y > WINDOW.y - 1.0,
        "the gear sits at the bottom: {gear:?}"
    );
    h.click(gear.center());
    assert!(
        h.events
            .contains(&ActivityEvent::Command("app.settings".into()))
    );
    assert_eq!(h.state.shown_view(), Some("prompts"));
}

#[test]
fn the_context_menu_moves_the_bar() {
    let mut h = Harness::new(BarSide::Left);
    h.settle();
    h.click_with(h.rect("prompts").center(), PointerButton::Secondary);
    // The menu stays open after the click; its entries are known from the last frame.
    h.frame(vec![]);
    let entry = h.rect("menu:right");
    h.click(entry.center());
    assert!(h.events.contains(&ActivityEvent::Move(BarSide::Right)));
    h.settle();
    assert_eq!(h.last.bar_rect.unwrap().max.x, WINDOW.x);
}

#[test]
fn dragging_the_bar_to_the_other_half_moves_it() {
    let mut h = Harness::new(BarSide::Left);
    h.settle();
    let from = h.rect("references").center();
    let to = pos2(WINDOW.x - 20.0, 300.0);
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![Harness::button(from, true, PointerButton::Primary)]);
    h.frame(vec![Event::PointerMoved(pos2(from.x + 40.0, from.y))]);
    h.frame(vec![Event::PointerMoved(to)]);
    assert!(h.last.rects.iter().any(|(k, _)| k == "drop:right"));
    h.frame(vec![Harness::button(to, false, PointerButton::Primary)]);
    assert!(h.events.contains(&ActivityEvent::Move(BarSide::Right)));
    // A drag is not a click: the view did not change.
    assert_eq!(h.state.shown_view(), None);
}

#[test]
fn the_shell_catalogs_are_in_step() {
    assert!(kit_i18n::check_parity(EN, DE).is_empty());
    assert_eq!(BarSide::parse(" RIGHT "), BarSide::Right);
    assert_eq!(BarSide::parse("middle"), BarSide::Left);
    assert_eq!(BarSide::Left.other(), BarSide::Right);
}
