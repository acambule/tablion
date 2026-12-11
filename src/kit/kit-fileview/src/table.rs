//! The table of a folder: columns for name, size, kind and date, folders that open in place,
//! a selection of many entries, a rubber band, the keyboard and typing a name to jump to it.
//!
//! The table draws the rows of a [`FolderTree`] and reports what the user wants ([`TableEvent`]);
//! it changes nothing on the disk. Only the visible rows are drawn, so a folder with a hundred
//! thousand entries costs no more than one with a hundred.

use std::collections::HashSet;
use std::path::PathBuf;

use kit_app::egui::{self, Align2, Color32, FontId, Key, Modifiers, Rect, Sense, Ui, pos2, vec2};
use kit_app::t;
use kit_fs::{EntryId, FileIcon, FolderTree, Fs, Kind, Link, Row, Sort, SortKey, file_icon};
use kit_icons::IconManager;

use crate::chrome;
use crate::format::{date_text, deleted_text, kind_text, size_text};
use crate::rename::{self, Ended, Renaming};
use crate::selection::{Mods, Selection, TypeAhead};
use crate::view::{CHEVRON, ICON, INDENT, PAD, mark, paint_icon_scaled, tone_color};

/// The columns, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Column {
    Name,
    Size,
    Kind,
    Modified,
    /// Where an entry of the trash came from (only shown in the trash).
    Original,
    /// When an entry was put in the trash (only shown in the trash).
    Deleted,
}

impl Column {
    pub const ALL: [Column; 6] = [
        Column::Name,
        Column::Size,
        Column::Kind,
        Column::Modified,
        Column::Original,
        Column::Deleted,
    ];

    /// Whether the column belongs to the trash only.
    pub fn trash_only(self) -> bool {
        matches!(self, Column::Original | Column::Deleted)
    }

    /// The sort order this column stands for.
    pub fn key(self) -> SortKey {
        match self {
            Column::Name => SortKey::Name,
            Column::Size => SortKey::Size,
            Column::Kind => SortKey::Kind,
            Column::Modified => SortKey::Modified,
            Column::Original => SortKey::Original,
            Column::Deleted => SortKey::Deleted,
        }
    }

