//! The frame of a desktop application: window, menu or ribbon, sidebars, docking, status bar,
//! settings, shortcuts, themes, languages and the session. An application implements
//! [`Application`] and hands it to [`run`] together with its [`Identity`].
//!
//! Nothing in here belongs to one application. Changes for a single application go into the
//! application crate, so that this folder can be replaced by a newer version of the kit.

mod about_dialog;
mod application;
mod context;
mod diagnostics;
mod dialog_host;
mod fonts;
mod frame;
mod modal;
mod module;
mod run;
mod session;
mod settings;
mod settings_dialog;
mod shield;
mod shortcuts_dialog;
mod themes;
mod unsaved;
mod unsaved_dialog;

pub mod testing;

pub use application::{Application, Catalogs, IconPack, Identity, Navigation, PanelSpec, View};
pub use context::{Context, FileChange, file_of, file_tab};
pub use frame::{KitApp, Paths};
pub use modal::{
    Modal, ModalResponse, PushButton, action_bar, dialog_header, modal, push_button,
    set_dialog_icon,
};
pub use module::Module;
pub use run::run;
pub use settings_dialog::{SettingsGroup, SettingsTab};
pub use unsaved::Answer;

// What an application needs from the other crates of the kit, so that one dependency is enough.
pub use eframe::{self, egui};
pub use kit_commands::{self, CommandDef, menu, ribbon};
// Context menus look alike in every application.
pub use kit_i18n::{self, Language, t, tf};
pub use kit_icons::{context_menu, menu_button_of, menu_item, menu_style, sub_menu};
pub use kit_layout::{Container, PanelId, PanelKind};
pub use kit_settings::{Kind, SettingDef, app_id};
pub use kit_shell::{BURGER, StatusItem, StatusItems, StatusSide};

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");

#[cfg(test)]
mod tests;
