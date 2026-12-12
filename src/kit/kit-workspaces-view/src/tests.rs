use kit_app::egui::{
    self, Context, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2,
};
use kit_workspaces::{Place, Slot, Split, Tab, TabId, WorkspaceId, Workspaces};

use crate::layout::{TAB_MIN, pane_rects, plan_tabs};
use crate::*;

const WINDOW: egui::Vec2 = vec2(1200.0, 700.0);

type W = Workspaces<String>;

struct Host;

impl ViewHost<String> for Host {
    fn tab_title(&self, tab: &Tab<String>) -> String {
        tab.data.clone()
    }

    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _g: WorkspaceId,
        _s: Slot,
        tab: &Tab<String>,
        _f: bool,
    ) {
        ui.label(format!("content of {}", tab.data));
    }
}

struct Harness {
    ctx: Context,
    ws: W,
    view: WorkspacesView,
    events: Vec<Event>,
    /// Draws the bar of groups on its own before the panes.
    bar_outside: bool,
}

impl Harness {
    fn new(ws: W) -> Self {
        let mut h = Self {
            ctx: Context::default(),
            ws,
            view: WorkspacesView::default(),
            events: Vec::new(),
            bar_outside: false,
        };
        h.settle();
        h
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            events,
            ..Default::default()
        };
        let Self {
            ctx,
            ws,
            view,
            events: seen,
            bar_outside,
        } = self;
        let mut output = ctx.run_ui(input, |ui| {
            let colors = ViewColors::from_visuals(ui.visuals());
            if *bar_outside {
                seen.extend(view.show_group_bar(ui, ws, &mut Host, &colors));
            }
            seen.extend(view.show(ui, ws, &mut Host, &colors));
        });
        output.textures_delta.clear();
    }

    fn settle(&mut self) {
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn mouse(at: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(&mut self, at: Pos2) {
        self.frame(vec![egui::Event::PointerMoved(at)]);
        self.frame(vec![Self::mouse(at, true)]);
        self.frame(vec![Self::mouse(at, false)]);
        self.frame(vec![]);
    }

    fn drag(&mut self, from: Pos2, to: Pos2, release: bool) {
        self.frame(vec![egui::Event::PointerMoved(from)]);
        self.frame(vec![Self::mouse(from, true)]);
        self.frame(vec![egui::Event::PointerMoved(from + (to - from) * 0.5)]);
        self.frame(vec![egui::Event::PointerMoved(to)]);
        self.frame(vec![]);
        if release {
            self.frame(vec![Self::mouse(to, false)]);
            self.frame(vec![]);
        }
    }

    fn pane(&self, slot: u8) -> &PaneGeo {
        self.view
            .geometry
            .panes
            .iter()
            .find(|p| p.slot == Slot(slot))
            .expect("pane drawn")
    }

    fn tab(&self, id: TabId) -> Rect {
        self.view
            .geometry
            .panes
            .iter()
            .flat_map(|p| &p.tabs)
            .find(|(t, _)| *t == id)
            .expect("tab drawn")
            .1
    }

    fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }
}

fn at(group: WorkspaceId, slot: u8, index: usize) -> Place {
    Place {
        group,
        slot: Slot(slot),
        index,
    }
}

/// One group with tabs a, b, c in pane 0.
fn state() -> (W, WorkspaceId, [TabId; 3]) {
    let mut w = W::new("Main", "");
    let g = w.active_id();
    let a = w.open_tab(at(g, 0, 0), "a".into()).unwrap();
    let b = w.open_tab(at(g, 0, 1), "b".into()).unwrap();
    let c = w.open_tab(at(g, 0, 2), "c".into()).unwrap();
    (w, g, [a, b, c])
}

