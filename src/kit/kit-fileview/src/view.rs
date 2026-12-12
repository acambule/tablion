//! Drawing the explorer: headline with tools, the tree with icons, selection, keyboard, context
//! menu, naming in place and dragging. It draws and reports what the user wants; the module
//! carries it out.

use std::path::{Path, PathBuf};

use kit_app::egui::{
    self, Align2, Color32, FontId, Rect, RichText, Sense, TextureId, Ui, pos2, vec2,
};
use kit_app::t;
use kit_fs::{FileIcon, FolderTree, Fs, Kind, Row, Status, Tone, file_icon};
use kit_icons::IconManager;

pub(crate) const INDENT: f32 = 14.0;
pub(crate) const ICON: f32 = 16.0;
pub(crate) const CHEVRON: f32 = 16.0;
pub(crate) const PAD: f32 = 8.0;

/// The size of the body font (not the height of its line).
pub(crate) fn body_size(ui: &Ui) -> f32 {
    egui::TextStyle::Body.resolve(ui.style()).size
}
const TREE_ID: &str = "kit_fileview_tree";

/// What the user asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Wish {
    Open { path: PathBuf, preview: bool },
    ChooseFolder,
    CloseFolder,
    Refresh,
    CollapseAll,
    New { parent: PathBuf, as_dir: bool },
    Rename(PathBuf),
    Delete(PathBuf),
    Duplicate(PathBuf),
    CopyPath(PathBuf),
    CopyRelativePath(PathBuf),
    Reveal(PathBuf),
    Move { from: PathBuf, to: PathBuf },
    EditCommit,
    EditCancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EditKind {
    New { parent: PathBuf, as_dir: bool },
    Rename { path: PathBuf },
}

/// The input line in the tree.
#[derive(Clone, Debug)]
pub(crate) struct Edit {
    pub kind: EditKind,
    pub text: String,
    pub error: Option<String>,
    /// Take the focus the next time it is drawn.
    pub fresh: bool,
    /// The field has had the focus; losing it afterwards cancels.
    seen_focus: bool,
}

impl Edit {
    pub fn new(kind: EditKind, text: String) -> Self {
        Self {
            kind,
            text,
            error: None,
            fresh: true,
            seen_focus: false,
        }
    }

    pub fn fail(&mut self, error: String) {
        self.error = Some(error);
        self.fresh = true;
        self.seen_focus = false;
    }
}

/// What is drawn and does not belong into the tree.
#[derive(Default)]
pub(crate) struct ViewState {
    pub edit: Option<Edit>,
    /// Whether the tree had the keyboard in the last frame.
    pub focused: bool,
    pub request_focus: bool,
    /// Make this row visible when drawing the next time.
    pub scroll_to: Option<PathBuf>,
    drag: Option<PathBuf>,
}

/// Whether `from` may be dropped into the folder `to`: not into itself or below, and not where it
/// already is.
pub(crate) fn can_drop(from: &Path, to: &Path) -> bool {
    !to.starts_with(from) && from.parent() != Some(to)
}

/// The folder in which "new" creates: the selected folder, else the one of the selected file,
/// else the root.
pub(crate) fn new_parent(tree: &FolderTree) -> PathBuf {
    match tree.selected() {
        Some(p) if p.is_dir() => p.to_owned(),
        Some(p) => p.parent().unwrap_or(tree.root()).to_owned(),
        None => tree.root().to_owned(),
    }
}

/// The label with a sign behind it while the folder is read, only partly read, or unreadable.
pub(crate) fn mark(row: &Row) -> String {
    match row.status {
        Status::Ready => row.label.clone(),
        Status::Loading => format!("{} …", row.label),
        Status::Incomplete => format!("{} !", row.label),
        Status::Failed => format!("{} ×", row.label),
    }
}

pub(crate) fn tone_color(tone: Tone, dark: bool, plain: Color32) -> Color32 {
    let pick = |d: [u8; 3], l: [u8; 3]| {
        let c = if dark { d } else { l };
        Color32::from_rgb(c[0], c[1], c[2])
    };
    match tone {
        Tone::Folder | Tone::Plain => plain,
        Tone::Code => pick([0x6c, 0xb6, 0xff], [0x0b, 0x67, 0xc2]),
        Tone::Project => pick([0xc5, 0x86, 0xc0], [0x8e, 0x3b, 0x8a]),
        Tone::Markup => pick([0xe9, 0xa1, 0x5b], [0xb4, 0x64, 0x0d]),
        Tone::Data => pick([0xe5, 0xc0, 0x7b], [0x9a, 0x6e, 0x00]),
        Tone::Doc => pick([0x8f, 0xbf, 0x7f], [0x3f, 0x7f, 0x3f]),
        Tone::Image => pick([0xd8, 0x8f, 0xc5], [0x9c, 0x3f, 0x8a]),
        Tone::Binary => plain.gamma_multiply(0.7),
    }
}

