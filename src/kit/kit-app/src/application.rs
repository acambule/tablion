//! What an application tells the kit about itself.

use std::path::Path;

use kit_commands::CommandDef;
use kit_commands::menu::{Menu, MenuItem};
use kit_commands::ribbon::Ribbon;
use kit_layout::{Container, PanelId, PanelKind};
use kit_settings::SettingDef;
use kit_shell::StatusItems;

use serde_json::Value;

use crate::egui;
use crate::{Context, FileChange, Module};

/// The names of an application.
#[derive(Clone, Copy, Debug)]
pub struct Identity {
    /// Technical name: folders (`~/.config/<id>`), window class. Lower case, digits and `-`.
    pub id: &'static str,
    /// The name the user reads.
    pub name: &'static str,
    pub version: &'static str,
}

/// The texts of the application, one JSON catalog per language.
#[derive(Clone, Copy, Debug)]
pub struct Catalogs {
    pub en: &'static str,
    pub de: &'static str,
}

/// A view of the primary sidebar. Its title is the text of `view.<id>`.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub id: &'static str,
    /// Logical icon name (see `kit-icons`).
    pub icon: &'static str,
}

/// A panel that exists in a new window. Its title is the text of `panel.<id>`.
#[derive(Clone, Copy, Debug)]
pub struct PanelSpec {
    pub id: &'static str,
    pub kind: PanelKind,
    pub container: Container,
}

/// A pack of icons: its name and the SVG sources by the names of the icons.
pub type IconPack = (&'static str, &'static [(&'static str, &'static str)]);

/// How the window of an application offers its commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Navigation {
    /// The user chooses: menu bar or ribbon, and the burger menu alone or beside them.
    #[default]
    Selectable,
    /// The burger menu only; menu bar and ribbon are not offered, nor are their settings.
    BurgerOnly,
}

/// An application on top of the kit. Everything has a default, so an application only writes
/// what it really has.
pub trait Application {
    fn catalogs(&self) -> Catalogs;

    /// The modules of the kit this application uses. Asked once at start-up.
    fn modules(&self) -> Vec<Box<dyn Module>> {
        Vec::new()
    }