#[test]
fn panes_fill_the_area_without_overlap() {
    let area = Rect::from_min_size(pos2(0.0, 30.0), vec2(1000.0, 600.0));
    assert_eq!(pane_rects(area, Split::One), [area]);
    for split in [Split::Two, Split::Four] {
        let rects = pane_rects(area, split);
        assert_eq!(rects.len(), split.count());
        for (i, a) in rects.iter().enumerate() {
            assert!(area.contains_rect(*a));
            for b in &rects[i + 1..] {
                assert!(!a.intersects(*b));
            }
        }
    }
    let four = pane_rects(area, Split::Four);
    assert!(four[1].min.x > four[0].max.x && four[2].min.y > four[0].max.y);
}

#[test]
fn tabs_shrink_then_overflow_and_the_active_one_stays_visible() {
    let wanted = [150.0; 4];
    assert_eq!(plan_tabs(&wanted, Some(0), 1000.0).len(), 4);
    let shrunk = plan_tabs(&wanted, Some(0), 400.0);
    assert_eq!(shrunk.len(), 4);
    assert!((shrunk.iter().map(|(_, w)| w).sum::<f32>() - 400.0).abs() < 1.0);
    let wanted = [150.0; 20];
    let plan = plan_tabs(&wanted, Some(15), 400.0);
    assert!(plan.len() < 20 && plan.iter().all(|(_, w)| *w >= TAB_MIN - 0.01));
    assert!(plan.iter().any(|(i, _)| *i == 15));
    assert!(plan.windows(2).all(|w| w[0].0 < w[1].0));
    assert!(plan_tabs(&[], None, 100.0).is_empty());
}

#[test]
fn a_click_on_a_tab_and_on_its_cross_are_reported() {
    let (w, g, [a, b, _]) = state();
    let mut h = Harness::new(w);
    h.click(h.tab(a).center() + vec2(-10.0, 0.0));
    assert_eq!(h.take(), [Event::ActivateTab(a)]);
    let close = h.pane(0).closes.iter().find(|(t, _)| *t == b).unwrap().1;
    h.click(close.center());
    assert!(h.take().contains(&Event::Tab(b, TabAction::Close)));
    h.click(h.pane(0).plus.center());
    assert_eq!(h.take(), [Event::NewTab(g, Slot(0))]);
}

#[test]
fn the_view_changes_nothing_in_the_state() {
    let (w, _, [a, ..]) = state();
    let before = w.clone();
    let mut h = Harness::new(w);
    h.click(h.tab(a).center());
    assert_eq!(h.ws, before);
}

#[test]
fn pinned_tabs_have_no_cross() {
    let (mut w, _, [a, b, _]) = state();
    w.set_pinned(a, true).unwrap();
    let h = Harness::new(w);
    assert!(h.pane(0).closes.iter().all(|(t, _)| *t != a));
    assert!(h.pane(0).closes.iter().any(|(t, _)| *t == b));
}

#[test]
fn the_split_switch_reports_and_the_panes_follow() {
    let (w, g, _) = state();
    let mut h = Harness::new(w);
    assert_eq!(h.view.geometry.panes.len(), 1);
    let four = h
        .view
        .geometry
        .splits
        .iter()
        .find(|(s, _)| *s == Split::Four)
        .unwrap()
        .1;
    h.click(four.center());
    assert_eq!(h.take(), [Event::SetSplit(g, Split::Four)]);
    h.ws.set_split(g, Split::Four).unwrap();
    h.settle();
    assert_eq!(h.view.geometry.panes.len(), 4);
    // The switch moved to the top right pane and is still there once.
    assert_eq!(h.view.geometry.splits.len(), 3);
}

#[test]
fn a_bar_of_groups_drawn_on_its_own_is_not_drawn_again() {
    let (mut w, g, _) = state();
    let other = w.add_group("Other", "");
    w.activate_group(g).unwrap();
    let mut h = Harness::new(w);
    h.bar_outside = true;
    h.settle();
    let bar = h.view.geometry.group_bar.unwrap();
    assert_eq!(h.view.geometry.chips.len(), 2, "one chip for each group");
    let top = h.view.geometry.panes[0].rect.min.y;
    assert!(top >= bar.max.y, "the panes start below the bar");
    let chip = h.view.geometry.chips.iter().find(|(id, _)| *id == other);
    h.click(chip.unwrap().1.center());
    assert_eq!(h.take(), [Event::ActivateGroup(other)]);
}