pub(crate) fn paint_icon(
    ui: &Ui,
    icons: &mut IconManager,
    name: &str,
    center: egui::Pos2,
    color: Color32,
) {
    paint_icon_scaled(ui, icons, name, center, color, 1.0);
}

/// Like [`paint_icon`], `scale` times as big.
pub(crate) fn paint_icon_scaled(
    ui: &Ui,
    icons: &mut IconManager,
    name: &str,
    center: egui::Pos2,
    color: Color32,
    scale: f32,
) {
    let size = scale
        * if name.starts_with("tree.chevron") {
            14.0
        } else {
            ICON
        };
    if let Some(texture) = icons.texture(ui.ctx(), name, size) {
        paint_texture(
            ui,
            texture,
            Rect::from_center_size(center, vec2(size, size)),
            color,
        );
    }
}

fn paint_texture(ui: &Ui, texture: TextureId, rect: Rect, color: Color32) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(texture, rect, uv, color);
}

fn tool_button(ui: &mut Ui, icons: &mut IconManager, icon: &str, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    paint_icon(ui, icons, icon, rect.center(), ui.visuals().text_color());
    response.on_hover_text(tip).clicked()
}

impl ViewState {
    /// Draws the view into the sidebar.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        tree: Option<&mut FolderTree>,
        fs: &mut Fs,
        icons: &mut IconManager,
    ) -> Vec<Wish> {
        let mut wishes = Vec::new();
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            ui.label(
                RichText::new(t("view.explorer").to_uppercase())
                    .small()
                    .strong(),
            );
            if let Some(tree) = tree.as_deref() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    if tool_button(
                        ui,
                        icons,
                        "tree.collapseAll",
                        t("command.explorer.collapseAll"),
                    ) {
                        wishes.push(Wish::CollapseAll);
                    }
                    if tool_button(ui, icons, "refresh", t("command.explorer.refresh")) {
                        wishes.push(Wish::Refresh);
                    }
                    for (icon, command, as_dir) in [
                        ("tree.newFolder", "command.explorer.newFolder", true),
                        ("tree.newFile", "command.explorer.newFile", false),
                    ] {
                        if tool_button(ui, icons, icon, t(command)) {
                            wishes.push(Wish::New {
                                parent: new_parent(tree),
                                as_dir,
                            });
                        }
                    }
                });
            }
        });
        ui.add_space(4.0);
        let Some(tree) = tree else {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(PAD);
                ui.label(t("explorer.no_folder"));
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(PAD);
                if ui.button(t("command.explorer.openFolder")).clicked() {
                    wishes.push(Wish::ChooseFolder);
                }
            });
            self.focused = false;
            return wishes;
        };
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            // Cut off instead of wider: a long name must not blow up the sidebar.
            let label = egui::Label::new(RichText::new(tree.root_name()).strong())
                .truncate()
                .sense(Sense::click());
            let width = (ui.available_width() - PAD).max(0.0);
            let response = ui
                .add_sized([width, 18.0], label)
                .on_hover_text(tree.root().display().to_string());
            kit_icons::context_menu(&response, |ui| root_menu(ui, tree.root(), &mut wishes));
        });
        ui.add_space(2.0);
        self.tree(ui, tree, fs, icons, &mut wishes);
        wishes
    }

    fn tree(
        &mut self,
        ui: &mut Ui,
        tree: &mut FolderTree,
        fs: &mut Fs,
        icons: &mut IconManager,
        wishes: &mut Vec<Wish>,
    ) {
        let row_height = (ui.text_style_height(&egui::TextStyle::Body) + 6.0).max(24.0);
        let area = ui.available_rect_before_wrap();
        let id = egui::Id::new(TREE_ID);
        // The whole area can have the focus; the arrow keys then stay with the tree.
        let focus = ui.interact(area, id, Sense::focusable_noninteractive());
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
        let pressed_inside =
            ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(area);
        if std::mem::take(&mut self.request_focus) || pressed_inside {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = focus.has_focus() || ui.memory(|m| m.has_focus(id));
        self.focused = focused && self.edit.is_none();
        if self.focused {
            let rows = tree.rows(fs);
            self.keys(ui, tree, &rows, wishes);
        }

        let rows = tree.rows(fs);
        // The input line is a row of its own for something new, and takes the place of the name
        // when renaming. `None` stands for the new line.
        let mut lines: Vec<(Option<Row>, usize)> = rows
            .into_iter()
            .map(|r| {
                let depth = r.depth;
                (Some(r), depth)
            })
            .collect();
        let mut edit_line = None;
        match self.edit.as_ref().map(|e| &e.kind) {
            Some(EditKind::New { parent, .. }) => {
                let at = lines
                    .iter()
                    .position(|(r, _)| r.as_ref().is_some_and(|r| r.path == *parent))
                    .map_or(0, |i| i + 1);
                let depth = if at == 0 { 0 } else { lines[at - 1].1 + 1 };
                lines.insert(at, (None, depth));
                edit_line = Some(at);
            }
            Some(EditKind::Rename { path }) => {
                edit_line = lines
                    .iter()
                    .position(|(r, _)| r.as_ref().is_some_and(|r| r.path == *path));
            }
            None => {}
        }

        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("kit_fileview_scroll")
            .auto_shrink([false, false]);
        let target = self.scroll_to.take().or_else(|| match &self.edit {
            Some(e) if e.fresh => match &e.kind {
                EditKind::New { parent, .. } => Some(parent.clone()),
                EditKind::Rename { path } => Some(path.clone()),
            },
            _ => None,
        });
        if let Some(i) = target.and_then(|t| {
            lines
                .iter()
                .position(|(r, _)| r.as_ref().is_some_and(|r| r.path == t))
        }) {
            // A little above, so that the row does not stick to the edge.
            scroll = scroll.vertical_scroll_offset((i as f32 - 2.0).max(0.0) * row_height);
        }

        let pointer = ui.ctx().pointer_latest_pos();
        let selected = tree.selected().map(Path::to_owned);
        let mut over_row = false;
        let mut drop_into: Option<PathBuf> = None;
        let mut clicked: Option<(Row, bool)> = None;
        let mut right_clicked: Option<PathBuf> = None;
        scroll.show_rows(ui, row_height, lines.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let (row, depth) = &lines[i];
                let width = ui.available_width();
                let (rect, response) =
                    ui.allocate_exact_size(vec2(width, row_height), Sense::click_and_drag());
                let x = rect.min.x + PAD + *depth as f32 * INDENT;
                let editing = edit_line == Some(i);
                let is_selected = row
                    .as_ref()
                    .is_some_and(|r| selected.as_ref() == Some(&r.path));
                let visuals = ui.visuals();
                let mut color = visuals.text_color();
                if is_selected || editing {
                    let fill = if focused && !editing {
                        color = visuals.selection.stroke.color;
                        visuals.selection.bg_fill
                    } else {
                        visuals.widgets.inactive.weak_bg_fill
                    };
                    ui.painter().rect_filled(rect, 0.0, fill);
                } else if response.hovered() {
                    let fill = visuals.widgets.hovered.weak_bg_fill;
                    ui.painter().rect_filled(rect, 0.0, fill);
                }
                let (is_dir, expanded, name) = match (row, &self.edit) {
                    (Some(r), _) => (r.kind == Kind::Dir, r.expanded, r.label.clone()),
                    (None, Some(e)) => (
                        matches!(e.kind, EditKind::New { as_dir: true, .. }),
                        false,
                        e.text.clone(),
                    ),
                    (None, None) => continue,
                };
                let cy = rect.center().y;
                if is_dir {
                    let chevron = if expanded {
                        "tree.chevronDown"
                    } else {
                        "tree.chevronRight"
                    };
                    paint_icon(ui, icons, chevron, pos2(x + CHEVRON / 2.0, cy), color);
                }
                let FileIcon { icon, tone } =
                    file_icon(name.rsplit('/').next().unwrap_or(&name), is_dir, expanded);
                let plain = ui.visuals().text_color();
                let tint = if color == plain {
                    tone_color(tone, ui.visuals().dark_mode, plain)
                } else {
                    color
                };
                paint_icon(ui, icons, icon, pos2(x + CHEVRON + ICON / 2.0, cy), tint);
                let text_x = x + CHEVRON + ICON + 6.0;
                if editing {
                    if let Some(edit) = self.edit.as_mut() {
                        let field = Rect::from_min_max(
                            pos2(text_x, rect.min.y + 2.0),
                            pos2((rect.max.x - 6.0).max(text_x + 20.0), rect.max.y - 2.0),
                        );
                        edit_field(ui, field, edit, wishes);
                    }
                    continue;
                }
                let Some(row) = row else { continue };
                let clip = Rect::from_min_max(pos2(text_x, rect.min.y), rect.max);
                ui.painter()
                    .with_clip_rect(clip.intersect(ui.clip_rect()))
                    .text(
                        pos2(text_x, cy),
                        Align2::LEFT_CENTER,
                        mark(row),
                        FontId::proportional(body_size(ui)),
                        color,
                    );
                // Dragging: entries can be dropped into a folder.
                if response.drag_started() {
                    self.drag = Some(row.path.clone());
                }
                if let (Some(from), Some(p)) = (&self.drag, pointer)
                    && rect.contains(p)
                {
                    over_row = true;
                    if row.kind == Kind::Dir && can_drop(from, &row.path) {
                        drop_into = Some(row.path.clone());
                        ui.painter().rect_stroke(
                            rect.shrink(1.0),
                            3.0,
                            ui.visuals().selection.stroke,
                            egui::StrokeKind::Inside,
                        );
                    }
                }
                if response.clicked() || response.double_clicked() {
                    clicked = Some((row.clone(), response.double_clicked()));
                }
                if response.secondary_clicked() {
                    right_clicked = Some(row.path.clone());
                }
                kit_icons::context_menu(&response, |ui| row_menu(ui, row, wishes));
            }
        });
        // An error of the input line stands below the tree, where it is always visible.
        if let Some(error) = self.edit.as_ref().and_then(|e| e.error.as_deref()) {
            let text = ui.painter().layout(
                error.to_owned(),
                FontId::proportional(body_size(ui)),
                ui.visuals().error_fg_color,
                (area.width() - 2.0 * PAD).max(40.0),
            );
            let at = pos2(area.min.x + PAD, area.max.y - text.size().y - PAD);
            let back = Rect::from_min_size(at, text.size()).expand(4.0);
            ui.painter()
                .rect_filled(back, 4.0, ui.visuals().extreme_bg_color);
            ui.painter().galley(at, text, ui.visuals().error_fg_color);
        }
        if let Some(path) = right_clicked {
            tree.select(Some(path));
        }
        // Releasing: into a folder, else below the rows into the root; Esc cancels.
        if let Some(from) = self.drag.clone() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.drag = None;
            } else if ui.input(|i| i.pointer.any_released()) {
                self.drag = None;
                let inside = pointer.is_some_and(|p| area.contains(p));
                let root = (inside && !over_row && can_drop(&from, tree.root()))
                    .then(|| tree.root().to_owned());
                if let Some(to) = drop_into.or(root) {
                    wishes.push(Wish::Move { from, to });
                }
            }
        }
        if let Some((row, double)) = clicked {
            ui.memory_mut(|m| m.request_focus(id));
            tree.select(Some(row.path.clone()));
            match row.kind {
                Kind::Dir if !double => tree.toggle(&row.path),
                Kind::Dir => {}
                Kind::File | Kind::Other => wishes.push(Wish::Open {
                    path: row.path,
                    preview: !double,
                }),
            }
        }
    }

    /// Arrows move and fold, Enter opens, space previews.
    fn keys(&mut self, ui: &mut Ui, tree: &mut FolderTree, rows: &[Row], wishes: &mut Vec<Wish>) {
        use egui::{Key, Modifiers};
        if rows.is_empty() {
            return;
        }
        let key = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let current = tree
            .selected()
            .and_then(|s| rows.iter().position(|r| r.path == s));
        let last = rows.len() - 1;
        let mut go = |tree: &mut FolderTree, i: usize| {
            let path = rows[i.min(last)].path.clone();
            tree.select(Some(path.clone()));
            self.scroll_to = Some(path);
        };
        if key(Key::ArrowDown) {
            go(tree, current.map_or(0, |i| i + 1));
        } else if key(Key::ArrowUp) {
            go(tree, current.map_or(0, |i| i.saturating_sub(1)));
        } else if key(Key::Home) {
            go(tree, 0);
        } else if key(Key::End) {
            go(tree, last);
        } else if key(Key::PageDown) {
            go(tree, current.map_or(0, |i| i + 10));
        } else if key(Key::PageUp) {
            go(tree, current.map_or(0, |i| i.saturating_sub(10)));
        } else if let Some(i) = current {
            let row = &rows[i];
            let is_dir = row.kind == Kind::Dir;
            if key(Key::ArrowRight) {
                if is_dir && !row.expanded {
                    tree.expand(&row.path);
                } else if rows.get(i + 1).is_some_and(|n| n.depth > row.depth) {
                    go(tree, i + 1);
                }
            } else if key(Key::ArrowLeft) {
                if row.expanded {
                    tree.collapse(&row.path);
                } else if let Some(p) = rows[..i].iter().rposition(|r| r.depth < row.depth) {
                    go(tree, p);
                }
            } else if key(Key::Enter) {
                if is_dir {
                    tree.toggle(&row.path);
                } else {
                    wishes.push(Wish::Open {
                        path: row.path.clone(),
                        preview: false,
                    });
                }
            } else if key(Key::Space) && !is_dir {
                wishes.push(Wish::Open {
                    path: row.path.clone(),
                    preview: true,
                });
            }
        }
    }
}