    /// The catalog key of the title.
    pub fn title(self) -> &'static str {
        match self {
            Column::Name => "table.name",
            Column::Size => "table.size",
            Column::Kind => "table.kind",
            Column::Modified => "table.modified",
            Column::Original => "table.original",
            Column::Deleted => "table.deleted",
        }
    }

    fn default_width(self) -> f32 {
        match self {
            Column::Name => 240.0,
            Column::Size => 80.0,
            Column::Kind => 120.0,
            Column::Modified => 140.0,
            Column::Original => 260.0,
            Column::Deleted => 140.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Col {
    column: Column,
    visible: bool,
    width: f32,
}

/// What the user wants from the table.
#[derive(Debug, Clone, PartialEq)]
pub enum TableEvent {
    /// A file was opened (double click, Enter).
    Open(PathBuf),
    /// A folder was entered (double click, Enter): the application shows its content.
    Enter(PathBuf),
    /// A folder was clicked with the middle button: the application opens it in a new tab.
    OpenInTab(PathBuf),
    /// The selection changed.
    Selected,
    /// A column header was clicked.
    Sorted(Sort),
    /// The user asks to read the folder again (the button of the banner).
    Retry,
    /// A name was typed into the field of an entry and accepted: the application renames.
    Rename { path: PathBuf, new_name: String },
    /// The secondary button was pressed at this point (an entry under it is selected, an empty
    /// place clears the selection): the application shows its menu there.
    Context(egui::Pos2),
}

/// A press that may become a click, a drag of entries or a rubber band.
#[derive(Debug, Clone, Copy)]
struct Band {
    /// Where it began, in the coordinates of the content (scrolled with it).
    origin: egui::Vec2,
}

pub struct TableState {
    cols: Vec<Col>,
    pub selection: Selection,
    typeahead: TypeAhead,
    /// The revision of the rows the selection was last cleaned for.
    seen_revision: u64,
    scroll_to: Option<EntryId>,
    /// An entry to select as soon as it is among the rows (the folder we came from).
    pending_select: Option<PathBuf>,
    /// The next frame starts at the top.
    scroll_top: bool,
    /// A selection and a scroll position to bring back once the folder is read.
    pending_restore: Option<(Vec<PathBuf>, f32)>,
    /// What the last frame showed, for scrolling to the focus.
    last_offset: f32,
    last_height: f32,
    band: Option<Band>,
    /// Where the rows were drawn last, and how high they are (for tests and for scrolling).
    last_view: Rect,
    last_row_height: f32,
    /// Size of rows, text and icons: 1.0 is the normal size.
    zoom: f32,
    /// The table has the keyboard.
    pub focused: bool,
    request_focus: bool,
    /// The entry whose name is being edited.
    rename: Option<Renaming>,
    /// An entry to rename as soon as it is among the rows (a new folder).
    pending_rename: Option<PathBuf>,
    /// Renaming in the list is off where entries have no names of their own to change (the trash).
    rename_allowed: bool,
    /// Entries can be dragged out of the list and dropped on it.
    dnd_allowed: bool,
    /// How far to scroll with the next frame because entries are dragged to the edge.
    drag_scroll: f32,
    /// Entries that are shown faded: cut, and not yet pasted.
    dimmed: HashSet<PathBuf>,
    /// The last click on an entry and when (seconds): a second, slow click renames.
    last_click: Option<(EntryId, f64)>,
    /// The list shows the trash: the columns of the trash take the place of the date of change.
    trash: bool,
}

impl Default for TableState {
    fn default() -> Self {
        Self {
            cols: Column::ALL
                .iter()
                .map(|c| Col {
                    column: *c,
                    visible: true,
                    width: c.default_width(),
                })
                .collect(),
            selection: Selection::default(),
            typeahead: TypeAhead::default(),
            seen_revision: 0,
            scroll_to: None,
            pending_select: None,
            scroll_top: false,
            pending_restore: None,
            last_offset: 0.0,
            last_height: 0.0,
            band: None,
            last_view: Rect::NOTHING,
            last_row_height: 0.0,
            zoom: 1.0,
            focused: false,
            request_focus: false,
            rename: None,
            pending_rename: None,
            rename_allowed: true,
            dnd_allowed: true,
            drag_scroll: 0.0,
            dimmed: HashSet::new(),
            last_click: None,
            trash: false,
        }
    }
}

/// How long after the first click a second one on the same entry starts renaming: not a
/// double click any more, and not so late that it is a new visit.
/// How strongly a cut entry is faded (the share of its colour that stays).
pub(crate) const DIMMED: f32 = 0.45;

pub(crate) const SLOW_CLICK: std::ops::Range<f64> = 0.6..3.0;

/// The smallest and the largest zoom: 50 % to 300 %.
pub const MIN_ZOOM: f32 = 0.5;
pub const MAX_ZOOM: f32 = 3.0;

const TABLE_ID: &str = "kit_fileview_table";
/// Rows that Page Up and Page Down jump when the height is not known yet.
const DEFAULT_PAGE: isize = 10;
/// Narrowest a column can be dragged.
const MIN_WIDTH: f32 = 40.0;

impl TableState {
    pub fn is_visible(&self, column: Column) -> bool {
        self.cols
            .iter()
            .find(|c| c.column == column)
            .is_some_and(|c| c.visible)
    }

    /// Whether the list shows the trash (see [`TableState::set_trash`]).
    pub fn is_trash(&self) -> bool {
        self.trash
    }

    /// Shows the columns of the trash (where an entry came from, when it was deleted) in place
    /// of the date of change, or the usual ones again.
    pub fn set_trash(&mut self, trash: bool) {
        self.trash = trash;
    }

    /// Whether the column can be shown in this kind of list at all.
    pub fn offered(&self, column: Column) -> bool {
        match column {
            Column::Original | Column::Deleted => self.trash,
            Column::Modified => !self.trash,
            _ => true,
        }
    }

    fn shown(&self, col: &Col) -> bool {
        col.visible && self.offered(col.column)
    }

    /// Shows or hides a column. The name is always there.
    pub fn set_visible(&mut self, column: Column, visible: bool) {
        if column == Column::Name {
            return;
        }
        if let Some(c) = self.cols.iter_mut().find(|c| c.column == column) {
            c.visible = visible;
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Sets the zoom, kept between 50 % and 300 %.
    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = if zoom.is_finite() {
            zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            1.0
        };
    }

    /// Makes everything `factor` times as big (Ctrl and the mouse wheel).
    pub fn zoom_by(&mut self, factor: f32) {
        self.set_zoom(self.zoom * factor);
    }

    /// Gives the table the keyboard with the next frame.
    pub fn focus(&mut self) {
        self.request_focus = true;
    }

    /// Starts renaming the entry with this path in a field, as soon as it is among the rows
    /// (a folder that was just made is not read yet). Nothing happens if it never shows up.
    /// Allows dragging entries out of the list and dropping them on it (the default), or not.
    pub fn set_dnd_allowed(&mut self, allowed: bool) {
        self.dnd_allowed = allowed;
    }

    /// Allows renaming in the list (the default), or not.
    pub fn set_rename_allowed(&mut self, allowed: bool) {
        self.rename_allowed = allowed;
        if !allowed {
            self.pending_rename = None;
            self.rename = None;
        }
    }

    /// Shows these entries faded (cut, not pasted yet); an empty set shows everything as usual.
    pub fn set_dimmed(&mut self, paths: HashSet<PathBuf>) {
        self.dimmed = paths;
    }

    pub fn begin_rename(&mut self, path: PathBuf) {
        if self.rename_allowed {
            self.pending_rename = Some(path);
        }
    }

    /// Starts renaming the only selected entry; `false` if not exactly one is selected.
    pub fn begin_rename_selected(&mut self, tree: &FolderTree) -> bool {
        if !self.rename_allowed {
            return false;
        }
        if self.selection.len() != 1 {
            return false;
        }
        let path = tree
            .rows_cached()
            .iter()
            .find(|r| self.selection.contains(r.id))
            .map(|r| r.path.clone());
        let found = path.is_some();
        self.pending_rename = path;
        found
    }

    /// A name is being typed.
    pub fn is_renaming(&self) -> bool {
        self.rename.is_some() || self.pending_rename.is_some()
    }

    /// The paths of the selected entries, in the order they are shown.
    pub fn selected_paths(&self, tree: &FolderTree) -> Vec<PathBuf> {
        tree.rows_cached()
            .iter()
            .filter(|r| self.selection.contains(r.id))
            .map(|r| r.path.clone())
            .collect()
    }

    /// For a new folder: nothing is selected, the list starts at the top. `select` names an
    /// entry to select when it appears, for example the folder one has just come from.
    pub fn reset(&mut self, select: Option<PathBuf>) {
        self.selection.clear();
        self.typeahead.reset();
        self.band = None;
        self.scroll_to = None;
        self.scroll_top = true;
        self.pending_select = select;
    }

    /// Brings back what was selected and how far the list was scrolled (see [`TableState::scroll`]),
    /// as soon as the folder is read. What is no longer there is left out. Call it after
    /// [`TableState::reset`].
    pub fn restore(&mut self, selected: Vec<PathBuf>, scroll: f32) {
        self.pending_restore = Some((selected, scroll));
    }

    /// How far the list is scrolled, in points; for [`TableState::restore`].
    pub fn scroll(&self) -> f32 {
        self.last_offset
    }

    /// Selects the entry with this path (and scrolls to it), if it is shown.
    pub fn select_path(&mut self, tree: &FolderTree, path: &std::path::Path) {
        if let Some(row) = tree.rows_cached().iter().find(|r| r.path == path) {
            let ids = [row.id];
            self.selection.click(&ids, row.id, Mods::default());
            self.scroll_to = Some(row.id);
        }
    }

    /// Draws the table into `ui` and returns what the user did.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        tree: &mut FolderTree,
        fs: &mut Fs,
        icons: &mut IconManager,
    ) -> Vec<TableEvent> {
        let mut events = Vec::new();
        tree.rows_ref(fs);
        if tree.revision() != self.seen_revision {
            self.seen_revision = tree.revision();
            let ids: Vec<EntryId> = tree.rows_cached().iter().map(|r| r.id).collect();
            self.selection.retain(&ids);
        }

        if chrome::banner(ui, tree) {
            events.push(TableEvent::Retry);
        }
        let header_height = (ui.text_style_height(&egui::TextStyle::Body) + 8.0).max(24.0);
        let widths = self.widths(ui.available_width());
        self.header(ui, tree, header_height, &widths, &mut events);
        // Ctrl and the wheel zoom the list, when the pointer is over it.
        let wheel = ui.input(|i| i.zoom_delta());
        if wheel != 1.0 && ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
            self.zoom_by(wheel);
        }
        let row_height = header_height * self.zoom;

        let body = ui.available_rect_before_wrap();
        let id = ui.id().with(TABLE_ID);
        // Underneath the scroll area: its bars stay on top and keep working.
        let response = ui.interact(body, id, Sense::click_and_drag());
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    // Escape lets go of the selection, not of the keyboard.
                    escape: true,
                    ..Default::default()
                },
            );
        });
        if std::mem::take(&mut self.request_focus) || response.is_pointer_button_down_on() {
            ui.memory_mut(|m| m.request_focus(id));
        }
        self.focused = response.has_focus() || ui.memory(|m| m.has_focus(id));

        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("kit_fileview_table_scroll")
            .auto_shrink([false, false]);
        if let Some(wanted) = self.pending_select.take() {
            match tree.rows_cached().iter().find(|r| r.path == wanted) {
                Some(row) => {
                    let id = row.id;
                    self.selection.click(&[id], id, Mods::default());
                    self.scroll_to = Some(id);
                    self.scroll_top = false;
                }
                // Still being read: look again with the next frame.
                None if tree.busy() => self.pending_select = Some(wanted),
                None => {}
            }
        }
        let step = std::mem::take(&mut self.drag_scroll);
        if step != 0.0 {
            scroll = scroll.vertical_scroll_offset((self.last_offset + step).max(0.0));
        }
        if std::mem::take(&mut self.scroll_top) {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        if let Some((paths, offset)) = self.pending_restore.take() {
            if tree.busy() {
                self.pending_restore = Some((paths, offset));
            } else {
                let mut first = true;
                for path in &paths {
                    if let Some(row) = tree.rows_cached().iter().find(|r| &r.path == path) {
                        let mods = Mods {
                            ctrl: !first,
                            shift: false,
                        };
                        self.selection.click(&[row.id], row.id, mods);
                        first = false;
                    }
                }
                scroll = scroll.vertical_scroll_offset(offset.max(0.0));
            }
        }
        if let Some(wanted) = self.pending_rename.take() {
            match tree.rows_cached().iter().find(|r| r.path == wanted) {
                Some(row) => {
                    let id = row.id;
                    self.selection.click(&[id], id, Mods::default());
                    self.scroll_to = Some(id);
                    self.rename = Some(Renaming::new(
                        row.path.clone(),
                        &row.label,
                        row.kind == Kind::Dir,
                    ));
                }
                None if tree.busy() => self.pending_rename = Some(wanted),
                None => {}
            }
        }
        if let Some(target) = self.scroll_to.take()
            && let Some(i) = tree.rows_cached().iter().position(|r| r.id == target)
        {
            let top = i as f32 * row_height;
            let (offset, height) = (self.last_offset, self.last_height);
            if top < offset {
                scroll = scroll.vertical_scroll_offset(top);
            } else if top + row_height > offset + height && height > 0.0 {
                scroll = scroll.vertical_scroll_offset(top + row_height - height);
            }
        }

        let total: f32 = widths.iter().map(|(_, w)| *w).sum();
        let rows = tree.rows_cached();
        let mut renaming = self.rename.take();
        let mut ended = None;
        let output = scroll.show_rows(ui, row_height, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let Some(row) = rows.get(i) else { continue };
                let (rect, _) = ui.allocate_exact_size(
                    vec2(total.max(ui.available_width()), row_height),
                    Sense::hover(),
                );
                let editing = renaming.as_ref().is_some_and(|r| r.path == row.path);
                self.paint_row(ui, icons, row, rect, (&widths, row_height), editing);
                if let (true, Some(state)) = (editing, renaming.as_mut()) {
                    let z = self.zoom;
                    let left = rect.min.x
                        + PAD
                        + row.depth as f32 * INDENT * z
                        + (CHEVRON + ICON + 3.0) * z;
                    let name_width = widths.first().map_or(0.0, |(_, w)| *w);
                    let field = Rect::from_min_max(
                        pos2(left, rect.min.y + 1.0),
                        pos2(
                            (rect.min.x + name_width - 4.0).max(left + 60.0),
                            rect.max.y - 1.0,
                        ),
                    );
                    let font = FontId::proportional(
                        ui.text_style_height(&egui::TextStyle::Body).max(13.0) * z,
                    );
                    let own = state.path.clone();
                    let taken = |name: &str| {
                        rows.iter().any(|r| {
                            r.path != own && rename::same_folder(&r.path, &own) && r.label == name
                        })
                    };
                    ended = rename::edit(ui, field, font, state, &taken);
                }
            }
        });
        if let Some(end) = ended {
            if let (Ended::Commit(new_name), Some(state)) = (end, renaming.as_ref()) {
                events.push(TableEvent::Rename {
                    path: state.path.clone(),
                    new_name,
                });
            }
            renaming = None;
            self.request_focus = true;
        }
        self.rename = renaming;
        let offset = output.state.offset.y;
        let view = output.inner_rect;
        self.last_offset = offset;
        self.last_height = view.height();
        self.last_view = view;
        self.last_row_height = row_height;

        if rows.is_empty() {
            chrome::empty_state(ui, view, tree);
        }

        let rows_len = rows.len();
        let geometry = Geometry {
            view,
            offset,
            row_height,
            rows: rows_len,
            zoom: self.zoom,
        };
        self.pointer(ui, &response, tree, &geometry, &widths, &mut events);
        self.drop_target(ui, tree, &geometry);
        if self.focused {
            self.keys(ui, tree, &geometry, &mut events);
        }
        self.paint_band(ui, &geometry);
        if response.hovered()
            && self.band.is_none()
            && !response.dragged()
            && !kit_dnd::is_active(ui.ctx())
            && let Some(p) = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|p| view.contains(*p))
            && let Some(row) = geometry.row_at(p).and_then(|i| tree.rows_cached().get(i))
        {
            response
                .clone()
                .on_hover_ui_at_pointer(|ui| chrome::row_tip(ui, row));
        }
        events
    }

    /// The width of every visible column. The name takes what the others leave.
    fn widths(&self, available: f32) -> Vec<(Column, f32)> {
        let others: f32 = self
            .cols
            .iter()
            .filter(|c| self.shown(c) && c.column != Column::Name)
            .map(|c| c.width)
            .sum();
        let name = (available - others - 12.0).max(160.0);
        self.cols
            .iter()
            .filter(|c| self.shown(c))
            .map(|c| {
                (
                    c.column,
                    if c.column == Column::Name {
                        name
                    } else {
                        c.width
                    },
                )
            })
            .collect()
    }

    fn header(
        &mut self,
        ui: &mut Ui,
        tree: &mut FolderTree,
        height: f32,
        widths: &[(Column, f32)],
        events: &mut Vec<TableEvent>,
    ) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let visuals = ui.visuals().clone();
        ui.painter().rect_filled(rect, 0.0, visuals.faint_bg_color);
        let mut x = rect.min.x;
        let sort = tree.sort();
        for (column, width) in widths {
            let cell = Rect::from_min_size(pos2(x, rect.min.y), vec2(*width, height));
            let response = ui.interact(
                cell,
                ui.id().with(("kit_fileview_header", *column as u8)),
                Sense::click(),
            );
            if response.hovered() {
                ui.painter()
                    .rect_filled(cell, 0.0, visuals.widgets.hovered.weak_bg_fill);
            }
            let right = *column == Column::Size;
            let galley = ui.painter().layout_no_wrap(
                t(column.title()).to_owned(),
                FontId::proportional(13.0),
                visuals.strong_text_color(),
            );
            let text_x = if right {
                cell.max.x - PAD - galley.size().x
            } else {
                cell.min.x + PAD
            };
            let text_pos = pos2(text_x, cell.center().y - galley.size().y / 2.0);
            let painter = ui.painter().with_clip_rect(cell);
            painter.galley(text_pos, galley.clone(), visuals.strong_text_color());
            if sort.key == column.key() {
                // A drawn triangle: the fonts do not all have the arrow characters.
                let gap = 6.0;
                let cx = if right {
                    text_x - gap - 4.0
                } else {
                    text_x + galley.size().x + gap + 4.0
                };
                let (cy, h) = (cell.center().y, 3.5);
                let points = if sort.descending {
                    vec![
                        pos2(cx - 4.0, cy - h),
                        pos2(cx + 4.0, cy - h),
                        pos2(cx, cy + h),
                    ]
                } else {
                    vec![
                        pos2(cx - 4.0, cy + h),
                        pos2(cx + 4.0, cy + h),
                        pos2(cx, cy - h),
                    ]
                };
                painter.add(egui::Shape::convex_polygon(
                    points,
                    visuals.strong_text_color(),
                    egui::Stroke::NONE,
                ));
            }
            if response.clicked() {
                let next = sort.toggled(column.key());
                tree.set_sort(next);
                events.push(TableEvent::Sorted(next));
            }
            response.context_menu(|ui| {
                for other in Column::ALL {
                    if other == Column::Name || !self.offered(other) {
                        continue;
                    }
                    let mut shown = self.is_visible(other);
                    if ui.checkbox(&mut shown, t(other.title())).changed() {
                        self.set_visible(other, shown);
                    }
                }
            });
            // The right edge of a column except the name drags its width.
            if *column != Column::Name {
                let grip =
                    Rect::from_min_size(pos2(cell.min.x - 3.0, cell.min.y), vec2(6.0, height));
                let drag = ui.interact(
                    grip,
                    ui.id().with(("kit_fileview_grip", *column as u8)),
                    Sense::drag(),
                );
                if drag.hovered() || drag.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                if drag.dragged() {
                    // The name column gives way, so dragging left makes this one wider.
                    let delta = -drag.drag_delta().x;
                    if let Some(c) = self.cols.iter_mut().find(|c| c.column == *column) {
                        c.width = (c.width + delta).max(MIN_WIDTH);
                    }
                }
            }
            x += *width;
        }
    }

    fn paint_row(
        &self,
        ui: &Ui,
        icons: &mut IconManager,
        row: &Row,
        rect: Rect,
        (widths, row_height): (&[(Column, f32)], f32),
        editing: bool,
    ) {
        let visuals = ui.visuals();
        let selected = self.selection.contains(row.id);
        let painter = ui.painter();
        if selected {
            let fill = if self.focused {
                visuals.selection.bg_fill
            } else {
                visuals.widgets.inactive.bg_fill
            };
            painter.rect_filled(rect, 0.0, fill);
        } else if chrome::pointer_over(ui, rect) {
            painter.rect_filled(rect, 0.0, chrome::hover_fill(ui));
        }
        if self.focused && self.selection.focus() == Some(row.id) {
            painter.rect_stroke(
                rect.shrink(1.0),
                0.0,
                egui::Stroke::new(1.0, visuals.selection.stroke.color),
                egui::StrokeKind::Inside,
            );
        }
        let plain = if selected && self.focused {
            visuals.selection.stroke.color
        } else {
            visuals.text_color()
        };
        let color = if row.link == Link::Broken {
            visuals.warn_fg_color
        } else if row.hidden {
            plain.gamma_multiply(0.65)
        } else {
            plain
        };
        let dimmed = self.dimmed.contains(&row.path);
        let is_plain = color == plain;
        let color = if dimmed {
            color.gamma_multiply(DIMMED)
        } else {
            color
        };
        let z = self.zoom;
        let font = FontId::proportional(ui.text_style_height(&egui::TextStyle::Body).max(13.0) * z);
        let cy = rect.center().y;
        let mut x = rect.min.x;
        for (column, width) in widths {
            let cell = Rect::from_min_size(pos2(x, rect.min.y), vec2(*width, row_height));
            let clip = painter.with_clip_rect(cell.intersect(ui.clip_rect()));
            match column {
                Column::Name => {
                    let is_dir = row.kind == Kind::Dir;
                    let nx = cell.min.x + PAD + row.depth as f32 * INDENT * z;
                    if is_dir {
                        let chevron = if row.expanded {
                            "tree.chevronDown"
                        } else {
                            "tree.chevronRight"
                        };
                        paint_icon_scaled(
                            ui,
                            icons,
                            chevron,
                            pos2(nx + CHEVRON * z / 2.0, cy),
                            color,
                            z,
                        );
                    }
                    let FileIcon { icon, tone } = file_icon(&row.label, is_dir, row.expanded);
                    let tint = if is_plain {
                        tone_color(tone, visuals.dark_mode, plain)
                    } else {
                        color
                    };
                    let tint = if dimmed {
                        tint.gamma_multiply(DIMMED)
                    } else {
                        tint
                    };
                    paint_icon_scaled(
                        ui,
                        icons,
                        icon,
                        pos2(nx + (CHEVRON + ICON / 2.0) * z, cy),
                        tint,
                        z,
                    );
                    if !editing {
                        clip.text(
                            pos2(nx + (CHEVRON + ICON + 6.0) * z, cy),
                            Align2::LEFT_CENTER,
                            mark(row),
                            font.clone(),
                            color,
                        );
                    }
                }
                Column::Size => {
                    if let Some(size) = row.size {
                        clip.text(
                            pos2(cell.max.x - PAD, cy),
                            Align2::RIGHT_CENTER,
                            size_text(size),
                            font.clone(),
                            color.gamma_multiply(0.85),
                        );
                    }
                }
                Column::Kind => {
                    clip.text(
                        pos2(cell.min.x + PAD, cy),
                        Align2::LEFT_CENTER,
                        kind_text(row),
                        font.clone(),
                        color.gamma_multiply(0.85),
                    );
                }
                Column::Original => {
                    // The folder it came from; the name is the one of the row.
                    if let Some(place) = row
                        .trash
                        .as_ref()
                        .and_then(|t| t.original.as_deref())
                        .and_then(std::path::Path::parent)
                    {
                        clip.text(
                            pos2(cell.min.x + PAD, cy),
                            Align2::LEFT_CENTER,
                            place.to_string_lossy(),
                            font.clone(),
                            color.gamma_multiply(0.85),
                        );
                    }
                }
                Column::Deleted => {
                    if let Some(date) = row.trash.as_ref().and_then(|t| t.deleted) {
                        clip.text(
                            pos2(cell.min.x + PAD, cy),
                            Align2::LEFT_CENTER,
                            deleted_text(&date),
                            font.clone(),
                            color.gamma_multiply(0.85),
                        );
                    }
                }
                Column::Modified => {
                    if let Some(time) = row.modified {
                        clip.text(
                            pos2(cell.min.x + PAD, cy),
                            Align2::LEFT_CENTER,
                            date_text(time),
                            font.clone(),
                            color.gamma_multiply(0.85),
                        );
                    }
                }
            }
            x += *width;
        }
    }

    /// Mouse: click, double click, chevron, rubber band.
    fn pointer(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        tree: &mut FolderTree,
        g: &Geometry,
        widths: &[(Column, f32)],
        events: &mut Vec<TableEvent>,
    ) {
        let mods = mods_of(ui.input(|i| i.modifiers));
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let inside = |p: egui::Pos2| g.view.contains(p);
        // What lies under a point, copied, so that the tree can be changed afterwards.
        let hit = |tree: &FolderTree, p: egui::Pos2| {
            g.row_at(p)
                .and_then(|i| tree.rows_cached().get(i))
                .map(Hit::of)
        };

        if response.drag_started()
            && let Some(p) = pointer.filter(|p| inside(*p))
        {
            let on_entry = g
                .row_at(p)
                .and_then(|i| tree.rows_cached().get(i))
                .is_some_and(|r| self.on_entry(ui, r, p, g, widths));
            // A press on an entry is a click or, later, the drag of the entry; anywhere else it
            // is the start of a rubber band.
            if on_entry && self.dnd_allowed && self.rename.is_none() {
                self.begin_drag(ui, tree, g.row_at(p), events);
            }
            if !on_entry && !tree.rows_cached().is_empty() {
                self.band = Some(Band {
                    origin: g.content(p),
                });
                self.selection.begin_band(mods.ctrl || mods.shift);
            } else if !on_entry {
                self.selection.clear();
            }
        }
        if let Some(band) = self.band {
            if response.dragged()
                && let Some(p) = pointer
            {
                let (a, b) = (band.origin.y, g.content(p).y);
                let ids = g.ids_between(a.min(b), a.max(b), tree.rows_cached());
                self.selection.update_band(&ids);
                ui.ctx().request_repaint();
            }
            if response.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
                self.band = None;
                self.selection.end_band();
                events.push(TableEvent::Selected);
            }
            return;
        }

        if response.clicked_by(egui::PointerButton::Primary)
            && let Some(p) = pointer.filter(|p| inside(*p))
        {
            match hit(tree, p) {
                Some(row) => {
                    if row.is_dir && g.in_chevron(p, row.depth) {
                        tree.toggle(&row.path);
                    } else {
                        let now = ui.input(|i| i.time);
                        let only_this =
                            self.selection.len() == 1 && self.selection.contains(row.id);
                        let slow = only_this
                            && !mods.ctrl
                            && !mods.shift
                            && !response.double_clicked()
                            && self.last_click.is_some_and(|(id, at)| {
                                id == row.id && SLOW_CLICK.contains(&(now - at))
                            })
                            && tree
                                .rows_cached()
                                .iter()
                                .find(|r| r.id == row.id)
                                .is_some_and(|r| self.on_entry(ui, r, p, g, widths));
                        let ids: Vec<EntryId> = tree.rows_cached().iter().map(|r| r.id).collect();
                        self.selection.click(&ids, row.id, mods);
                        events.push(TableEvent::Selected);
                        self.last_click = Some((row.id, now));
                        if slow && self.rename_allowed {
                            self.pending_rename = Some(row.path.clone());
                            self.last_click = None;
                        } else if response.double_clicked() {
                            self.last_click = None;
                            events.push(open_event(row.is_dir, row.path));
                        }
                    }
                }
                None => {
                    if !mods.ctrl && !mods.shift {
                        self.selection.clear();
                        events.push(TableEvent::Selected);
                    }
                }
            }
        }
        if response.clicked_by(egui::PointerButton::Middle)
            && let Some(p) = pointer.filter(|p| inside(*p))
            && let Some(row) = hit(tree, p).filter(|r| r.is_dir)
        {
            events.push(TableEvent::OpenInTab(row.path));
        }
        if response.secondary_clicked()
            && let Some(p) = pointer.filter(|p| inside(*p))
        {
            match hit(tree, p) {
                Some(row) if !self.selection.contains(row.id) => {
                    let ids: Vec<EntryId> = tree.rows_cached().iter().map(|r| r.id).collect();
                    self.selection.click(&ids, row.id, Mods::default());
                    events.push(TableEvent::Selected);
                }
                None if !self.selection.is_empty() => {
                    self.selection.clear();
                    events.push(TableEvent::Selected);
                }
                _ => {}
            }
            events.push(TableEvent::Context(p));
        }
    }

    /// A drag of entries starts on this row: the entry joins the selection if it is not in it
    /// (without Ctrl or Shift the press would have chosen it alone), and the selection is dragged.
    fn begin_drag(
        &mut self,
        ui: &Ui,
        tree: &FolderTree,
        row: Option<usize>,
        events: &mut Vec<TableEvent>,
    ) {
        let rows = tree.rows_cached();
        let Some(row) = row.and_then(|i| rows.get(i)) else {
            return;
        };
        if !self.selection.contains(row.id) {
            let ids: Vec<EntryId> = rows.iter().map(|r| r.id).collect();
            self.selection.click(&ids, row.id, Mods::default());
            events.push(TableEvent::Selected);
        }
        crate::dragdrop::begin(
            ui.ctx(),
            rows.iter().filter(|r| self.selection.contains(r.id)),
        );
    }

    /// While entries are dragged: offers the folder under the pointer, marks it, and scrolls
    /// when the pointer is at the edge.
    fn drop_target(&mut self, ui: &Ui, tree: &FolderTree, g: &Geometry) {
        if !self.dnd_allowed || !kit_dnd::is_active(ui.ctx()) {
            return;
        }
        let Some(p) = kit_dnd::pointer(ui.ctx()).filter(|p| g.view.contains(*p)) else {
            return;
        };
        let rows = tree.rows_cached();
        let index = g.row_at(p);
        let over = crate::dragdrop::offer(ui.ctx(), index.and_then(|i| rows.get(i)), tree.root());
        let rect = index.filter(|_| over.on_row).map(|i| {
            let top = g.view.min.y + i as f32 * g.row_height - g.offset;
            Rect::from_min_size(pos2(g.view.min.x, top), vec2(g.view.width(), g.row_height))
        });
        crate::dragdrop::mark(ui, g.view, rect, over.ok);
        self.drag_scroll = crate::dragdrop::edge_scroll(ui, g.view, true);
    }

    /// Whether a point is on the icon or the name of a row, not on the empty space around.
    fn on_entry(
        &self,
        ui: &Ui,
        row: &Row,
        p: egui::Pos2,
        g: &Geometry,
        widths: &[(Column, f32)],
    ) -> bool {
        let Some((_, name_width)) = widths.first() else {
            return false;
        };
        let z = g.zoom;
        let left = g.view.min.x + PAD + row.depth as f32 * INDENT * z;
        let font = FontId::proportional(ui.text_style_height(&egui::TextStyle::Body).max(13.0) * z);
        let text = ui
            .painter()
            .layout_no_wrap(mark(row), font, Color32::WHITE)
            .size()
            .x;
        let right = (left + (CHEVRON + ICON + 6.0) * z + text).min(g.view.min.x + name_width);
        p.x >= left && p.x <= right
    }

    fn paint_band(&self, ui: &Ui, g: &Geometry) {
        let (Some(band), Some(p)) = (self.band, ui.input(|i| i.pointer.interact_pos())) else {
            return;
        };
        let origin = pos2(
            g.view.min.x + band.origin.x,
            g.view.min.y - g.offset + band.origin.y,
        );
        let rect = Rect::from_two_pos(origin, p).intersect(g.view);
        let accent = ui.visuals().selection.bg_fill;
        let painter = ui.painter_at(g.view);
        painter.rect_filled(rect, 0.0, accent.gamma_multiply(0.35));
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, accent),
            egui::StrokeKind::Inside,
        );
    }

    fn keys(
        &mut self,
        ui: &mut Ui,
        tree: &mut FolderTree,
        g: &Geometry,
        events: &mut Vec<TableEvent>,
    ) {
        let ids: Vec<EntryId> = tree.rows_cached().iter().map(|r| r.id).collect();
        let before = (self.selection.len(), self.selection.focus());
        let now = ui.input(|i| i.time);
        let page = if g.row_height > 0.0 && g.view.height() > 0.0 {
            ((g.view.height() / g.row_height) as isize - 1).max(1)
        } else {
            DEFAULT_PAGE
        };
        let pressed = |ui: &mut Ui, key: Key| -> Option<Modifiers> {
            ui.input_mut(|i| {
                let m = i.modifiers;
                i.consume_key(m, key).then_some(m)
            })
        };
        let mut moved = false;
        let moves: [(Key, isize); 4] = [
            (Key::ArrowDown, 1),
            (Key::ArrowUp, -1),
            (Key::PageDown, page),
            (Key::PageUp, -page),
        ];
        for (key, delta) in moves {
            if let Some(m) = pressed(ui, key) {
                self.selection.move_focus(&ids, delta, mods_of(m));
                moved = true;
            }
        }
        if let Some(m) = pressed(ui, Key::Home) {
            self.selection.focus_index(&ids, 0, mods_of(m));
            moved = true;
        }
        if let Some(m) = pressed(ui, Key::End) {
            self.selection
                .focus_index(&ids, ids.len().saturating_sub(1), mods_of(m));
            moved = true;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
            self.selection.select_all(&ids);
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Space)) {
            self.selection.toggle_focus();
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.selection.clear();
        }

        let rows = tree.rows_cached();
        let focus_row = self
            .selection
            .focus()
            .and_then(|f| rows.iter().position(|r| r.id == f));
        // Left and right fold the tree and walk along it.
        if let Some(i) = focus_row
            && let Some(row) = rows.get(i)
        {
            let (path, depth, is_dir, expanded) = (
                row.path.clone(),
                row.depth,
                row.kind == Kind::Dir,
                row.expanded,
            );
            if pressed(ui, Key::ArrowRight).is_some() {
                if is_dir && !expanded {
                    tree.expand(&path);
                } else if rows.get(i + 1).is_some_and(|n| n.depth > depth) {
                    self.selection.move_focus(&ids, 1, Mods::default());
                    moved = true;
                }
            } else if pressed(ui, Key::ArrowLeft).is_some() {
                if expanded {
                    tree.collapse(&path);
                } else if let Some(p) = rows
                    .get(..i)
                    .and_then(|r| r.iter().rposition(|r| r.depth < depth))
                {
                    self.selection.focus_index(&ids, p, Mods::default());
                    moved = true;
                }
            } else if pressed(ui, Key::Enter).is_some() {
                events.push(open_event(is_dir, path));
            }
        }

        // Typing a name.
        let typed: Vec<char> = ui.input(|i| {
            if i.modifiers.command || i.modifiers.alt {
                return Vec::new();
            }
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(s) => Some(s.chars().collect::<Vec<_>>()),
                    _ => None,
                })
                .flatten()
                .filter(|c| !c.is_control())
                .collect()
        });
        for ch in typed {
            let rows = tree.rows_cached();
            let from = self
                .selection
                .focus()
                .and_then(|f| rows.iter().position(|r| r.id == f));
            let found = self
                .typeahead
                .press(ch, now, from, rows.iter().map(|r| r.label.as_str()));
            if let Some(i) = found {
                self.selection.focus_index(&ids, i, Mods::default());
                moved = true;
            }
        }

        if moved && let Some(f) = self.selection.focus() {
            self.scroll_to = Some(f);
        }
        if (self.selection.len(), self.selection.focus()) != before {
            events.push(TableEvent::Selected);
            ui.ctx().request_repaint();
        }
    }
}

