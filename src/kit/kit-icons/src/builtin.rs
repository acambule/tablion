//! Logical icon names mapped to the embedded SVG files in `builtin/`.
//! Most are Codicons (see `builtin/README.md` for licenses and own drawings).

use std::sync::RwLock;

/// Logical name and SVG source of every built-in icon, sorted by name.
pub const ICONS: &[(&str, &str)] = &[
    ("activity.explorer", include_str!("../builtin/files.svg")),
    (
        "activity.files",
        include_str!("../builtin/folder-opened.svg"),
    ),
    (
        "activity.history",
        include_str!("../builtin/debug-restart.svg"),
    ),
    ("activity.media", include_str!("../builtin/file-media.svg")),
    ("activity.notes", include_str!("../builtin/rename.svg")),
    (
        "activity.references",
        include_str!("../builtin/references.svg"),
    ),
    ("activity.settings", include_str!("../builtin/settings.svg")),
    ("add", include_str!("../builtin/add.svg")),
    ("app.quit", include_str!("../builtin/sign-out.svg")),
    ("close", include_str!("../builtin/close.svg")),
    ("copy", include_str!("../builtin/copy.svg")),
    ("dialog.cancel", include_str!("../builtin/circle-slash.svg")),
    ("edit.cut", include_str!("../builtin/cut.svg")),
    ("edit.paste", include_str!("../builtin/paste.svg")),
    ("edit.redo", include_str!("../builtin/redo.svg")),
    ("edit.undo", include_str!("../builtin/discard.svg")),
    ("file.new", include_str!("../builtin/new-file.svg")),
    ("file.open", include_str!("../builtin/folder-opened.svg")),
    ("file.save", include_str!("../builtin/save.svg")),
    ("help.about", include_str!("../builtin/info.svg")),
    ("help.shortcuts", include_str!("../builtin/record-keys.svg")),
    ("menu", include_str!("../builtin/menu.svg")),
    ("nav.back", include_str!("../builtin/arrow-left.svg")),
    ("nav.forward", include_str!("../builtin/arrow-right.svg")),
    ("nav.up", include_str!("../builtin/arrow-up.svg")),
    ("panel.log", include_str!("../builtin/list-selection.svg")),
    (
        "panel.messages",
        include_str!("../builtin/comment-discussion.svg"),
    ),
    (
        "panel.properties",
        include_str!("../builtin/symbol-variable.svg"),
    ),
    ("panel.welcome", include_str!("../builtin/home.svg")),
    ("path.accept", include_str!("../builtin/check.svg")),
    ("path.edit", include_str!("../builtin/edit.svg")),
    ("refresh", include_str!("../builtin/refresh.svg")),
    ("search", include_str!("../builtin/search.svg")),
    ("status.bottom", include_str!("../builtin/layout-panel.svg")),
    ("status.language", include_str!("../builtin/globe.svg")),
    ("tab.close", include_str!("../builtin/close.svg")),
    ("tab.closeAll", include_str!("../builtin/close-all.svg")),
    ("tab.move", include_str!("../builtin/multiple-windows.svg")),
    ("tab.pin", include_str!("../builtin/pin.svg")),
    ("tab.pinned", include_str!("../builtin/pinned.svg")),
    ("trash", include_str!("../builtin/trash.svg")),
    ("tree.binary", include_str!("../builtin/file-binary.svg")),
    (
        "tree.chevronDown",
        include_str!("../builtin/chevron-down.svg"),
    ),
    (
        "tree.chevronRight",
        include_str!("../builtin/chevron-right.svg"),
    ),
    ("tree.code", include_str!("../builtin/file-code.svg")),
    (
        "tree.collapseAll",
        include_str!("../builtin/collapse-all.svg"),
    ),
    ("tree.file", include_str!("../builtin/file.svg")),
    ("tree.folder", include_str!("../builtin/folder.svg")),
    (
        "tree.folderOpen",
        include_str!("../builtin/folder-opened.svg"),
    ),
    ("tree.json", include_str!("../builtin/json.svg")),
    ("tree.markdown", include_str!("../builtin/markdown.svg")),
    ("tree.media", include_str!("../builtin/file-media.svg")),
    ("tree.newFile", include_str!("../builtin/new-file.svg")),
    ("tree.newFolder", include_str!("../builtin/new-folder.svg")),
    ("tree.pdf", include_str!("../builtin/file-pdf.svg")),
    ("tree.text", include_str!("../builtin/file-text.svg")),
    ("tree.zip", include_str!("../builtin/file-zip.svg")),
    ("view.compact", include_str!("../builtin/view-compact.svg")),
    ("view.details", include_str!("../builtin/view-details.svg")),
    ("view.hidden", include_str!("../builtin/eye.svg")),
    ("view.icons", include_str!("../builtin/view-icons.svg")),
    (
        "view.sidebar",
        include_str!("../builtin/layout-sidebar-left.svg"),
    ),
    ("view.theme", include_str!("../builtin/symbol-color.svg")),
    ("window.close", include_str!("../builtin/close.svg")),
    (
        "window.maximize",
        include_str!("../builtin/chrome-maximize.svg"),
    ),
    (
        "window.minimize",
        include_str!("../builtin/chrome-minimize.svg"),
    ),
    (
        "window.restore",
        include_str!("../builtin/chrome-restore.svg"),
    ),
];

/// Icons added by the application, see [`register`].
static EXTRA: RwLock<Vec<(&'static str, &'static str)>> = RwLock::new(Vec::new());

/// Adds icons of the application: a logical name and the SVG source (`include_str!`). A name
/// that is registered again, also one of the built-in set, takes the new source. Call it before
/// the icon is first drawn.
pub fn register(icons: &[(&'static str, &'static str)]) {
    let Ok(mut extra) = EXTRA.write() else {
        return;
    };
    for &(name, source) in icons {
        match extra.iter_mut().find(|(n, _)| *n == name) {
            Some(entry) => entry.1 = source,
            None => extra.push((name, source)),
        }
    }
}

/// The logical names registered by the application.
pub fn registered() -> Vec<&'static str> {
    EXTRA
        .read()
        .map(|e| e.iter().map(|(n, _)| *n).collect())
        .unwrap_or_default()
}

/// SVG source for a logical icon name: the application's own first, then the built-in set.
pub fn svg(name: &str) -> Option<&'static str> {
    let own = EXTRA
        .read()
        .ok()
        .and_then(|e| e.iter().find(|(n, _)| *n == name).map(|(_, s)| *s));
    own.or_else(|| {
        ICONS
            .binary_search_by_key(&name, |(n, _)| n)
            .ok()
            .map(|i| ICONS[i].1)
    })
}
