//! The menu bar, drawn from the menu data of `kit-commands`. A click does not run anything: it
//! puts the command id into the queue.

use egui::Ui;
use kit_commands::menu::{Menu, MenuItem};
use kit_commands::{CommandQueue, CommandState, Registry};
use kit_i18n::language;

/// What menu and ribbon need to draw commands and to report clicks.
pub struct Commands<'a> {
    pub registry: &'a Registry,
    /// Which commands are enabled and which switches are on.
    pub state: &'a dyn CommandState,
    /// The shortcut text of a command (`"Ctrl+S"`), if it has one.
    pub shortcut: &'a dyn Fn(&str) -> Option<String>,
    /// Receives the commands the user clicked.
    pub queue: &'a mut CommandQueue,
    /// The entries of a dynamic submenu as (label, command id); an empty list disables it.
    pub dynamic: &'a dyn Fn(&str) -> Vec<(String, String)>,
    /// The label of the current choice of a dynamic list (a drop-down in the ribbon shows it).
    pub current: &'a dyn Fn(&str) -> Option<String>,
}

/// Draws one entry; returns whether it was clicked (the command is queued then).
pub fn command_button(ui: &mut Ui, cmds: &mut Commands<'_>, id: &str) -> bool {
    let Some(def) = cmds.registry.get(id) else {
        return false;
    };
    let mut button = egui::Button::new(def.title());
    if let Some(text) = (cmds.shortcut)(id) {
        button = button.shortcut_text(text);
    }
    if def.toggle {
        button = button.selected(cmds.state.checked(id).unwrap_or(false));
    }
    let clicked = ui.add_enabled(cmds.state.enabled(id), button).clicked();
    if clicked {
        cmds.queue.push(id);
        ui.close();
    }
    clicked
}

/// Draws the menus side by side and returns the right edge of the last one.
pub fn menu_bar(ui: &mut Ui, menus: &[Menu], cmds: &mut Commands<'_>) -> f32 {
    let language = language();
    let mut right = ui.max_rect().min.x;
    egui::MenuBar::new().ui(ui, |ui| {
        for menu in menus {
            let response = ui.menu_button(menu.title_in(language), |ui| {
                for item in &menu.items {
                    match item {
                        MenuItem::Command(id) => {
                            command_button(ui, cmds, id);
                        }
                        MenuItem::Dynamic(id) => dynamic_menu(ui, cmds, id),
                        MenuItem::Separator => {
                            ui.separator();
                        }
                    }
                }
            });
            right = right.max(response.response.rect.max.x);
        }
    });
    right
}

/// A submenu with entries the application supplies; a click queues the command of the entry.
fn dynamic_menu(ui: &mut Ui, cmds: &mut Commands<'_>, id: &str) {
    let entries = (cmds.dynamic)(id);
    let title = kit_commands::menu::dynamic_title_in(language(), id);
    ui.add_enabled_ui(!entries.is_empty(), |ui| {
        ui.menu_button(title, |ui| {
            for (label, command) in entries {
                if ui.button(label).clicked() {
                    cmds.queue.push(command);
                    ui.close();
                }
            }
        });
    });
}