/// Where the rows are on the screen in this frame.
struct Geometry {
    view: Rect,
    offset: f32,
    row_height: f32,
    rows: usize,
    zoom: f32,
}

impl Geometry {
    /// A screen point in the coordinates of the content.
    fn content(&self, p: egui::Pos2) -> egui::Vec2 {
        vec2(p.x - self.view.min.x, p.y - self.view.min.y + self.offset)
    }

    /// The row under a point, if there is one.
    fn row_at(&self, p: egui::Pos2) -> Option<usize> {
        let y = self.content(p).y;
        if y < 0.0 || self.row_height <= 0.0 {
            return None;
        }
        let i = (y / self.row_height) as usize;
        (i < self.rows).then_some(i)
    }

    /// The ids of the rows that lie between two heights of the content.
    fn ids_between(&self, top: f32, bottom: f32, rows: &[Row]) -> Vec<EntryId> {
        if self.row_height <= 0.0 {
            return Vec::new();
        }
        let first = (top.max(0.0) / self.row_height) as usize;
        let last = (bottom.max(0.0) / self.row_height) as usize;
        rows.iter()
            .skip(first)
            .take(last.saturating_sub(first) + 1)
            .map(|r| r.id)
            .collect()
    }

    fn in_chevron(&self, p: egui::Pos2, depth: usize) -> bool {
        let left = self.view.min.x + PAD + depth as f32 * INDENT * self.zoom;
        p.x >= left && p.x <= left + CHEVRON * self.zoom
    }
}

/// The row under the pointer.
struct Hit {
    id: EntryId,
    path: PathBuf,
    is_dir: bool,
    depth: usize,
}

impl Hit {
    fn of(row: &Row) -> Self {
        Self {
            id: row.id,
            path: row.path.clone(),
            is_dir: row.kind == Kind::Dir,
            depth: row.depth,
        }
    }
}

pub(crate) fn mods_of(m: Modifiers) -> Mods {
    Mods {
        ctrl: m.command,
        shift: m.shift,
    }
}

pub(crate) fn open_event(is_dir: bool, path: PathBuf) -> TableEvent {
    if is_dir {
        TableEvent::Enter(path)
    } else {
        TableEvent::Open(path)
    }
}

#[cfg(test)]
mod tests;