#[test]
fn the_bar_of_groups_shows_with_two_groups_only() {
    let (w, g, _) = state();
    let mut h = Harness::new(w);
    assert!(h.view.geometry.group_bar.is_none());
    let other = h.ws.add_group("Other", "");
    h.ws.activate_group(g).unwrap();
    h.settle();
    assert!(h.view.geometry.group_bar.is_some());
    let chip = h
        .view
        .geometry
        .chips
        .iter()
        .find(|(id, _)| *id == other)
        .unwrap()
        .1;
    h.click(chip.center());
    assert_eq!(h.take(), [Event::ActivateGroup(other)]);
    h.click(h.view.geometry.new_group.unwrap().center());
    assert_eq!(h.take(), [Event::NewGroup]);
}

#[test]
fn a_group_has_a_cross_only_when_asked_for() {
    let (w, g, _) = state();
    let mut h = Harness::new(w);
    let other = h.ws.add_group("Other", "");
    h.ws.activate_group(g).unwrap();
    h.settle();
    let chip = |h: &Harness| {
        h.view
            .geometry
            .chips
            .iter()
            .find(|(id, _)| *id == other)
            .unwrap()
            .1
    };
    let narrow = chip(&h);
    // Without the cross a click on the right edge only chooses the group.
    h.click(pos2(narrow.max.x - 8.0, narrow.center().y));
    assert_eq!(h.take(), [Event::ActivateGroup(other)]);
    h.view.group_close = true;
    h.settle();
    let wide = chip(&h);
    assert!(wide.width() > narrow.width());
    h.click(pos2(wide.max.x - 8.0, wide.center().y));
    assert_eq!(h.take(), [Event::Group(other, GroupAction::Close)]);
}

#[test]
fn a_tab_dragged_to_another_pane_is_reported_as_a_move() {
    let (mut w, g, [a, ..]) = state();
    w.set_split(g, Split::Two).unwrap();
    let mut h = Harness::new(w);
    let target = h.pane(1).body.center();
    h.drag(h.tab(a).center(), target, true);
    let events = h.take();
    assert!(
        events.contains(&Event::MoveTab {
            tab: a,
            to: at(g, 1, 0)
        }),
        "{events:?}"
    );
    assert!(!h.view.dragging());
}

#[test]
fn a_tab_dragged_within_its_bar_goes_before_the_tab_under_the_pointer() {
    let (w, g, [a, b, c]) = state();
    let mut h = Harness::new(w);
    let to = h.tab(a).min + vec2(3.0, 10.0);
    h.drag(h.tab(c).center(), to, true);
    assert!(h.take().contains(&Event::MoveTab {
        tab: c,
        to: at(g, 0, 0)
    }));
    // Dropped where it is: nothing to report.
    h.drag(h.tab(b).center(), h.tab(b).center() + vec2(2.0, 0.0), true);
    assert!(!h.take().iter().any(|e| matches!(e, Event::MoveTab { .. })));
}

#[test]
fn a_tab_dropped_on_a_group_goes_to_that_group() {
    let (mut w, _, [a, ..]) = state();
    let other = w.add_group("Other", "");
    let first = w.groups()[0].id;
    w.activate_group(first).unwrap();
    let mut h = Harness::new(w);
    let chip = h
        .view
        .geometry
        .chips
        .iter()
        .find(|(id, _)| *id == other)
        .unwrap()
        .1;
    h.drag(h.tab(a).center(), chip.center(), true);
    assert!(h.take().contains(&Event::MoveTab {
        tab: a,
        to: at(other, 0, 0)
    }));
}

