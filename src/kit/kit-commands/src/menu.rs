//! The default menu bar as data. Menu and ribbon draw from commands, not from code: an entry is
//! the id of a command, and the label comes from the catalogs.

use kit_i18n::{Language, t_in};

/// An entry of a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Command(&'static str),
    /// A submenu whose entries the application supplies at run time (for example recent files).
    /// Its title is the text of `submenu.<id>`.
    Dynamic(&'static str),
    Separator,
}

/// A menu of the menu bar. Its `id` is a category; the title is the text of `category.<id>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub id: &'static str,
    pub items: Vec<MenuItem>,
}

impl Menu {
    /// The title in a language.
    pub fn title_in(&self, language: Language) -> String {
        t_in(language, &format!("category.{}", self.id)).to_owned()
    }

    /// The command ids of the menu, without separators.
    pub fn commands(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.items.iter().filter_map(|i| match i {
            MenuItem::Command(id) => Some(*id),
            MenuItem::Dynamic(_) | MenuItem::Separator => None,
        })
    }
}

/// The title of a dynamic submenu in a language.
pub fn dynamic_title_in(language: Language, id: &str) -> String {
    t_in(language, &format!("submenu.{id}")).to_owned()
}

use MenuItem::{Command as C, Separator as S};

/// The menu bar every application starts with, from left to right. The application adds its own
/// menus and entries to this list.
pub fn default_menus() -> Vec<Menu> {
    let menu = |id, items: &[MenuItem]| Menu {
        id,
        items: items.to_vec(),
    };
    vec![
        menu(
            "file",
            &[
                C("app.new"),
                C("app.open"),
                S,
                C("app.save"),
                C("app.saveAs"),
                C("app.saveAll"),
                S,
                C("app.closeTab"),
                C("app.closeAllTabs"),
                S,
                C("app.settings"),
                S,
                C("app.quit"),
            ],
        ),
        menu("edit", &[C("app.undo"), C("app.redo")]),
        menu(
            "view",
            &[
                C("app.nextTab"),
                C("app.previousTab"),
                S,
                C("app.toggleSidebar"),
                C("app.toggleBottomPanel"),
                C("app.toggleActivityBar"),
                C("app.moveActivityBar"),
                C("app.toggleStatusBar"),
                C("app.toggleRibbon"),
                C("app.toggleFullscreen"),
                S,
                C("app.switchLanguage"),
                C("app.switchTheme"),
            ],
        ),
        menu(
            "help",
            &[
                C("app.showWelcome"),
                C("app.showShortcuts"),
                S,
                C("app.about"),
            ],
        ),
    ]
}
