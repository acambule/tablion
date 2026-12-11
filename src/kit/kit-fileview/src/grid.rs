//! Entries as tiles: large icons with the name below, or a compact list that flows from column
//! to column. Same selection, keyboard and rubber band as the table, without columns and
//! without unfolding folders (a folder is entered).

use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;

use kit_app::egui::{
    self, Align, Align2, FontId, Key, Modifiers, Rect, Sense, Ui, pos2, text::LayoutJob, vec2,
};
use kit_fs::{EntryId, FileIcon, FolderTree, Fs, Kind, Link, Row, file_icon};
use kit_icons::IconManager;

use crate::chrome;
use crate::rename::{self, Ended, Renaming};
use crate::selection::{Mods, Selection, TypeAhead};
use crate::table::{DIMMED, MAX_ZOOM, MIN_ZOOM, TableEvent, mods_of, open_event};
use crate::view::{mark, paint_icon_scaled, tone_color};

const GRID_ID: &str = "kit_fileview_grid";
/// Room kept free for the scroll bar.
const BAR: f32 = 14.0;

/// How the tiles are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GridMode {
    /// Large icons with the name below; scrolls up and down.
    #[default]
    Icons,
    /// Small icons with the name beside, column after column; scrolls left and right.
    Compact,
}

/// Where the tiles are: pure arithmetic on the size of the view, so it can be tested.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Layout {
    mode: GridMode,
    cell: egui::Vec2,
    /// Tiles per line: columns in [`GridMode::Icons`], rows in [`GridMode::Compact`].
    per_line: usize,
    count: usize,
}

impl Layout {
    pub(crate) fn new(mode: GridMode, zoom: f32, view: egui::Vec2, count: usize) -> Self {
        let cell = match mode {
            GridMode::Icons => vec2(104.0, 96.0) * zoom,
            GridMode::Compact => vec2(220.0, 24.0) * zoom,
        };
        let room = match mode {
            GridMode::Icons => view.x,
            GridMode::Compact => view.y,
        };
        let size = match mode {
            GridMode::Icons => cell.x,
            GridMode::Compact => cell.y,
        };
        let per_line = ((room / size) as usize).max(1);
        Self {
            mode,
            cell,
            per_line,
            count,
        }
    }

    fn lines(&self) -> usize {
        self.count.div_ceil(self.per_line)
    }

    /// The size of all tiles together.
    pub(crate) fn content(&self) -> egui::Vec2 {
        let lines = self.lines() as f32;
        match self.mode {
            GridMode::Icons => vec2(self.cell.x * self.per_line as f32, self.cell.y * lines),
            GridMode::Compact => vec2(self.cell.x * lines, self.cell.y * self.per_line as f32),
        }
    }

    /// The tile of entry `i`, in the coordinates of the content.
    pub(crate) fn rect(&self, i: usize) -> Rect {
        let (line, at) = (i / self.per_line, i % self.per_line);
        let (x, y) = match self.mode {
            GridMode::Icons => (at, line),
            GridMode::Compact => (line, at),
        };
        Rect::from_min_size(
            pos2(x as f32 * self.cell.x, y as f32 * self.cell.y),
            self.cell,
        )
    }

    /// The entry at a point of the content, if there is one.
    pub(crate) fn index_at(&self, p: egui::Vec2) -> Option<usize> {
        if p.x < 0.0 || p.y < 0.0 {
            return None;
        }
        let (x, y) = ((p.x / self.cell.x) as usize, (p.y / self.cell.y) as usize);
        let (line, at) = match self.mode {
            GridMode::Icons => (y, x),
            GridMode::Compact => (x, y),
        };
        let i = line * self.per_line + at;
        (at < self.per_line && i < self.count).then_some(i)
    }

    /// The entries whose tile touches `area` (content coordinates).
    pub(crate) fn indices_in(&self, area: Rect) -> Vec<usize> {
        self.visible(area)
            .filter(|i| self.rect(*i).intersects(area))
            .collect()
    }