#[test]
fn a_group_dragged_in_the_bar_is_reported_with_its_new_place() {
    let (mut w, g, _) = state();
    let second = w.add_group("Second", "");
    w.activate_group(g).unwrap();
    let mut h = Harness::new(w);
    let from = h
        .view
        .geometry
        .chips
        .iter()
        .find(|(id, _)| *id == second)
        .unwrap()
        .1;
    let first = h
        .view
        .geometry
        .chips
        .iter()
        .find(|(id, _)| *id == g)
        .unwrap()
        .1;
    h.drag(from.center(), first.min + vec2(2.0, 8.0), true);
    assert!(h.take().contains(&Event::MoveGroup {
        group: second,
        index: 0
    }));
}

#[test]
fn escape_cancels_a_drag() {
    let (mut w, g, [a, ..]) = state();
    w.set_split(g, Split::Two).unwrap();
    let mut h = Harness::new(w);
    let target = h.pane(1).body.center();
    h.drag(h.tab(a).center(), target, false);
    assert!(h.view.dragging());
    h.frame(vec![egui::Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(!h.view.dragging());
    h.frame(vec![Harness::mouse(target, false)]);
    assert!(!h.take().iter().any(|e| matches!(e, Event::MoveTab { .. })));
}

#[test]
fn a_press_in_another_pane_asks_for_the_focus() {
    let (mut w, g, _) = state();
    w.set_split(g, Split::Two).unwrap();
    let mut h = Harness::new(w);
    let body = h.pane(1).body.center();
    h.click(body);
    assert!(h.take().contains(&Event::FocusPane(g, Slot(1))));
}

#[test]
fn a_dragged_tab_whose_tab_is_gone_ends_the_drag() {
    let (w, _, [a, ..]) = state();
    let mut h = Harness::new(w);
    h.drag(
        h.tab(a).center(),
        h.tab(a).center() + vec2(40.0, 60.0),
        false,
    );
    assert!(h.view.dragging());
    h.ws.close_tab(a).unwrap();
    h.settle();
    assert!(!h.view.dragging());
}

#[test]
fn panes_side_by_side_get_different_widget_ids() {
    struct IdHost(Vec<egui::Id>);
    impl ViewHost<String> for IdHost {
        fn tab_title(&self, tab: &Tab<String>) -> String {
            tab.data.clone()
        }
        fn pane_ui(
            &mut self,
            ui: &mut egui::Ui,
            _: WorkspaceId,
            _: Slot,
            _: &Tab<String>,
            _: bool,
        ) {
            self.0.push(ui.id());
        }
    }
    let (mut w, g, _) = state();
    w.set_split(g, Split::Two).unwrap();
    w.open_tab(at(g, 1, 0), "x".into()).unwrap();
    let ctx = Context::default();
    let mut view = WorkspacesView::default();
    let mut host = IdHost(Vec::new());
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        let colors = ViewColors::from_visuals(ui.visuals());
        view.show(ui, &w, &mut host, &colors);
    });
    output.textures_delta.clear();
    assert_eq!(host.0.len(), 2);
    assert_ne!(host.0[0], host.0[1]);
}

#[test]
fn a_double_click_on_a_tab_pins_it() {
    let (w, _, [a, ..]) = state();
    let mut h = Harness::new(w);
    let at = h.tab(a).center() + vec2(-10.0, 0.0);
    h.click(at);
    assert_eq!(h.take(), [Event::ActivateTab(a)]);
    h.click(at);
    assert!(h.take().contains(&Event::Tab(a, TabAction::TogglePin)));
}

#[test]
fn the_tab_menu_offers_only_what_has_something_to_do() {
    let (mut w, _, [a, b, c]) = state();
    let all = TabMenu::default();
    let offer = |w: &W, tab| {
        let o = crate::view::Offer::of(all, w.active().unwrap(), tab);
        (o.left, o.right, o.others)
    };
    assert_eq!(offer(&w, a), (false, true, true));
    assert_eq!(offer(&w, b), (true, true, true));
    assert_eq!(offer(&w, c), (true, false, true));
    // A pinned tab is not closed by these entries.
    w.set_pinned(a, true).unwrap();
    assert_eq!(offer(&w, b), (false, true, true));
    w.set_pinned(b, true).unwrap();
    w.set_pinned(c, true).unwrap();
    assert_eq!(offer(&w, a), (false, false, false));
}
