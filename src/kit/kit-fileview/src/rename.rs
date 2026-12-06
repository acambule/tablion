//! Renaming in the list: a text field in place of the name. Shared by the table and the grid.

use std::path::{Path, PathBuf};

use kit_app::egui::{
    self, Color32, FontId, Key, Rect, Stroke, StrokeKind, TextEdit, Ui, text::CCursor,
    text::CCursorRange,
};
use kit_app::t;

/// What is being renamed.
#[derive(Debug, Clone)]
pub(crate) struct Renaming {
    pub path: PathBuf,
    pub original: String,
    pub text: String,
    pub is_dir: bool,
    /// The field has not been shown yet: it takes the keyboard and selects the name without its
    /// extension.
    pub fresh: bool,
}

impl Renaming {
    pub fn new(path: PathBuf, label: &str, is_dir: bool) -> Self {
        Self {
            path,
            original: label.to_owned(),
            text: label.to_owned(),
            is_dir,
            fresh: true,
        }
    }
}

/// How the user left the field.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    Commit(String),
    Cancel,
}

/// Why a name cannot be taken, as the key of a text; `None` if it can.
pub(crate) fn problem(
    text: &str,
    original: &str,
    taken: &dyn Fn(&str) -> bool,
) -> Option<&'static str> {
    if text == original {
        return None;
    }
    if kit_fileops::validate_name(text).is_err() {
        return Some("rename.invalid");
    }
    taken(text).then_some("rename.exists")
}

/// How many characters of the name come before the extension (all of it for folders and for
/// names like `.gitignore`).
pub(crate) fn stem_chars(name: &str, is_dir: bool) -> usize {
    let total = name.chars().count();
    if is_dir {
        return total;
    }
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].chars().count(),
        _ => total,
    }
}

/// Draws the field in `rect`. `taken` says whether a name is used by another entry of the
/// folder. Returns how it ended, if it did.
pub(crate) fn edit(
    ui: &mut Ui,
    rect: Rect,
    font: FontId,
    state: &mut Renaming,
    taken: &dyn Fn(&str) -> bool,
) -> Option<Ended> {
    let id = ui.id().with("kit_fileview_rename");
    if state.fresh {
        let mut te = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let end = stem_chars(&state.text, state.is_dir);
        te.cursor
            .set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(end))));
        te.store(ui.ctx(), id);
    }
    let bad = problem(&state.text, &state.original, taken);
    let response = ui.put(
        rect,
        TextEdit::singleline(&mut state.text)
            .id(id)
            .font(font)
            .desired_width(rect.width())
            .margin(egui::Margin::symmetric(3, 0)),
    );
    if state.fresh {
        response.request_focus();
        state.fresh = false;
    }
    if let Some(key) = bad {
        ui.painter().rect_stroke(
            rect,
            2.0,
            Stroke::new(1.5, Color32::from_rgb(220, 60, 60)),
            StrokeKind::Outside,
        );
        response.clone().on_hover_text(t(key));
    }
    let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
    if escape {
        return Some(Ended::Cancel);
    }
    if response.lost_focus() {
        if bad.is_some() {
            // A wrong name is not taken. Enter keeps the field open; leaving it drops the change.
            if enter {
                response.request_focus();
                return None;
            }
            return Some(Ended::Cancel);
        }
        if state.text == state.original {
            return Some(Ended::Cancel);
        }
        return Some(Ended::Commit(state.text.clone()));
    }
    None
}

/// Whether `path` and `other` are in the same folder.
pub(crate) fn same_folder(path: &Path, other: &Path) -> bool {
    path.parent() == other.parent()
}
