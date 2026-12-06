use std::collections::BTreeSet;

use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use kit_layout::{Container, DockLayout, DropTarget, GroupId, Node, PanelId, PanelKind, Side};

use super::*;

const WINDOW: Vec2 = vec2(1200.0, 700.0);

fn id(name: &str) -> PanelId {
    PanelId::new(name)
}

fn layout() -> DockLayout {
    let mut l = DockLayout::new();
    let c = Container::Center;
    l.add_panel(id("a"), PanelKind::Document, c, None).unwrap();
    l.add_panel(id("b"), PanelKind::Document, c, None).unwrap();
    l.add_panel(id("log"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    l.add_panel(id("chat"), PanelKind::Flex, Container::Bottom, None)
        .unwrap();
    l.add_panel(id("props"), PanelKind::Side, Container::Left, None)
        .unwrap();
    l
}

#[derive(Default)]
struct Host {
    veto: BTreeSet<String>,
    asked: Vec<String>,
    empty_drawn: bool,
}

impl PanelHost for Host {
    fn title(&self, p: &PanelId) -> String {
        p.0.clone()
    }

    fn ui(&mut self, p: &PanelId, ui: &mut Ui) {
        ui.label(format!("content of {}", p.0));
    }

    fn empty_ui(&mut self, ui: &mut Ui) {
        self.empty_drawn = true;
        ui.label("nothing open");
    }

    fn request_close(&mut self, p: &PanelId) -> bool {
        self.asked.push(p.0.clone());
        !self.veto.contains(&p.0)
    }
}

struct Harness {
    ctx: Context,
    layout: DockLayout,
    host: Host,
    dock: DockUi,
    events: Vec<DockEvent>,
}

impl Harness {
    fn new(layout: DockLayout) -> Self {
        Self {
            ctx: Context::default(),
            layout,
            host: Host::default(),
            dock: DockUi::default(),
            events: Vec::new(),
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
            events,
            ..Default::default()
        };
        let Self {
            ctx,
            layout,
            host,
            dock,
            events: seen,
        } = self;
        let mut output = ctx.run_ui(input, |ui| {
            let colors = DockColors::from_visuals(ui.visuals());
            seen.extend(dock.show(ui, layout, host, &colors));
        });
        output.textures_delta.clear();
    }

    fn settle(&mut self) {
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn group_of(&self, panel: &str) -> &GroupGeo {
        let (_, g) = self.layout.find_panel(&id(panel)).expect("panel in layout");
        self.dock
            .geometry
            .groups
            .iter()
            .find(|geo| geo.id == g)
            .expect("group drawn")
    }

    fn tab(&self, panel: &str) -> Rect {
        self.group_of(panel)
            .tabs
            .iter()
            .find(|(p, _)| p.0 == panel)
            .expect("tab drawn")
            .1
    }

    fn mouse(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Self::mouse(at, true)]);
        self.frame(vec![Self::mouse(at, false)]);
        self.frame(vec![]);
    }

    /// Presses on `from`, moves in steps to `to` and returns without releasing.
    fn drag_to(&mut self, from: Pos2, to: Pos2) {
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![Self::mouse(from, true)]);
        let mid = from + (to - from) * 0.5;
        self.frame(vec![Event::PointerMoved(mid)]);
        self.frame(vec![Event::PointerMoved(to)]);
        self.frame(vec![]);
    }

    fn drop_at(&mut self, at: Pos2) {
        self.frame(vec![Self::mouse(at, false)]);
        self.frame(vec![]);
    }

    fn drag_and_drop(&mut self, from: Pos2, to: Pos2) {
        self.drag_to(from, to);
        self.drop_at(to);
    }

    fn close_button(&self, panel: &str) -> Pos2 {
        let tab = self.tab(panel);
        pos2(tab.max.x - 5.0 - 8.0, tab.center().y)
    }
}

fn body_point(geo: &GroupGeo, fx: f32, fy: f32) -> Pos2 {
    let body = Rect::from_min_max(pos2(geo.rect.min.x, geo.bar.max.y), geo.rect.max);
    body.min + body.size() * vec2(fx, fy)
}