    /// The entries in the lines that `viewport` touches.
    pub(crate) fn visible(&self, viewport: Rect) -> Range<usize> {
        let (from, to) = match self.mode {
            GridMode::Icons => (viewport.min.y / self.cell.y, viewport.max.y / self.cell.y),
            GridMode::Compact => (viewport.min.x / self.cell.x, viewport.max.x / self.cell.x),
        };
        let first = from.floor().max(0.0) as usize;
        let last = (to.ceil().max(0.0) as usize).min(self.lines());
        (first * self.per_line).min(self.count)..(last * self.per_line).min(self.count)
    }

    /// Where an arrow key leads from entry `i`; stays put at the border.
    pub(crate) fn step(&self, i: usize, key: Key) -> usize {
        let line = self.per_line;
        let (back, forward) = match self.mode {
            GridMode::Icons => (Key::ArrowLeft, Key::ArrowRight),
            GridMode::Compact => (Key::ArrowUp, Key::ArrowDown),
        };
        let (along, across) = (1, line);
        let target = match key {
            k if k == back => i.checked_sub(along),
            k if k == forward => Some(i + along),
            Key::ArrowUp | Key::ArrowLeft => i.checked_sub(across),
            _ => Some(i + across),
        };
        // Along a line one stays within it, and the last tile is the end.
        let target = target.filter(|t| *t < self.count);
        let within = |t: usize| (key != back && key != forward) || t / line == i / line;
        match target {
            Some(t) if within(t) => t,
            _ => i,
        }
    }

    /// Entries per page for Page Up and Page Down.
    fn page(&self, view: egui::Vec2) -> usize {
        let lines = match self.mode {
            GridMode::Icons => (view.y / self.cell.y) as usize,
            GridMode::Compact => (view.x / self.cell.x) as usize,
        };
        lines.saturating_sub(1).max(1) * self.per_line
    }
}

/// An entry under the pointer, copied so that nothing stays borrowed.
struct Hit {
    id: EntryId,
    is_dir: bool,
    path: PathBuf,
}

