//! The settings of Tablion on top of the ones of the kit, and what the window reads of them.
//! Titles and descriptions are looked up in the catalogs (`setting.<key>`,
//! `setting.<key>.description`, `settings.category.<group>`); the texts here are the fallback.

use crate::pane::FileMenu;
use kit_app::{Kind, SettingDef, SettingsGroup, SettingsTab};
use kit_workspaces_view::{GroupMenu, TabMenu};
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
const TAB_MENU: &str = "Tab menu";
const GROUP_MENU: &str = "Group menu";
const FILE_MENU: &str = "File menu";

pub const TAB_CLOSE: &str = "menu.tab.close";
pub const TAB_CLOSE_LEFT: &str = "menu.tab.closeLeft";
pub const TAB_CLOSE_RIGHT: &str = "menu.tab.closeRight";
pub const TAB_CLOSE_OTHERS: &str = "menu.tab.closeOthers";
pub const TAB_PIN: &str = "menu.tab.pin";
pub const TAB_DUPLICATE: &str = "menu.tab.duplicate";
pub const TAB_MOVE: &str = "menu.tab.moveToGroup";
pub const GROUP_EDIT: &str = "menu.group.edit";
pub const GROUP_DUPLICATE: &str = "menu.group.duplicate";
pub const GROUP_MENU_CLOSE: &str = "menu.group.close";
pub const FILE_NEW_FOLDER: &str = "menu.file.newFolder";
pub const FILE_NEW_FILE: &str = "menu.file.newFile";
pub const FILE_OPEN: &str = "menu.file.open";
pub const FILE_EDIT: &str = "menu.file.edit";
pub const FILE_OPEN_WITH: &str = "menu.file.openWith";
pub const FILE_DUPLICATE: &str = "menu.file.duplicate";
pub const FILE_COPY: &str = "menu.file.copy";
pub const FILE_CUT: &str = "menu.file.cut";
pub const FILE_PASTE: &str = "menu.file.paste";
pub const FILE_COPY_PATH: &str = "menu.file.copyPath";
pub const FILE_LINK: &str = "menu.file.link";
pub const FILE_EXTRACT: &str = "menu.file.extract";
pub const FILE_COMPRESS: &str = "menu.file.compress";
pub const FILE_RENAME: &str = "menu.file.rename";
pub const FILE_TRASH: &str = "menu.file.trash";
pub const FILE_PROPERTIES: &str = "menu.file.properties";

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
    .into_iter()
    .chain(
        [
            (TAB_CLOSE, false, "Close: this tab"),
            (TAB_CLOSE_LEFT, true, "Close: tabs to the left"),
            (TAB_CLOSE_RIGHT, true, "Close: tabs to the right"),
            (TAB_CLOSE_OTHERS, true, "Close: all other tabs"),
            (TAB_PIN, true, "Pin and unpin"),
            (TAB_DUPLICATE, true, "Duplicate tab"),
            (TAB_MOVE, true, "Move to group"),
        ]
        .map(|(key, default, title)| {
            flag(key, default, title, "Show this entry in the context menu of a tab.", TAB_MENU)
        }),
    )
    .chain(
        [
            (GROUP_EDIT, "Edit group"),
            (GROUP_DUPLICATE, "Duplicate group"),
            (GROUP_MENU_CLOSE, "Close group"),
        ]
        .map(|(key, title)| {
            flag(key, true, title, "Show this entry in the context menu of a group.", GROUP_MENU)
        }),
    )
    .chain(
        [
            (FILE_NEW_FOLDER, false, "New folder"),
            (FILE_NEW_FILE, false, "New file"),
            (FILE_OPEN, true, "Open"),
            (FILE_EDIT, false, "Open in editor"),
            (FILE_OPEN_WITH, true, "Open with"),
            (FILE_DUPLICATE, true, "Duplicate"),
            (FILE_COPY, true, "Copy"),
            (FILE_CUT, true, "Cut"),
            (FILE_PASTE, false, "Paste"),
            (FILE_COPY_PATH, false, "Copy path"),
            (FILE_LINK, false, "Create link"),
            (FILE_EXTRACT, true, "Extract"),
            (FILE_COMPRESS, true, "Create archive"),
            (FILE_RENAME, true, "Rename"),
            (FILE_TRASH, true, "Delete"),
            (FILE_PROPERTIES, true, "Properties"),
        ]
        .map(|(key, default, title)| {
            flag(key, default, title, "Show this entry in the context menu of selected files.", FILE_MENU)
        }),
    )
    .collect()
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
                titled: false,
            },
            SettingsTab {
                id: "session",
                items: &["data"],
                titled: false,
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
                titled: false,
            },
            SettingsTab {
                id: "appearance",
                items: &["Appearance", "Keyboard shortcuts"],
                titled: false,
            },
            SettingsTab {
                id: "iconpacks",
                items: &["iconpacks"],
                titled: false,
            },
            SettingsTab {
                id: "iconmapping",
                items: &["iconmapping"],
                titled: false,
            },
        ],
    },
    SettingsGroup {
        id: "files",
        icon: "tree.file",
        tabs: &[SettingsTab {
            id: "files",
            items: &[FILES],
            titled: false,
        }],
    },
    SettingsGroup {
        id: "menus",
        icon: "panel.log",
        tabs: &[
            SettingsTab {
                id: "tabmenu",
                items: &[TAB_MENU],
                titled: true,
            },
            SettingsTab {
                id: "groupmenu",
                items: &[GROUP_MENU],
                titled: true,
            },
            SettingsTab {
                id: "filemenu",
                items: &[FILE_MENU],
                titled: true,
            },
        ],
    },
    SettingsGroup {
        id: "programs",
        icon: "tree.binary",
        tabs: &[SettingsTab {
            id: "programs",
            items: &["programs"],
            titled: false,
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
    pub tab_menu: TabMenu,
    pub group_menu: GroupMenu,
    pub file_menu: FileMenu,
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
            tab_menu: TabMenu {
                close: flag(TAB_CLOSE),
                close_left: flag(TAB_CLOSE_LEFT),
                close_right: flag(TAB_CLOSE_RIGHT),
                close_others: flag(TAB_CLOSE_OTHERS),
                pin: flag(TAB_PIN),
                duplicate: flag(TAB_DUPLICATE),
                move_to_group: flag(TAB_MOVE),
            },
            group_menu: GroupMenu {
                edit: flag(GROUP_EDIT),
                duplicate: flag(GROUP_DUPLICATE),
                close: flag(GROUP_MENU_CLOSE),
            },
            file_menu: FileMenu {
                new_folder: flag(FILE_NEW_FOLDER),
                new_file: flag(FILE_NEW_FILE),
                open: flag(FILE_OPEN),
                edit: flag(FILE_EDIT),
                open_with: flag(FILE_OPEN_WITH),
                duplicate: flag(FILE_DUPLICATE),
                copy: flag(FILE_COPY),
                cut: flag(FILE_CUT),
                paste: flag(FILE_PASTE),
                copy_path: flag(FILE_COPY_PATH),
                link: flag(FILE_LINK),
                extract: flag(FILE_EXTRACT),
                compress: flag(FILE_COMPRESS),
                rename: flag(FILE_RENAME),
                trash: flag(FILE_TRASH),
                properties: flag(FILE_PROPERTIES),
            },
        }
    }
}