#[test]
fn every_area_with_panels_is_drawn_and_the_center_keeps_room() {
    let mut h = Harness::new(layout());
    h.settle();
    let containers: BTreeSet<String> = h
        .dock
        .geometry
        .groups
        .iter()
        .map(|g| format!("{:?}", g.container))
        .collect();
    assert_eq!(
        containers,
        ["Bottom", "Center", "Left"].map(String::from).into()
    );
    assert!(h.group_of("a").rect.width() >= 240.0);
    assert!(h.group_of("log").rect.min.y > h.group_of("a").rect.max.y - 1.0);
    // The bottom area sits between the sidebar and the window edge, not under the sidebar.
    assert!(h.group_of("log").rect.min.x >= h.group_of("props").rect.max.x - 0.5);
    assert_eq!(h.group_of("a").tabs.len(), 2);
}

#[test]
fn an_empty_center_asks_the_host_to_draw() {
    let mut h = Harness::new(DockLayout::new());
    h.settle();
    assert!(h.host.empty_drawn);
}

#[test]
fn clicking_a_tab_activates_it_and_reports_it() {
    let mut h = Harness::new(layout());
    h.settle();
    let g = h.layout.find_panel(&id("a")).unwrap().1;
    assert_eq!(h.layout.group(g).unwrap().active_panel(), Some(&id("b")));
    h.click(h.tab("a").center() - vec2(10.0, 0.0));
    assert_eq!(h.layout.group(g).unwrap().active_panel(), Some(&id("a")));
    assert!(h.events.contains(&DockEvent::Activated(id("a"))));
    assert_eq!(h.layout.focused_group(), Some(g));
}

#[test]
fn the_cross_closes_a_canvas_panel_for_good_and_hides_a_tool() {
    let mut h = Harness::new(layout());
    h.settle();
    h.click(h.close_button("a"));
    assert!(h.layout.find_panel(&id("a")).is_none());
    assert!(!h.layout.is_hidden(&id("a")));
    assert!(h.events.contains(&DockEvent::Closed(id("a"))));

    h.click(h.close_button("log"));
    assert!(h.layout.find_panel(&id("log")).is_none());
    assert!(h.layout.is_hidden(&id("log")), "a tool can be shown again");
}

#[test]
fn the_host_can_veto_closing() {
    let mut h = Harness::new(layout());
    h.host.veto.insert("a".into());
    h.settle();
    h.click(h.close_button("a"));
    assert_eq!(h.host.asked, ["a"]);
    assert!(h.layout.find_panel(&id("a")).is_some());
    assert!(!h.events.iter().any(|e| matches!(e, DockEvent::Closed(_))));
}

#[test]
fn a_middle_click_closes_a_tab() {
    let mut h = Harness::new(layout());
    h.settle();
    let at = h.tab("b").center() - vec2(10.0, 0.0);
    let middle = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Middle,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![middle(true)]);
    h.frame(vec![middle(false)]);
    assert!(h.layout.find_panel(&id("b")).is_none());
}

#[test]
fn a_double_click_on_the_free_tab_bar_asks_for_a_new_tab() {
    let mut h = Harness::new(layout());
    h.settle();
    let geo = h.group_of("a").clone();
    let at = pos2(geo.bar.max.x - 30.0, geo.bar.center().y);
    h.click(at);
    h.click(at);
    assert!(
        h.events
            .iter()
            .any(|e| matches!(e, DockEvent::NewTabRequested(g) if *g == geo.id)),
        "{:?}",
        h.events
    );
    // Not in the bottom area.
    let mut h = Harness::new(layout());
    h.settle();
    let geo = h.group_of("log").clone();
    let at = pos2(geo.bar.max.x - 30.0, geo.bar.center().y);
    h.click(at);
    h.click(at);
    assert!(
        h.events.is_empty()
            || !h
                .events
                .iter()
                .any(|e| matches!(e, DockEvent::NewTabRequested(_)))
    );
}

#[test]
fn dragging_a_tab_to_the_edge_of_the_center_splits_it() {
    let mut h = Harness::new(layout());
    h.settle();
    let geo = h.group_of("a").clone();
    let from = h.tab("a").center() - vec2(10.0, 0.0);
    let to = body_point(&geo, 0.95, 0.5);
    h.drag_to(from, to);
    assert_eq!(h.dock.dragging(), Some(&id("a")));
    h.drop_at(to);
    assert_eq!(h.dock.dragging(), None);
    assert!(matches!(
        h.layout.root(Container::Center),
        Some(Node::Split { .. })
    ));
    assert!(h.events.contains(&DockEvent::Moved(id("a"))));
    let (a, b) = (
        h.layout.find_panel(&id("a")).unwrap().1,
        h.layout.find_panel(&id("b")).unwrap().1,
    );
    assert_ne!(a, b);
    h.settle();
    // The new group sits right of the old one.
    assert!(h.group_of("a").rect.min.x > h.group_of("b").rect.min.x);
}