impl Hit {
    fn of(row: &Row) -> Self {
        Self {
            id: row.id,
            is_dir: row.kind == Kind::Dir,
            path: row.path.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Band {
    origin: egui::Vec2,
}

pub struct GridState {
    pub mode: GridMode,
    pub selection: Selection,
    typeahead: TypeAhead,
    seen_revision: u64,
    scroll_to: Option<EntryId>,
    pending_select: Option<PathBuf>,
    scroll_top: bool,
    pending_restore: Option<(Vec<PathBuf>, f32)>,
    last_offset: egui::Vec2,
    last_view: Rect,
    layout: Layout,
    band: Option<Band>,
    zoom: f32,
    pub focused: bool,
    request_focus: bool,
    rename: Option<Renaming>,
    pending_rename: Option<PathBuf>,
    /// Renaming in the list is off where entries have no names of their own to change (the trash).
    rename_allowed: bool,
    /// Entries can be dragged out of the list and dropped on it.
    dnd_allowed: bool,
    /// How far to scroll with the next frame because entries are dragged to the edge.
    drag_scroll: f32,
    /// Entries that are shown faded: cut, and not yet pasted.
    dimmed: HashSet<PathBuf>,
    last_click: Option<(EntryId, f64)>,
}

impl Default for GridState {
    fn default() -> Self {
        Self {
            mode: GridMode::default(),
            selection: Selection::default(),
            typeahead: TypeAhead::default(),
            seen_revision: 0,
            scroll_to: None,
            pending_select: None,
            scroll_top: false,
            pending_restore: None,
            last_offset: egui::Vec2::ZERO,
            last_view: Rect::NOTHING,
            layout: Layout::new(GridMode::Icons, 1.0, vec2(100.0, 100.0), 0),
            band: None,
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
        }
    }
}

impl GridState {
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = if zoom.is_finite() {
            zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            1.0
        };
    }

    pub fn focus(&mut self) {
        self.request_focus = true;
    }

    /// For a new folder, like [`TableState::reset`](crate::TableState::reset).
    pub fn reset(&mut self, select: Option<PathBuf>) {
        self.selection.clear();
        self.typeahead.reset();
        self.band = None;
        self.scroll_to = None;
        self.scroll_top = true;
        self.pending_select = select;
    }

    /// Like [`TableState::restore`](crate::TableState::restore).
    pub fn restore(&mut self, selected: Vec<PathBuf>, scroll: f32) {
        self.pending_restore = Some((selected, scroll));
    }

    /// How far the view is scrolled along its direction, in points.
    pub fn scroll(&self) -> f32 {
        match self.mode {
            GridMode::Icons => self.last_offset.y,
            GridMode::Compact => self.last_offset.x,
        }
    }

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

    pub fn selected_paths(&self, tree: &FolderTree) -> Vec<PathBuf> {
        tree.rows_cached()
            .iter()
            .filter(|r| self.selection.contains(r.id))
            .map(|r| r.path.clone())
            .collect()
    }

    /// Draws the tiles into `ui` and returns what the user did.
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
        let wheel = ui.input(|i| i.zoom_delta());
        if wheel != 1.0 && ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
            self.set_zoom(self.zoom * wheel);
        }

        let body = ui.available_rect_before_wrap();
        let id = ui.id().with(GRID_ID);
        let response = ui.interact(body, id, Sense::click_and_drag());
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                    ..Default::default()
                },
            );
        });
        if std::mem::take(&mut self.request_focus) || response.is_pointer_button_down_on() {
            ui.memory_mut(|m| m.request_focus(id));
        }
        self.focused = response.has_focus() || ui.memory(|m| m.has_focus(id));

        // Only the entries of the folder itself; unfolded sub-folders belong to the table.
        let rows: Vec<&Row> = tree.rows_cached().iter().filter(|r| r.depth == 0).collect();

        let mut scroll = match self.mode {
            GridMode::Icons => egui::ScrollArea::vertical(),
            GridMode::Compact => egui::ScrollArea::horizontal(),
        }
        .id_salt("kit_fileview_grid_scroll")
        .auto_shrink([false, false]);
        if let Some(wanted) = self.pending_select.take() {
            match rows.iter().position(|r| r.path == wanted) {
                Some(i) => {
                    let id = rows[i].id;
                    self.selection.click(&[id], id, Mods::default());
                    self.scroll_to = Some(id);
                    self.scroll_top = false;
                }
                None if tree.busy() => self.pending_select = Some(wanted),
                None => {}
            }
        }
        let step = std::mem::take(&mut self.drag_scroll);
        if step != 0.0 {
            let mut wanted = self.last_offset;
            match self.mode {
                GridMode::Icons => wanted.y = (wanted.y + step).max(0.0),
                GridMode::Compact => wanted.x = (wanted.x + step).max(0.0),
            }
            scroll = scroll.scroll_offset(wanted);
        }
        if std::mem::take(&mut self.scroll_top) {
            scroll = scroll.scroll_offset(vec2(0.0, 0.0));
        }
        if let Some((paths, offset)) = self.pending_restore.take() {
            if tree.busy() {
                self.pending_restore = Some((paths, offset));
            } else {
                let mut first = true;
                for path in &paths {
                    if let Some(row) = rows.iter().find(|r| &r.path == path) {
                        let mods = Mods {
                            ctrl: !first,
                            shift: false,
                        };
                        self.selection.click(&[row.id], row.id, mods);
                        first = false;
                    }
                }
                let offset = offset.max(0.0);
                scroll = scroll.scroll_offset(match self.mode {
                    GridMode::Icons => vec2(0.0, offset),
                    GridMode::Compact => vec2(offset, 0.0),
                });
            }
        }
        if let Some(target) = self.scroll_to.take()
            && let Some(i) = rows.iter().position(|r| r.id == target)
        {
            let tile = self.layout.rect(i);
            let (offset, view) = (self.last_offset, self.last_view.size());
            let mut wanted = offset;
            match self.mode {
                GridMode::Icons => {
                    if tile.min.y < offset.y {
                        wanted.y = tile.min.y;
                    } else if tile.max.y > offset.y + view.y && view.y > 0.0 {
                        wanted.y = tile.max.y - view.y;
                    }
                }
                GridMode::Compact => {
                    if tile.min.x < offset.x {
                        wanted.x = tile.min.x;
                    } else if tile.max.x > offset.x + view.x && view.x > 0.0 {
                        wanted.x = tile.max.x - view.x;
                    }
                }
            }
            scroll = scroll.scroll_offset(wanted);
        }

        if let Some(wanted) = self.pending_rename.take() {
            match rows.iter().find(|r| r.path == wanted) {
                Some(row) => {
                    self.selection.click(&[row.id], row.id, Mods::default());
                    self.scroll_to = Some(row.id);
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
        let (mode, zoom) = (self.mode, self.zoom);
        let count = rows.len();
        let mut renaming = self.rename.take();
        let mut ended = None;
        let output = scroll.show_viewport(ui, |ui, viewport| {
            let mut avail = ui.available_size_before_wrap();
            // The scroll bar takes room across the direction of scrolling.
            match mode {
                GridMode::Icons => avail.x = (avail.x - BAR).max(0.0),
                GridMode::Compact => avail.y = (avail.y - BAR).max(0.0),
            }
            let layout = Layout::new(mode, zoom, avail, count);
            self.layout = layout;
            let (_, _) = ui.allocate_exact_size(layout.content(), Sense::hover());
            let origin = ui.min_rect().min.to_vec2();
            for i in layout.visible(viewport) {
                let Some(row) = rows.get(i) else { continue };
                let rect = layout.rect(i).translate(origin);
                let editing = renaming.as_ref().is_some_and(|r| r.path == row.path);
                self.paint_tile(ui, icons, row, rect, editing);
                if let (true, Some(state)) = (editing, renaming.as_mut()) {
                    let z = zoom;
                    let field = match mode {
                        GridMode::Icons => Rect::from_min_max(
                            pos2(rect.min.x + 2.0, rect.min.y + (6.0 + 50.0) * z),
                            pos2(rect.max.x - 2.0, rect.min.y + (6.0 + 50.0) * z + 22.0 * z),
                        ),
                        GridMode::Compact => Rect::from_min_max(
                            pos2(rect.min.x + 26.0 * z, rect.min.y + 2.0),
                            pos2(rect.max.x - 4.0, rect.max.y - 2.0),
                        ),
                    };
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
        let view = output.inner_rect;
        self.last_offset = output.state.offset;
        self.last_view = view;

        if rows.is_empty() {
            chrome::empty_state(ui, view, tree);
        }

        self.pointer(ui, &response, &rows, &mut events);
        self.drop_target(ui, &rows, tree.root());
        if self.focused {
            self.keys(ui, &rows, &mut events);
        }
        self.paint_band(ui);
        if response.hovered()
            && self.band.is_none()
            && !response.dragged()
            && !kit_dnd::is_active(ui.ctx())
            && let Some(p) = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|p| view.contains(*p))
            && let Some(row) = self
                .layout
                .index_at(self.content(p))
                .and_then(|i| rows.get(i))
        {
            response
                .clone()
                .on_hover_ui_at_pointer(|ui| chrome::row_tip(ui, row));
        }
        events
    }

    /// A point of the screen as a point of the content.
    fn content(&self, p: egui::Pos2) -> egui::Vec2 {
        p - self.last_view.min + self.last_offset
    }

    fn paint_tile(&self, ui: &Ui, icons: &mut IconManager, row: &Row, rect: Rect, editing: bool) {
        let visuals = ui.visuals();
        let selected = self.selection.contains(row.id);
        let painter = ui.painter_at(rect);
        let tile = rect.shrink(2.0);
        if selected {
            let fill = if self.focused {
                visuals.selection.bg_fill
            } else {
                visuals.widgets.inactive.bg_fill
            };
            painter.rect_filled(tile, 4.0, fill);
        } else if chrome::pointer_over(ui, tile) {
            painter.rect_filled(tile, 4.0, chrome::hover_fill(ui));
        }
        if self.focused && self.selection.focus() == Some(row.id) {
            painter.rect_stroke(
                tile,
                4.0,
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
        let is_dir = row.kind == Kind::Dir;
        let FileIcon { icon, tone } = file_icon(&row.label, is_dir, false);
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
        let font = FontId::proportional(ui.text_style_height(&egui::TextStyle::Body).max(13.0) * z);
        match self.mode {
            GridMode::Icons => {
                let size = 3.0 * z;
                paint_icon_scaled(
                    ui,
                    icons,
                    icon,
                    pos2(rect.center().x, rect.min.y + 6.0 * z + 24.0 * z),
                    tint,
                    size,
                );
                let width = (rect.width() - 8.0).max(1.0);
                if editing {
                    return;
                }
                let mut job = LayoutJob::simple(mark(row), font, color, width);
                job.wrap.max_rows = 2;
                job.wrap.break_anywhere = true;
                job.halign = Align::Center;
                let galley = painter.layout_job(job);
                // With the text centred, the position is the middle of the lines.
                let at = pos2(rect.center().x, rect.min.y + 6.0 * z + 52.0 * z);
                painter.galley(at, galley, color);
            }
            GridMode::Compact => {
                let cy = rect.center().y;
                paint_icon_scaled(ui, icons, icon, pos2(rect.min.x + 14.0 * z, cy), tint, z);
                if editing {
                    return;
                }
                painter.text(
                    pos2(rect.min.x + 28.0 * z, cy),
                    Align2::LEFT_CENTER,
                    mark(row),
                    font,
                    color,
                );
            }
        }
    }

    fn pointer(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        rows: &[&Row],
        events: &mut Vec<TableEvent>,
    ) {
        let mods = mods_of(ui.input(|i| i.modifiers));
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let view = self.last_view;
        let inside = move |p: egui::Pos2| view.contains(p);
        let hit = |this: &Self, p: egui::Pos2| {
            this.layout
                .index_at(this.content(p))
                .and_then(|i| rows.get(i))
                .map(|r| Hit::of(r))
        };

        if response.drag_started()
            && let Some(p) = pointer.filter(|p| inside(*p))
        {
            if hit(self, p).is_some() && self.dnd_allowed && self.rename.is_none() {
                self.begin_drag(ui, rows, p);
            }
            // A press beside the tiles starts a rubber band.
            if hit(self, p).is_none() && !rows.is_empty() {
                self.band = Some(Band {
                    origin: self.content(p),
                });
                self.selection.begin_band(mods.ctrl || mods.shift);
            } else if hit(self, p).is_none() {
                self.selection.clear();
            }
        }
        if let Some(band) = self.band {
            if response.dragged()
                && let Some(p) = pointer
            {
                let area = Rect::from_two_pos(band.origin.to_pos2(), self.content(p).to_pos2());
                let ids: Vec<EntryId> = self
                    .layout
                    .indices_in(area)
                    .into_iter()
                    .filter_map(|i| rows.get(i).map(|r| r.id))
                    .collect();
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
            match hit(self, p) {
                Some(h) => {
                    let now = ui.input(|i| i.time);
                    let slow = self.selection.len() == 1
                        && self.selection.contains(h.id)
                        && !mods.ctrl
                        && !mods.shift
                        && !response.double_clicked()
                        && self.last_click.is_some_and(|(id, at)| {
                            id == h.id && crate::table::SLOW_CLICK.contains(&(now - at))
                        });
                    let ids: Vec<EntryId> = rows.iter().map(|r| r.id).collect();
                    self.selection.click(&ids, h.id, mods);
                    events.push(TableEvent::Selected);
                    self.last_click = Some((h.id, now));
                    if slow && self.rename_allowed {
                        self.pending_rename = Some(h.path);
                        self.last_click = None;
                    } else if response.double_clicked() {
                        self.last_click = None;
                        events.push(open_event(h.is_dir, h.path));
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
            && let Some(row) = hit(self, p).filter(|r| r.is_dir)
        {
            events.push(TableEvent::OpenInTab(row.path));
        }
        if response.secondary_clicked()
            && let Some(p) = pointer.filter(|p| inside(*p))
        {
            match hit(self, p) {
                Some(h) if !self.selection.contains(h.id) => {
                    let ids: Vec<EntryId> = rows.iter().map(|r| r.id).collect();
                    self.selection.click(&ids, h.id, Mods::default());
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

    /// A drag of entries starts on the tile under `p`: the entry joins the selection if it is
    /// not in it, and the selection is dragged.
    fn begin_drag(&mut self, ui: &Ui, rows: &[&Row], p: egui::Pos2) {
        let Some(row) = self
            .layout
            .index_at(self.content(p))
            .and_then(|i| rows.get(i))
        else {
            return;
        };
        if !self.selection.contains(row.id) {
            let ids: Vec<EntryId> = rows.iter().map(|r| r.id).collect();
            self.selection.click(&ids, row.id, Mods::default());
        }
        crate::dragdrop::begin(
            ui.ctx(),
            rows.iter()
                .copied()
                .filter(|r| self.selection.contains(r.id)),
        );
    }

    /// While entries are dragged: offers the folder under the pointer, marks it, and scrolls
    /// when the pointer is at the edge.
    fn drop_target(&mut self, ui: &Ui, rows: &[&Row], root: &std::path::Path) {
        if !self.dnd_allowed || !kit_dnd::is_active(ui.ctx()) {
            return;
        }
        let Some(p) = kit_dnd::pointer(ui.ctx()).filter(|p| self.last_view.contains(*p)) else {
            return;
        };
        let index = self.layout.index_at(self.content(p));
        let over = crate::dragdrop::offer(ui.ctx(), index.and_then(|i| rows.get(i).copied()), root);
        let rect = index.filter(|_| over.on_row).map(|i| {
            self.layout
                .rect(i)
                .translate(self.last_view.min.to_vec2() - self.last_offset)
        });
        crate::dragdrop::mark(ui, self.last_view, rect, over.ok);
        self.drag_scroll =
            crate::dragdrop::edge_scroll(ui, self.last_view, self.mode == GridMode::Icons);
    }

    fn paint_band(&self, ui: &Ui) {
        let (Some(band), Some(p)) = (self.band, ui.input(|i| i.pointer.interact_pos())) else {
            return;
        };
        let origin = self.last_view.min + band.origin - self.last_offset;
        let rect = Rect::from_two_pos(origin, p).intersect(self.last_view);
        let accent = ui.visuals().selection.bg_fill;
        let painter = ui.painter_at(self.last_view);
        painter.rect_filled(rect, 0.0, accent.gamma_multiply(0.35));
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, accent),
            egui::StrokeKind::Inside,
        );
    }

    fn keys(&mut self, ui: &mut Ui, rows: &[&Row], events: &mut Vec<TableEvent>) {
        let ids: Vec<EntryId> = rows.iter().map(|r| r.id).collect();
        let before = (self.selection.len(), self.selection.focus());
        let now = ui.input(|i| i.time);
        let pressed = |ui: &mut Ui, key: Key| -> Option<Modifiers> {
            ui.input_mut(|i| {
                let m = i.modifiers;
                i.consume_key(m, key).then_some(m)
            })
        };
        let focus_at = |s: &Selection| s.focus().and_then(|f| ids.iter().position(|i| *i == f));
        let mut moved = false;
        for key in [
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
        ] {
            if let Some(m) = pressed(ui, key) {
                match focus_at(&self.selection) {
                    Some(i) => {
                        let to = self.layout.step(i, key);
                        self.selection.focus_index(&ids, to, mods_of(m));
                    }
                    None => self.selection.focus_index(&ids, 0, mods_of(m)),
                }
                moved = true;
            }
        }
        let page = self.layout.page(self.last_view.size()) as isize;
        for (key, delta) in [(Key::PageDown, page), (Key::PageUp, -page)] {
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
        if pressed(ui, Key::Enter).is_some()
            && let Some(i) = focus_at(&self.selection)
            && let Some(row) = rows.get(i)
        {
            events.push(open_event(row.kind == Kind::Dir, row.path.clone()));
        }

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
            let from = focus_at(&self.selection);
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

#[cfg(test)]
mod tests;
