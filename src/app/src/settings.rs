//! The settings of Tablion on top of the ones of the kit, and what the window reads of them.
//! Titles and descriptions are looked up in the catalogs (`setting.<key>`,
//! `setting.<key>.description`, `settings.category.<group>`); the texts here are the fallback.

use kit_app::{Kind, SettingDef, SettingsGroup, SettingsTab};
use serde_json::Value;

pub const GROUP_CREATION: &str = "group_creation_behavior";
pub const MIDDLE_CLICK: &str = "middle_click_new_tab_behavior";
pub const GROUP_CLOSE: &str = "show_group_tab_close_icons";
pub const FILE_CLOSE: &str = "show_file_tab_close_icons";
pub const DOUBLE_CLICK: &str = "application_double_click_behavior";
pub const EDITOR: &str = "tablion_editor";
pub const OPEN_WITH_ALL: &str = "open_with_all_programs";

const TABS: &str = "Tabs";
const FILES: &str = "Files";

pub fn definitions() -> Vec<SettingDef> {
    let choice = |key, options, default: &str, title, description, category| SettingDef {
        key,
        kind: Kind::Choice(options),
        default: Value::String(default.to_owned()),
        description,
        title,
        category,
    };
    let flag = |key, default, title, description, category| SettingDef {
        key,
        kind: Kind::Bool,
        default: Value::Bool(default),
        description,
        title,
        category,
    };
    vec![
        choice(
            GROUP_CREATION,
            &["default_tab", "copy_tabs"],
            "default_tab",
            "New groups",
            "What a new group starts with: \"default_tab\" (one tab, like the one shown) or \"copy_tabs\" (copies of all tabs of the group).",
            TABS,
        ),
        choice(
            MIDDLE_CLICK,
            &["background", "foreground"],
            "background",
            "Middle click on a folder",
            "The tab a middle click on a folder opens: \"background\" (it stays behind) or \"foreground\" (it is shown at once).",
            TABS,
        ),
        flag(
            FILE_CLOSE,
            false,
            "Close signs on all tabs",
            "Draw the close sign on every tab, not only on the shown tab and under the pointer.",
            TABS,
        ),
        flag(
            GROUP_CLOSE,
            false,
            "Close signs on groups",
            "Draw a close sign on groups (on the shown group and under the pointer).",
            TABS,
        ),
        choice(
            DOUBLE_CLICK,
            &["start", "edit"],
            "start",
            "Double click on a program",
            "What a double click on a program or script does: \"start\" it, or \"edit\" it when it is a text file.",
            FILES,
        ),
        SettingDef {
            key: EDITOR,
            kind: Kind::Path,
            default: Value::String(String::new()),
            description: "The command of the editor for \"Open in editor\", for example `kate -n`. The environment variable TABLION_EDITOR wins. Empty: the program of the desktop for the type.",
            title: "Editor",
            category: FILES,
        },
        flag(
            OPEN_WITH_ALL,
            false,
            "All programs in \"Open with\"",
            "Offer programs that ask not to be shown in menus (NoDisplay in their desktop entry), for example Okular for text files.",
            FILES,
        ),
    ]
}

/// The groups of the dialog of the settings, as the old version had them.
pub const GROUPS: &[SettingsGroup] = &[
    SettingsGroup {
        id: "general",
        icon: "activity.settings",
        tabs: &[
            SettingsTab {
                id: "general",
                items: &["window.language", TABS],
            },
            SettingsTab {
                id: "session",
                items: &["data"],
            },
        ],
    },
    SettingsGroup {
        id: "interface",
        icon: "view.theme",
        tabs: &[
            SettingsTab {
                id: "window",
                items: &["Window"],
            },
            SettingsTab {
                id: "appearance",
                items: &["Appearance", "Keyboard shortcuts"],
            },
        ],
    },
    SettingsGroup {
        id: "files",
        icon: "tree.file",
        tabs: &[SettingsTab {
            id: "files",
            items: &[FILES],
        }],
    },
    SettingsGroup {
        id: "programs",
        icon: "tree.binary",
        tabs: &[SettingsTab {
            id: "programs",
            items: &["programs"],
        }],
    },
];

/// What the window reads of the settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// A new group starts with copies of all tabs.
    pub copy_group_tabs: bool,
    /// A tab opened by the middle button is shown at once.
    pub middle_click_foreground: bool,
    pub file_tab_close: bool,
    pub group_close: bool,
    /// A double click on a program edits it (when it is text).
    pub double_click_edits: bool,
    pub editor: String,
    pub open_with_all: bool,
}

impl Options {
    pub fn read(setting: impl Fn(&str) -> Value) -> Self {
        let text = |key: &str| setting(key).as_str().unwrap_or_default().to_owned();
        let flag = |key: &str| setting(key).as_bool().unwrap_or(false);
        Self {
            copy_group_tabs: text(GROUP_CREATION) == "copy_tabs",
            middle_click_foreground: text(MIDDLE_CLICK) == "foreground",
            file_tab_close: flag(FILE_CLOSE),
            group_close: flag(GROUP_CLOSE),
            double_click_edits: text(DOUBLE_CLICK) == "edit",
            editor: text(EDITOR),
            open_with_all: flag(OPEN_WITH_ALL),
        }
    }
}