#[test]
fn a_canvas_panel_cannot_be_dropped_into_the_bottom_area() {
    let mut h = Harness::new(layout());
    h.settle();
    let target = body_point(&h.group_of("log").clone(), 0.5, 0.5);
    h.drag_and_drop(h.tab("a").center() - vec2(10.0, 0.0), target);
    assert_eq!(h.layout.find_panel(&id("a")).unwrap().0, Container::Center);
    assert!(!h.events.iter().any(|e| matches!(e, DockEvent::Moved(_))));
    assert_eq!(h.dock.dragging(), None);
}

#[test]
fn the_chat_panel_can_move_from_the_bottom_into_a_sidebar() {
    let mut h = Harness::new(layout());
    h.settle();
    let target = body_point(&h.group_of("props").clone(), 0.5, 0.5);
    h.drag_and_drop(h.tab("chat").center() - vec2(10.0, 0.0), target);
    assert_eq!(h.layout.find_panel(&id("chat")).unwrap().0, Container::Left);
    // A plain tool may not.
    let target = body_point(&h.group_of("props").clone(), 0.5, 0.5);
    h.settle();
    h.drag_and_drop(h.tab("log").center() - vec2(10.0, 0.0), target);
    assert_eq!(
        h.layout.find_panel(&id("log")).unwrap().0,
        Container::Bottom
    );
}

