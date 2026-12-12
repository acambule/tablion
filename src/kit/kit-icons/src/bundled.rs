//! The packs the kit brings along: the SVG files in `packs/`, by their file names.

pub(crate) const CODICONS: &[(&str, &str)] = &[
    ("add", include_str!("../packs/codicons/add.svg")),
    (
        "arrow-left",
        include_str!("../packs/codicons/arrow-left.svg"),
    ),
    (
        "arrow-right",
        include_str!("../packs/codicons/arrow-right.svg"),
    ),
    ("arrow-up", include_str!("../packs/codicons/arrow-up.svg")),
    ("check", include_str!("../packs/codicons/check.svg")),
    (
        "chevron-down",
        include_str!("../packs/codicons/chevron-down.svg"),
    ),
    (
        "chevron-right",
        include_str!("../packs/codicons/chevron-right.svg"),
    ),
    (
        "chrome-maximize",
        include_str!("../packs/codicons/chrome-maximize.svg"),
    ),
    (
        "chrome-minimize",
        include_str!("../packs/codicons/chrome-minimize.svg"),
    ),
    (
        "chrome-restore",
        include_str!("../packs/codicons/chrome-restore.svg"),
    ),
    (
        "circle-slash",
        include_str!("../packs/codicons/circle-slash.svg"),
    ),
    ("close-all", include_str!("../packs/codicons/close-all.svg")),
    ("close", include_str!("../packs/codicons/close.svg")),
    (
        "collapse-all",
        include_str!("../packs/codicons/collapse-all.svg"),
    ),
    (
        "comment-discussion",
        include_str!("../packs/codicons/comment-discussion.svg"),
    ),
    ("copy", include_str!("../packs/codicons/copy.svg")),
    (
        "debug-restart",
        include_str!("../packs/codicons/debug-restart.svg"),
    ),
    ("discard", include_str!("../packs/codicons/discard.svg")),
    ("edit", include_str!("../packs/codicons/edit.svg")),
    ("eye", include_str!("../packs/codicons/eye.svg")),
    (
        "file-binary",
        include_str!("../packs/codicons/file-binary.svg"),
    ),
    ("file-code", include_str!("../packs/codicons/file-code.svg")),
    (
        "file-media",
        include_str!("../packs/codicons/file-media.svg"),
    ),
    ("file-pdf", include_str!("../packs/codicons/file-pdf.svg")),
    ("file-text", include_str!("../packs/codicons/file-text.svg")),
    ("file-zip", include_str!("../packs/codicons/file-zip.svg")),
    ("file", include_str!("../packs/codicons/file.svg")),
    ("files", include_str!("../packs/codicons/files.svg")),
    (
        "folder-opened",
        include_str!("../packs/codicons/folder-opened.svg"),
    ),
    ("folder", include_str!("../packs/codicons/folder.svg")),
    ("globe", include_str!("../packs/codicons/globe.svg")),
    ("home", include_str!("../packs/codicons/home.svg")),
    ("info", include_str!("../packs/codicons/info.svg")),
    ("json", include_str!("../packs/codicons/json.svg")),
    (
        "layout-panel",
        include_str!("../packs/codicons/layout-panel.svg"),
    ),
    (
        "layout-sidebar-left",
        include_str!("../packs/codicons/layout-sidebar-left.svg"),
    ),
    (
        "list-selection",
        include_str!("../packs/codicons/list-selection.svg"),
    ),
    ("markdown", include_str!("../packs/codicons/markdown.svg")),
    ("menu", include_str!("../packs/codicons/menu.svg")),
    (
        "multiple-windows",
        include_str!("../packs/codicons/multiple-windows.svg"),
    ),
    ("new-file", include_str!("../packs/codicons/new-file.svg")),
    (
        "new-folder",
        include_str!("../packs/codicons/new-folder.svg"),
    ),
    ("pin", include_str!("../packs/codicons/pin.svg")),
    ("pinned", include_str!("../packs/codicons/pinned.svg")),
    (
        "record-keys",
        include_str!("../packs/codicons/record-keys.svg"),
    ),
    ("redo", include_str!("../packs/codicons/redo.svg")),
    (
        "references",
        include_str!("../packs/codicons/references.svg"),
    ),
    ("refresh", include_str!("../packs/codicons/refresh.svg")),
    ("rename", include_str!("../packs/codicons/rename.svg")),
    ("save", include_str!("../packs/codicons/save.svg")),
    ("search", include_str!("../packs/codicons/search.svg")),
    ("settings", include_str!("../packs/codicons/settings.svg")),
    ("sign-out", include_str!("../packs/codicons/sign-out.svg")),
    (
        "sort-precedence",
        include_str!("../packs/codicons/sort-precedence.svg"),
    ),
    (
        "symbol-color",
        include_str!("../packs/codicons/symbol-color.svg"),
    ),
    (
        "symbol-variable",
        include_str!("../packs/codicons/symbol-variable.svg"),
    ),
    ("table", include_str!("../packs/codicons/table.svg")),
    ("trash", include_str!("../packs/codicons/trash.svg")),
];

pub(crate) const KIT: &[(&str, &str)] = &[
    ("cut", include_str!("../packs/kit/cut.svg")),
    ("paste", include_str!("../packs/kit/paste.svg")),
    (
        "view-compact",
        include_str!("../packs/kit/view-compact.svg"),
    ),
    (
        "view-details",
        include_str!("../packs/kit/view-details.svg"),
    ),
    ("view-icons", include_str!("../packs/kit/view-icons.svg")),
];
