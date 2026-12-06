//! A module is a part of the kit that an application may switch on, such as a terminal. It brings
//! its own commands, key bindings, settings, texts and tabs; the application only has to return
//! it from [`Application::modules`](crate::Application::modules).

use std::path::Path;

use kit_commands::CommandDef;
use kit_commands::menu::Menu;
use kit_layout::PanelId;
use kit_settings::SettingDef;

use crate::egui;
use crate::{Catalogs, Context, FileChange, View};
use serde_json::Value;

pub trait Module {
    /// Technical name, the key of the module's state in the session.
    fn id(&self) -> &'static str;

    fn catalogs(&self) -> Catalogs;

    fn commands(&self) -> &'static [CommandDef] {
        &[]
    }

    /// Adds menus and menu entries.
    fn menus(&self, _menus: &mut Vec<Menu>) {}

    /// Key bindings of the module (format of `keybindings.json`).
    fn keybindings(&self) -> Option<&'static str> {
        None
    }

    fn settings(&self) -> Vec<SettingDef> {
        Vec::new()
    }

    /// Views of the primary sidebar; they come before the ones of the application.
    fn views(&self) -> &'static [View] {
        &[]
    }

    /// Draws one of the module's views.
    fn view_ui(&mut self, _view: &str, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// Whether the tab belongs to this module. Closing such a tab removes it for good.
    fn owns(&self, _panel: &PanelId) -> bool {
        false
    }

    fn panel_title(&self, panel: &PanelId) -> String {
        panel.0.clone()
    }

    fn panel_ui(&mut self, _panel: &PanelId, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// Names that hold for the conditions of key bindings right now (`"when": "explorerFocus"`).
    fn key_context(&self) -> &'static [&'static str] {
        &[]
    }

    /// Drawn once a frame above the window, for dialogs of the module.
    fn overlay(&mut self, _ctx: &egui::Context, _cx: &mut Context<'_>) {}

    /// Shows a file if the application did not; `true` if the module does.
    fn open_file(&mut self, _path: &Path, _preview: bool, _cx: &mut Context<'_>) -> bool {
        false
    }

    /// Files were renamed or deleted.
    fn file_changed(&mut self, _change: &FileChange, _cx: &mut Context<'_>) {}

    /// What the module wants to find again after a restart.
    fn save_state(&self) -> Option<Value> {
        None
    }

    /// Gets back what [`Module::save_state`] returned. Anything unusable is to be ignored.
    fn restore_state(&mut self, _state: &Value) {}

    /// Whether a command can be used; `None` if it is not the module's or always usable.
    fn enabled(&self, _command: &str) -> Option<bool> {
        None
    }

    /// Carries out a command; `true` if it was one of the module.
    fn run(&mut self, command: &str, cx: &mut Context<'_>) -> bool;

    /// Called once a frame before the tabs are drawn, with the module's tabs that exist.
    fn tick(&mut self, _ctx: &egui::Context, _panels: &[PanelId], _cx: &mut Context<'_>) {}

    /// While a tab of the module needs the keyboard for itself (as a terminal does): the commands
    /// whose shortcuts still work. `None`: all shortcuts work.
    fn captures_keyboard(&self) -> Option<&'static [&'static str]> {
        None
    }
}