    /// Commands in addition to the ones of the kit. Titles: `command.<id>` in the catalogs.
    fn commands(&self) -> &'static [CommandDef] {
        &[]
    }

    /// Adds menus and menu entries to the default ones.
    fn menus(&self, _menus: &mut Vec<Menu>) {}

    /// How the window offers its commands.
    fn navigation(&self) -> Navigation {
        Navigation::Selectable
    }

    /// The entries of the burger menu. Commands of the application have the icons of
    /// [`Application::command_icon`].
    fn burger_menu(&self) -> Vec<MenuItem> {
        vec![
            MenuItem::Command("app.settings"),
            MenuItem::Command("app.about"),
            MenuItem::Separator,
            MenuItem::Command("app.quit"),
        ]
    }

    /// Whether the application draws the button of the burger menu itself, with
    /// [`Context::burger_menu`] at a place of its own. The window then has none.
    fn places_burger_menu(&self) -> bool {
        false
    }

    /// Adds tabs and groups to the default ribbon.
    fn ribbon(&self, _ribbon: &mut Ribbon) {}

    /// Key bindings in addition to the ones of the kit (format of `keybindings.json`).
    fn keybindings(&self) -> Option<&'static str> {
        None
    }

    /// Settings in addition to the ones of the kit.
    fn settings(&self) -> Vec<SettingDef> {
        Vec::new()
    }

    /// Pages of the settings dialog the application draws itself, after the groups of the
    /// settings. The title is the text `settings.category.<id>`.
    fn settings_pages(&self) -> &'static [&'static str] {
        &[]
    }

    /// How the dialog of the settings groups settings and pages. Without it, and for what it
    /// does not name, every category and page is a group of its own.
    fn settings_groups(&self) -> &'static [crate::SettingsGroup] {
        &[]
    }

    /// Catalog keys of texts on a page of the settings, so that the search finds the page.
    fn settings_page_texts(&self, _page: &str) -> &'static [&'static str] {
        &[]
    }

    /// Whether a page of the settings holds changes that are not applied yet.
    fn settings_dirty(&self) -> bool {
        false
    }

    /// "OK" or "Apply" in the settings: the pages take over what they have collected.
    fn settings_apply(&mut self, _cx: &mut Context<'_>) {}

    /// The dialog of the settings is gone: what was not applied is to be forgotten.
    fn settings_closed(&mut self) {}

    /// Draws one of [`Application::settings_pages`].
    fn settings_page_ui(&mut self, _page: &str, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// Draws the whole "about" dialog (without title and close button) and returns `true`;
    /// `false` keeps the one of the kit.
    fn about_dialog(&mut self, _ui: &mut egui::Ui, _cx: &mut Context<'_>) -> bool {
        false
    }

    /// Adds to the "about" dialog, below the name and the version.
    fn about_ui(&mut self, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// Whether the window has the activity bar, the column of icons beside the sidebar. Without
    /// it the sidebar shows its first view, and the application offers what the bar had (the
    /// settings) at a place of its own.
    fn activity_bar(&self) -> bool {
        true
    }

    /// The views of the primary sidebar, in the order of the activity bar.
    fn views(&self) -> &'static [View] {
        &[]
    }

    /// The panels of a new window besides the welcome page.
    fn panels(&self) -> &'static [PanelSpec] {
        &[]
    }

    /// Draws a view of the primary sidebar.
    fn view_ui(&mut self, _view: &str, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// Draws a panel or a document tab.
    fn panel_ui(&mut self, _panel: &PanelId, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// The title of a tab; `None` takes the text of `panel.<id>`.
    fn panel_title(&self, _panel: &PanelId) -> Option<String> {
        None
    }

    /// Called before a tab is closed; `false` keeps it.
    fn request_close(&mut self, _panel: &PanelId) -> bool {
        true
    }

    /// Shows a file, for example one chosen in the explorer; `true` if the application does.
    /// `preview`: the user only looks at it (a single click).
    fn open_file(&mut self, _path: &Path, _preview: bool, _cx: &mut Context<'_>) -> bool {
        false
    }

    /// Files were renamed or deleted. Tabs made with [`file_tab`](crate::file_tab) have already
    /// followed; the application only has to follow with what it keeps itself.
    fn file_changed(&mut self, _change: &FileChange, _cx: &mut Context<'_>) {}

    /// What has changes that are not saved yet: the ids of the tabs, or of anything else that
    /// has a title (`panel.<id>` or [`Application::panel_title`]). Closing such a tab or the
    /// window then asks "save, discard or cancel". Asked every frame, so keep it cheap.
    fn unsaved(&self) -> Vec<PanelId> {
        Vec::new()
    }

    /// Saves one of the entries of [`Application::unsaved`]; `false` if that did not work or the
    /// user gave up (for example in a "save as" dialog). Then nothing is closed.
    fn save(&mut self, _id: &PanelId, _cx: &mut Context<'_>) -> bool {
        false
    }

    /// Drops the changes of one of the entries of [`Application::unsaved`].
    fn discard(&mut self, _id: &PanelId, _cx: &mut Context<'_>) {}

    /// Called once when the window exists, before the first frame. The creation context gives
    /// access to the window handles (`raw-window-handle`) and the egui context. What
    /// [`Application::restore_state`] gets has been restored by then.
    fn start(&mut self, _cc: &eframe::CreationContext<'_>) {}

    /// Changes the options of the window before it opens: icon, renderer, event loop. The
    /// kit has set title, size and place already.
    fn configure(&self, _options: &mut eframe::NativeOptions) {}

    /// Whether the application has a bar of its own across the whole window, above the activity
    /// bar, the side bar and the center ([`Application::top_ui`]).
    fn has_top_bar(&self) -> bool {
        false
    }

    /// Draws that bar; it is as high as what is drawn into it.
    fn top_ui(&mut self, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// Whether the application draws the whole center area itself ([`Application::center_ui`]),
    /// with its own tabs, instead of the dock. Sidebars and the bottom area stay as they are.
    fn owns_center(&self) -> bool {
        false
    }

    /// Draws the center area when [`Application::owns_center`] is true.
    fn center_ui(&mut self, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// Called once a frame before the tabs are drawn, for work that does not belong to a tab:
    /// reading what background tasks report, for example.
    fn tick(&mut self, _ctx: &egui::Context, _cx: &mut Context<'_>) {}

    /// Drawn once a frame above the window, for dialogs of the application.
    fn overlay(&mut self, _ctx: &egui::Context, _cx: &mut Context<'_>) {}

    /// Names that hold for the conditions of key bindings right now (`"when": "fileViewFocus"`),
    /// in addition to the ones of the kit and of the modules.
    fn key_context(&self) -> &'static [&'static str] {
        &[]
    }

    /// What the application wants to find again after a restart. Kept in the session of the
    /// window under the key `app`, which no module may use.
    fn save_state(&self) -> Option<Value> {
        None
    }

    /// Gets back what [`Application::save_state`] returned. Anything unusable is to be ignored.
    fn restore_state(&mut self, _state: &Value) {}

    /// Called when the window closes, after the session was saved. Stop background work here.
    fn exit(&mut self) {}

    /// Icons of the application: logical name and SVG source (`include_str!`). Registered at
    /// start-up; see `kit_icons::register`.
    fn icons(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    /// Icon packs of the application: the name of each and its SVG sources by icon name.
    fn icon_packs(&self) -> &'static [IconPack] {
        &[]
    }

    /// The mapping of the application (the content of a mapping file, see `kit_icons`): which
    /// icon its own functions have, and where it points those of the kit elsewhere.
    fn icon_mapping(&self) -> Option<&'static str> {
        None
    }

    /// Buttons of the application in the action bar of the "about" dialog, left of the close
    /// button; see [`crate::action_bar`] for their order.
    fn about_actions(&mut self, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// Additional content of the welcome page.
    fn welcome_ui(&mut self, _ui: &mut egui::Ui, _cx: &mut Context<'_>) {}

    /// Whether a command can be used right now. `None` leaves it to the kit: its own commands
    /// work as far as the kit carries them out, the application's commands are enabled.
    fn enabled(&self, _command: &str) -> Option<bool> {
        None
    }

    /// The state of a switch command of the application.
    fn checked(&self, _command: &str) -> Option<bool> {
        None
    }

    /// Carries out a command; `true` if the application handled it. It is asked first, so it can
    /// also take over a command of the kit.
    fn run(&mut self, _command: &str, _cx: &mut Context<'_>) -> bool {
        false
    }

    /// Adds items to the status bar.
    fn status_items(&self, _items: &mut StatusItems) {}

    /// The icon of a command of the application in the ribbon.
    fn command_icon(&self, _command: &str) -> Option<&'static str> {
        None
    }
}