#[test]
fn escape_cancels_a_drag() {
    let mut h = Harness::new(layout());
    h.settle();
    let geo = h.group_of("a").clone();
    let to = body_point(&geo, 0.95, 0.5);
    h.drag_to(h.tab("a").center() - vec2(10.0, 0.0), to);
    assert!(h.dock.dragging().is_some());
    h.frame(vec![Event::Key {
        key: Key::Escape,
        physical_key: Some(Key::Escape),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(h.dock.dragging(), None);
    h.drop_at(to);
    assert!(matches!(
        h.layout.root(Container::Center),
        Some(Node::Group(_))
    ));
}

#[test]
fn an_empty_area_takes_a_tab_dropped_on_its_edge_strip() {
    let mut h = Harness::new(layout());
    h.settle();
    assert!(h.layout.root(Container::Right).is_none());
    let from = h.tab("props").center() - vec2(10.0, 0.0);
    // Start the drag, then the strips of empty areas exist.
    h.drag_to(from, pos2(600.0, 300.0));
    let zone = h
        .dock
        .geometry
        .zones
        .iter()
        .find(|z| z.container == Container::Right)
        .expect("right strip offered")
        .rect;
    h.frame(vec![Event::PointerMoved(zone.center())]);
    h.frame(vec![]);
    h.drop_at(zone.center());
    assert_eq!(
        h.layout.find_panel(&id("props")).unwrap().0,
        Container::Right
    );
}

#[test]
fn a_split_follows_the_mouse() {
    let mut l = layout();
    let b = l.find_panel(&id("b")).unwrap().1;
    l.move_panel(
        &id("a"),
        DropTarget::Split {
            group: b,
            side: Side::Right,
        },
    )
    .unwrap();
    let mut h = Harness::new(l);
    h.settle();
    let (first, second) = (h.group_of("b").rect, h.group_of("a").rect);
    let handle = pos2(first.max.x + 2.0, first.center().y);
    assert!((second.min.x - first.max.x - 4.0).abs() < 1.0);
    h.drag_and_drop(handle, handle + vec2(150.0, 0.0));
    h.settle();
    assert!(
        h.group_of("b").rect.width() > first.width() + 100.0,
        "{} vs {}",
        h.group_of("b").rect.width(),
        first.width()
    );
}

#[test]
fn the_size_of_a_sidebar_is_kept_in_the_layout() {
    let mut l = layout();
    l.set_sidebar_width(Container::Left, 333.0);
    let mut h = Harness::new(l);
    h.settle();
    assert!(
        (h.layout.sidebar_width(Container::Left) - 333.0).abs() < 1.0,
        "{}",
        h.layout.sidebar_width(Container::Left)
    );
    let w = h.group_of("props").rect.width();
    // The panel keeps a line of one point at its inner edge.
    assert!((w - 333.0).abs() <= 1.5, "{w}");
}

#[test]
fn split_rects_divide_the_space_and_leave_the_grab_area() {
    let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(504.0, 300.0));
    let (a, handle, b) = split_rects(rect, kit_layout::Axis::Horizontal, 0.5);
    assert_eq!((a.width(), handle.width(), b.width()), (250.0, 4.0, 250.0));
    assert_eq!(a.max.x, handle.min.x);
    assert_eq!(handle.max.x, b.min.x);
    let (a, handle, b) = split_rects(rect, kit_layout::Axis::Vertical, 0.25);
    assert_eq!(
        (a.height(), handle.height(), b.height()),
        (74.0, 4.0, 222.0)
    );
}

// --- drop targets without a window ---

fn geo_for(container: Container) -> (Geometry, GroupId) {
    let group = GroupId(1);
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let bar = Rect::from_min_size(rect.min, vec2(400.0, TAB_BAR_HEIGHT));
    let tab = |i: f32| Rect::from_min_size(pos2(i * 100.0, 0.0), vec2(100.0, TAB_BAR_HEIGHT));
    (
        Geometry {
            groups: vec![GroupGeo {
                id: group,
                container,
                rect,
                bar,
                tabs: vec![(id("x"), tab(0.0)), (id("y"), tab(1.0))],
            }],
            zones: vec![],
        },
        group,
    )
}

#[test]
fn a_drop_on_the_tab_bar_gives_the_insert_index() {
    let (geo, group) = geo_for(Container::Center);
    let at = |x| {
        drop_target(&geo, pos2(x, 10.0), PanelKind::Document)
            .unwrap()
            .target
    };
    assert_eq!(at(20.0), DropTarget::Tab { group, index: 0 });
    assert_eq!(at(130.0), DropTarget::Tab { group, index: 1 });
    assert_eq!(at(390.0), DropTarget::Tab { group, index: 2 });
}

#[test]
fn the_edges_of_a_center_group_split_and_the_middle_adds_a_tab() {
    let (geo, group) = geo_for(Container::Center);
    let hit = |x, y| drop_target(&geo, pos2(x, y), PanelKind::Document).unwrap();
    let split = |side| DropTarget::Split { group, side };
    assert_eq!(hit(5.0, 180.0).target, split(Side::Left));
    assert_eq!(hit(395.0, 180.0).target, split(Side::Right));
    assert_eq!(hit(200.0, 40.0).target, split(Side::Top));
    assert_eq!(hit(200.0, 295.0).target, split(Side::Bottom));
    assert_eq!(
        hit(200.0, 180.0).target,
        DropTarget::Tab { group, index: 2 }
    );
    // The preview of a split is the half that the panel would get.
    assert_eq!(hit(5.0, 180.0).preview.width(), 200.0);
}

#[test]
fn containers_that_forbid_a_split_direction_fall_back_to_a_tab() {
    let (geo, group) = geo_for(Container::Bottom);
    let top = drop_target(&geo, pos2(200.0, 40.0), PanelKind::Tool).unwrap();
    assert_eq!(top.target, DropTarget::Tab { group, index: 2 });
    let left = drop_target(&geo, pos2(5.0, 180.0), PanelKind::Tool).unwrap();
    assert_eq!(
        left.target,
        DropTarget::Split {
            group,
            side: Side::Left
        }
    );
}

#[test]
fn a_group_that_does_not_accept_the_kind_is_no_target() {
    let (geo, _) = geo_for(Container::Bottom);
    assert!(drop_target(&geo, pos2(200.0, 180.0), PanelKind::Document).is_none());
    assert!(drop_target(&geo, pos2(900.0, 900.0), PanelKind::Tool).is_none());
}

#[test]
fn empty_areas_are_targets_only_for_what_they_accept() {
    let (mut geo, _) = geo_for(Container::Center);
    geo.zones.push(Zone {
        container: Container::Right,
        rect: Rect::from_min_size(pos2(500.0, 0.0), vec2(56.0, 300.0)),
    });
    let p = pos2(520.0, 100.0);
    assert_eq!(
        drop_target(&geo, p, PanelKind::Side).unwrap().target,
        DropTarget::Empty(Container::Right)
    );
    assert!(drop_target(&geo, p, PanelKind::Document).is_none());
}
