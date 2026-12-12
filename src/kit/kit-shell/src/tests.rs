use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use kit_commands::menu::default_menus;
use kit_commands::{CommandQueue, CommandState, Registry};

use super::window::resize_direction;
use super::*;

struct Plain;
impl CommandState for Plain {}

/// Runs frames on a plain egui context and feeds them pointer input.
struct Harness {
    ctx: Context,
    registry: Registry,
    menus: Vec<kit_commands::menu::Menu>,
    queue: CommandQueue,
    last: Option<TitleBarOutput>,
    show_menu: bool,
}

impl Harness {
    fn new() -> Self {
        kit_commands::register_catalogs();
        Self {
            ctx: Context::default(),
            registry: Registry::core(),
            menus: default_menus(),
            queue: CommandQueue::default(),
            last: None,
            show_menu: true,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> TitleBarOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut out = None;
        let Self {
            ctx,
            registry,
            menus,
            queue,
            show_menu,
            ..
        } = self;
        let mut output = ctx.run_ui(input, |ui| {
            let shortcut = |id: &str| (id == "app.save").then(|| "Ctrl+S".to_owned());
            let mut cmds = Commands {
                registry,
                state: &Plain,
                shortcut: &shortcut,
                queue,
                dynamic: &|_| Vec::new(),
                current: &|_| None,
            };
            let bar = TitleBar {
                title: "Hero.png — Sample",
                menus,
                show_menu: *show_menu,
                burger: None,
                logo: None,
                colors: None,
            };
            out = Some(bar.show_panel(ui, &mut cmds));
        });
        // Nothing renders here, so the texture changes are dropped on purpose.
        output.textures_delta.clear();
        let out = out.expect("title bar drawn");
        self.last = Some(out);
        out
    }

    /// Lets layout settle: the first frames place things, later ones react to input.
    fn settle(&mut self) -> TitleBarOutput {
        self.frame(vec![]);
        self.frame(vec![])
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
        self.frame(vec![]);
    }
}

#[test]
fn the_controls_sit_in_the_bar_without_overlapping() {
    let mut h = Harness::new();
    let r = h.settle().rects;
    // The panel keeps a line of one point at its lower edge.
    assert!((TITLE_BAR_HEIGHT - 1.5..=TITLE_BAR_HEIGHT).contains(&r.bar.height()));
    assert!(r.close.max.x <= r.bar.max.x + 0.5);
    assert!(r.maximize.max.x <= r.close.min.x + 0.5);
    assert!(r.minimize.max.x <= r.maximize.min.x + 0.5);
    assert!(r.title.max.x <= r.minimize.min.x);
    assert!(r.title.width() > 40.0, "the title has room: {:?}", r.title);
}

#[test]
fn the_close_button_asks_to_close() {
    let mut h = Harness::new();
    let r = h.settle().rects;
    assert!(!h.last.unwrap().close_requested);
    let at = r.close.center();
    h.frame(vec![Event::PointerMoved(at)]);
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.frame(vec![press(true)]);
    assert!(h.frame(vec![press(false)]).close_requested);
}

#[test]
fn a_menu_entry_queues_its_command() {
    let mut h = Harness::new();
    h.settle();
    // Open the first menu (File) by clicking its title at the left of the bar.
    h.click(pos2(24.0, TITLE_BAR_HEIGHT / 2.0));
    h.frame(vec![]);
    assert!(h.queue.is_empty());
    // The first entry of the File menu is "New": the first button below the bar.
    h.click(pos2(70.0, TITLE_BAR_HEIGHT + 14.0));
    assert_eq!(h.queue.drain(), ["app.new"]);
}

#[test]
fn without_the_menu_there_is_more_room_for_the_title() {
    let mut h = Harness::new();
    let with = h.settle().rects.title.width();
    h.show_menu = false;
    let without = h.settle().rects.title.width();
    assert!(without > with + 50.0, "{without} vs {with}");
}

#[test]
fn resizing_is_possible_at_edges_and_corners_only() {
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
    use egui::ResizeDirection as D;
    assert_eq!(resize_direction(rect, pos2(400.0, 300.0)), None);
    assert_eq!(resize_direction(rect, pos2(2.0, 300.0)), Some(D::West));
    assert_eq!(resize_direction(rect, pos2(798.0, 300.0)), Some(D::East));
    assert_eq!(resize_direction(rect, pos2(400.0, 1.0)), Some(D::North));
    assert_eq!(resize_direction(rect, pos2(400.0, 598.0)), Some(D::South));
    assert_eq!(resize_direction(rect, pos2(3.0, 3.0)), Some(D::NorthWest));
    assert_eq!(resize_direction(rect, pos2(797.0, 3.0)), Some(D::NorthEast));
    assert_eq!(resize_direction(rect, pos2(3.0, 597.0)), Some(D::SouthWest));
    assert_eq!(
        resize_direction(rect, pos2(797.0, 597.0)),
        Some(D::SouthEast)
    );
    // Near a corner on the edge strip, but outside the window: nothing.
    assert_eq!(resize_direction(rect, pos2(-1.0, 300.0)), None);
}
