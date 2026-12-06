use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
use kit_commands::ribbon::default_ribbon;
use kit_commands::{CommandQueue, CommandState, Registry};

use super::ribbon::{RibbonBar, RibbonColors, RibbonState};
use super::*;

const WINDOW: egui::Vec2 = vec2(1200.0, 400.0);

struct Switches {
    enabled: bool,
}

impl CommandState for Switches {
    fn enabled(&self, _: &str) -> bool {
        self.enabled
    }
}

struct Harness {
    ctx: Context,
    registry: Registry,
    state: RibbonState,
    queue: CommandQueue,
    enabled: bool,
}

impl Harness {
    fn new() -> Self {
        kit_commands::register_catalogs();
        Self {
            ctx: Context::default(),
            registry: Registry::core(),
            state: RibbonState::default(),
            queue: CommandQueue::default(),
            enabled: true,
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
            registry,
            state,
            queue,
            enabled,
        } = self;
        let ribbon = default_ribbon();
        let switches = Switches { enabled: *enabled };
        let shortcut = |_: &str| None;
        let mut output = ctx.run_ui(input, |ui| {
            let bar = RibbonBar {
                ribbon: &ribbon,
                colors: RibbonColors {
                    tab_bar: egui::Color32::BLACK,
                    body: egui::Color32::DARK_GRAY,
                    hover: egui::Color32::GRAY,
                    checked: egui::Color32::BLUE,
                    accent: egui::Color32::RED,
                    text: egui::Color32::WHITE,
                    text_weak: egui::Color32::LIGHT_GRAY,
                    border: egui::Color32::GRAY,
                    shadow: egui::Color32::from_black_alpha(60),
                    backdrop: egui::Color32::BLACK,
                },
            };
            let mut cmds = Commands {
                registry,
                state: &switches,
                shortcut: &shortcut,
                queue,
                dynamic: &|_| Vec::new(),
                current: &|_| None,
            };
            bar.show_panel(ui, state, &mut cmds, &mut |_| None);
        });
        output.textures_delta.clear();
    }

    fn click(&mut self, at: Pos2) {
        self.click_with(at, 1);
    }

    fn click_with(&mut self, at: Pos2, times: usize) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(at)]);
        for _ in 0..times {
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
        }
    }

    /// Clicks over the body of the ribbon and returns every command that was queued.
    fn sweep_body(&mut self) -> Vec<String> {
        let mut found = Vec::new();
        for y in (40..110).step_by(8) {
            for x in (4..900).step_by(6) {
                self.click(Pos2::new(x as f32, y as f32));
                found.extend(self.queue.drain());
            }
        }
        found.sort();
        found.dedup();
        found
    }
}

#[test]
fn the_first_tab_is_selected_at_the_start() {
    let mut h = Harness::new();
    h.frame(vec![]);
    assert_eq!(h.state.active_tab, "home");
}

#[test]
fn clicks_on_buttons_queue_their_commands() {
    let mut h = Harness::new();
    h.frame(vec![]);
    let found = h.sweep_body();
    for id in ["app.new", "app.open", "app.save", "app.undo", "app.redo"] {
        assert!(found.iter().any(|c| c == id), "{id} not hit: {found:?}");
    }
    assert!(
        !found.iter().any(|c| c == "app.switchTheme"),
        "that button is on another tab"
    );
}

#[test]
fn disabled_buttons_queue_nothing() {
    let mut h = Harness::new();
    h.enabled = false;
    h.frame(vec![]);
    assert!(h.sweep_body().is_empty());
}

#[test]
fn a_click_on_a_tab_selects_it_and_shows_its_groups() {
    let mut h = Harness::new();
    h.frame(vec![]);
    // The tabs are about 60 px wide each; the second one is the view tab.
    h.click(Pos2::new(100.0, 13.0));
    assert_eq!(h.state.active_tab, "view");
    let found = h.sweep_body();
    assert!(found.iter().any(|c| c == "app.switchTheme"), "{found:?}");
    assert!(!found.iter().any(|c| c == "app.new"));
}

#[test]
fn a_double_click_on_a_tab_minimizes_and_restores_the_ribbon() {
    let mut h = Harness::new();
    h.frame(vec![]);
    h.click_with(Pos2::new(20.0, 13.0), 2);
    assert!(h.state.minimized);
    assert!(h.sweep_body().is_empty(), "no button is reachable");
    h.click_with(Pos2::new(20.0, 13.0), 2);
    assert!(!h.state.minimized);
}