fn item(ui: &mut Ui, key: &str, wish: Wish, wishes: &mut Vec<Wish>) {
    if ui.button(t(key)).clicked() {
        wishes.push(wish);
        ui.close();
    }
}

fn new_items(ui: &mut Ui, parent: &Path, wishes: &mut Vec<Wish>) {
    for (key, as_dir) in [
        ("command.explorer.newFile", false),
        ("command.explorer.newFolder", true),
    ] {
        let wish = Wish::New {
            parent: parent.to_owned(),
            as_dir,
        };
        item(ui, key, wish, wishes);
    }
}

fn root_menu(ui: &mut Ui, root: &Path, wishes: &mut Vec<Wish>) {
    new_items(ui, root, wishes);
    ui.separator();
    item(
        ui,
        "command.explorer.reveal",
        Wish::Reveal(root.to_owned()),
        wishes,
    );
    item(
        ui,
        "command.explorer.copyPath",
        Wish::CopyPath(root.to_owned()),
        wishes,
    );
    item(
        ui,
        "command.explorer.closeFolder",
        Wish::CloseFolder,
        wishes,
    );
}

fn row_menu(ui: &mut Ui, row: &Row, wishes: &mut Vec<Wish>) {
    let path = &row.path;
    let parent = match row.kind {
        Kind::Dir => path.as_path(),
        Kind::File | Kind::Other => {
            let open = Wish::Open {
                path: path.clone(),
                preview: false,
            };
            item(ui, "explorer.open", open, wishes);
            path.parent().unwrap_or(path)
        }
    };
    new_items(ui, parent, wishes);
    ui.separator();
    item(
        ui,
        "command.explorer.rename",
        Wish::Rename(path.clone()),
        wishes,
    );
    item(
        ui,
        "command.explorer.duplicate",
        Wish::Duplicate(path.clone()),
        wishes,
    );
    item(
        ui,
        "command.explorer.delete",
        Wish::Delete(path.clone()),
        wishes,
    );
    ui.separator();
    item(
        ui,
        "command.explorer.copyPath",
        Wish::CopyPath(path.clone()),
        wishes,
    );
    item(
        ui,
        "command.explorer.copyRelativePath",
        Wish::CopyRelativePath(path.clone()),
        wishes,
    );
    item(
        ui,
        "command.explorer.reveal",
        Wish::Reveal(path.clone()),
        wishes,
    );
}

/// The input field of the line: Enter finishes, Esc and losing the focus cancel.
fn edit_field(ui: &mut Ui, rect: Rect, edit: &mut Edit, wishes: &mut Vec<Wish>) {
    let id = egui::Id::new("kit_fileview_edit");
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let out = egui::TextEdit::singleline(&mut edit.text)
        .id(id)
        .desired_width(rect.width())
        .margin(vec2(4.0, 2.0))
        .show(&mut child);
    let response = out.response;
    if std::mem::take(&mut edit.fresh) {
        response.request_focus();
    }
    if response.has_focus() && !edit.seen_focus {
        edit.seen_focus = true;
        if let EditKind::Rename { .. } = edit.kind {
            // When renaming, the name without extension is selected.
            let stem = match edit.text.rfind('.') {
                Some(i) if i > 0 => edit.text[..i].chars().count(),
                _ => edit.text.chars().count(),
            };
            let mut state = out.state;
            let range = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(stem),
            );
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), id);
        }
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        // Nothing else shall see this Enter.
        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        wishes.push(Wish::EditCommit);
    } else if edit.seen_focus && !response.has_focus() {
        wishes.push(Wish::EditCancel);
    }
}
