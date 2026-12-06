//! One file pane: a folder shown as a table, with the way back and forward. Everything here
//! lives on the window thread; reading folders is done by `kit-fs` in the background.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a new entry is waited for until the list shows it.
const RENAME_WAIT: Duration = Duration::from_secs(5);

use kit_app::egui::{self, Align, Layout, Ui};
use kit_app::t;
use kit_fileview::{Column, GridMode, GridState, History, Selection, TableEvent, TableState};
use kit_fs::{Excludes, FolderTree, Fs, Sort, SortKey, Status};
use kit_icons::{BUTTON, IconManager, icon_button};
use kit_pathbar::{PathBar, PathBarEvent};
use kit_tasks::Wake;
use tablion_core::TabState;

use crate::fileops::{FileAction, Target, is_temporary};

/// Answers of the readers taken in per frame.
const EVENTS_PER_FRAME: usize = 256;

/// What the pane asks of the application.
#[derive(Debug, PartialEq, Eq)]
pub enum PaneEvent {
    /// A file is to be opened with the program of the system.
    Open(PathBuf),
    /// A button of the pane: the application queues this command.
    Command(&'static str),
    /// The pane is pinned and was asked to go elsewhere: the application opens a new tab there.
    NewTab(PathBuf),
    /// The user asks to change files.
    File(FileAction),
}

/// How often a folder that cannot be watched is read again.
const UNWATCHED_REFRESH: Duration = Duration::from_secs(5);

/// What one step of the zoom commands changes.
const ZOOM_STEP: f32 = 1.1;

/// What the status bar shows of the pane.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// Entries in the list.
    pub entries: usize,
    pub selected: usize,
    /// The size of the selected files.
    pub bytes: u64,
    pub state: Status,
    pub zoom: f32,
}

/// How the folder is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Details,
    Icons,
    Compact,
}

impl ViewMode {
    /// The name kept in the session.
    pub fn name(self) -> &'static str {
        match self {
            Self::Details => "details",
            Self::Icons => "icons",
            Self::Compact => "compact",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Details, Self::Icons, Self::Compact]
            .into_iter()
            .find(|m| m.name() == name)
    }
}

pub struct Pane {
    /// A pinned tab stays where it is: going elsewhere opens a new tab (`PaneEvent::NewTab`).
    pub pinned: bool,
    /// What happened outside of drawing (a command), for the application to take.
    events: Vec<PaneEvent>,
    fs: Fs,
    tree: FolderTree,
    pub table: TableState,
    grid: GridState,
    view: ViewMode,
    icons: IconManager,
    history: History,
    show_hidden: bool,
    sort: Sort,
    bar: PathBar,
    /// When a folder that is not watched was last read again.
    unwatched_since: Instant,
    /// A new entry that gets a field for its name as soon as the list shows it, and since when
    /// it is waited for.
    rename_wanted: Option<(PathBuf, Instant)>,
}

impl Pane {
    pub fn new(start: PathBuf, wake: Wake) -> Self {
        let mut pane = Self {
            pinned: false,
            events: Vec::new(),
            bar: PathBar::new(wake.clone()),
            fs: Fs::new(wake),
            tree: FolderTree::new(start.clone(), Excludes::default(), false),
            table: TableState::default(),
            grid: GridState::default(),
            view: ViewMode::default(),
            unwatched_since: Instant::now(),
            rename_wanted: None,
            icons: IconManager::new(),
            history: History::new(start),
            show_hidden: false,
            sort: Sort::default(),
        };
        pane.tree.set_show_hidden(false);
        // The keyboard is in the list from the start.
        pane.table.focus();
        pane
    }

    /// A pane that shows what a tab remembered.
    pub fn from_state(state: &TabState, wake: Wake) -> Self {
        let mut pane = Self::new(state.folder.clone(), wake);
        pane.history = History::from_parts(
            state.back.clone(),
            state.folder.clone(),
            state.forward.clone(),
        );
        pane.show_hidden = state.hidden_files;
        pane.tree.set_show_hidden(state.hidden_files);
        if let Some(view) = ViewMode::from_name(&state.view) {
            pane.set_view(view);
        }
        pane.set_sort(Sort {
            key: sort_key_from_name(&state.sort_key),
            descending: state.sort_descending,
        });
        pane.hide_columns(
            &state
                .hidden_columns
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
        );
        pane.set_zoom(
            state
                .zoom
                .clamp(kit_fileview::MIN_ZOOM, kit_fileview::MAX_ZOOM),
        );
        pane.table.restore(state.selected.clone(), state.scroll);
        pane.grid.restore(state.selected.clone(), state.scroll);
        pane
    }

    /// What a tab has to remember of this pane. With `full` the selection and the scroll
    /// position are included, which costs a walk over the rows: take them when saving or when
    /// the pane is given up, not every frame.
    pub fn state(&self, full: bool) -> TabState {
        let (back, current, forward) = self.history.parts();
        let (selected, scroll) = match (full, self.view) {
            (false, _) => (Vec::new(), 0.0),
            (true, ViewMode::Details) => {
                (self.table.selected_paths(&self.tree), self.table.scroll())
            }
            (true, _) => (self.grid.selected_paths(&self.tree), self.grid.scroll()),
        };
        TabState {
            back: back.to_vec(),
            folder: current.to_owned(),
            forward: forward.to_vec(),
            view: self.view.name().to_owned(),
            zoom: self.zoom(),
            sort_key: sort_key_name(self.sort.key).to_owned(),
            sort_descending: self.sort.descending,
            hidden_files: self.show_hidden,
            hidden_columns: self
                .hidden_columns()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            selected,
            scroll,
        }
    }

    /// What the user does with the list, boiled down: how many are selected, which one has the
    /// keyboard, how far the list is scrolled (in steps of 8 points). A change means the saved
    /// state is out of date.
    pub fn marks(&self) -> (usize, Option<kit_fs::EntryId>, i32) {
        let selection = self.selection();
        let scroll = match self.view {
            ViewMode::Details => self.table.scroll(),
            _ => self.grid.scroll(),
        };
        (
            selection.len(),
            selection.focus(),
            (scroll / 8.0).round() as i32,
        )
    }

    /// What happened outside of drawing (commands), for the application to take.
    pub fn take_events(&mut self) -> Vec<PaneEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn folder(&self) -> &Path {
        self.history.current()
    }

    /// Gives the list the keyboard.
    pub fn focus(&mut self) {
        self.table.focus();
        self.grid.focus();
    }

    pub fn can_back(&self) -> bool {
        !self.pinned && self.history.can_back()
    }

    pub fn can_forward(&self) -> bool {
        !self.pinned && self.history.can_forward()
    }

    pub fn can_up(&self) -> bool {
        self.history.can_up()
    }

    /// Shows another folder. `select` is an entry to select once it is there.
    fn show_folder(&mut self, select: Option<PathBuf>) {
        // Answers for the old folder are of no use any more.
        self.fs.cancel_all();
        self.tree = FolderTree::new(
            self.history.current().to_owned(),
            Excludes::default(),
            false,
        );
        self.tree.set_show_hidden(self.show_hidden);
        self.tree.set_sort(self.sort);
        self.grid.reset(select.clone());
        self.table.reset(select);
    }

    pub fn go(&mut self, to: PathBuf) {
        if self.pinned {
            self.events.push(PaneEvent::NewTab(to));
            return;
        }
        self.bar.refresh();
        self.history.go(to);
        self.show_folder(None);
    }

    pub fn back(&mut self) {
        if self.pinned {
            return;
        }
        let left = self.history.back().map(Path::to_owned);
        if left.is_some() {
            self.show_folder(left);
        }
    }

    pub fn forward(&mut self) {
        if self.pinned {
            return;
        }
        let left = self.history.forward().map(Path::to_owned);
        if left.is_some() {
            self.show_folder(left);
        }
    }

    pub fn up(&mut self) {
        if self.pinned {
            if let Some(parent) = self.history.parent() {
                self.events.push(PaneEvent::NewTab(parent));
            }
            return;
        }
        let left = self.history.up();
        if left.is_some() {
            self.show_folder(left);
        }
    }

    /// Reads the folder again.
    pub fn refresh(&mut self) {
        self.tree.refresh(&mut self.fs);
        self.bar.refresh();
    }

    /// Switches the path bar to typing a path.
    pub fn edit_location(&mut self) {
        let folder = self.history.current().to_owned();
        self.bar.start_editing(&folder);
    }

    #[cfg(test)]
    pub fn view(&self) -> ViewMode {
        self.view
    }

    /// Whether the list has the keyboard.
    pub fn focused(&self) -> bool {
        match self.view {
            ViewMode::Details => self.table.focused,
            ViewMode::Icons | ViewMode::Compact => self.grid.focused,
        }
    }

    /// Shows the folder another way; what is selected stays selected.
    pub fn set_view(&mut self, view: ViewMode) {
        if view == self.view {
            return;
        }
        let was_table = self.view == ViewMode::Details;
        let selection = if was_table {
            std::mem::take(&mut self.table.selection)
        } else {
            std::mem::take(&mut self.grid.selection)
        };
        self.view = view;
        let zoom = self.zoom();
        match view {
            ViewMode::Details => {
                self.table.selection = selection;
                self.table.set_zoom(zoom);
                self.table.focus();
            }
            ViewMode::Icons | ViewMode::Compact => {
                self.grid.mode = if view == ViewMode::Icons {
                    GridMode::Icons
                } else {
                    GridMode::Compact
                };
                self.grid.selection = selection;
                self.grid.set_zoom(zoom);
                self.grid.focus();
            }
        }
    }

    pub fn zoom(&self) -> f32 {
        match self.view {
            ViewMode::Details => self.table.zoom(),
            _ => self.grid.zoom(),
        }
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        self.table.set_zoom(zoom);
        self.grid.set_zoom(zoom);
    }

    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.tree.set_show_hidden(self.show_hidden);
    }

    pub fn selection(&self) -> &Selection {
        match self.view {
            ViewMode::Details => &self.table.selection,
            ViewMode::Icons | ViewMode::Compact => &self.grid.selection,
        }
    }

    pub fn summary(&self) -> Summary {
        let rows = self.tree.rows_cached();
        let selection = self.selection();
        let bytes = if selection.is_empty() {
            0
        } else {
            rows.iter()
                .filter(|r| selection.contains(r.id))
                .filter_map(|r| r.size)
                .sum()
        };
        Summary {
            entries: rows.len(),
            selected: selection.len(),
            bytes,
            state: self.tree.status(self.tree.root()),
            zoom: self.zoom(),
        }
    }

    pub fn set_sort(&mut self, sort: Sort) {
        self.sort = sort;
        self.tree.set_sort(sort);
    }

    /// Back to how a pane looks at the start.
    pub fn reset_view(&mut self) {
        self.set_view(ViewMode::Details);
        self.set_zoom(1.0);
        self.set_sort(Sort::default());
        for column in Column::ALL {
            self.table.set_visible(column, true);
        }
        if self.show_hidden {
            self.toggle_hidden();
        }
    }

    /// The columns that are hidden, for the session.
    pub fn hidden_columns(&self) -> Vec<&'static str> {
        Column::ALL
            .into_iter()
            .filter(|c| !self.table.is_visible(*c))
            .map(Column::title)
            .collect()
    }

    pub fn hide_columns(&mut self, titles: &[&str]) {
        for column in Column::ALL {
            if titles.contains(&column.title()) {
                self.table.set_visible(column, false);
            }
        }
    }

    fn column_of(command: &str) -> Option<Column> {
        match command {
            "view.columnSize" => Some(Column::Size),
            "view.columnKind" => Some(Column::Kind),
            "view.columnModified" => Some(Column::Modified),
            _ => None,
        }
    }

    fn sort_key_of(command: &str) -> Option<SortKey> {
        match command {
            "view.sortName" => Some(SortKey::Name),
            "view.sortSize" => Some(SortKey::Size),
            "view.sortKind" => Some(SortKey::Kind),
            "view.sortModified" => Some(SortKey::Modified),
            _ => None,
        }
    }

    pub fn enabled(&self, command: &str) -> Option<bool> {
        match command {
            "nav.back" => Some(self.can_back()),
            "nav.forward" => Some(self.can_forward()),
            "nav.up" => Some(self.can_up()),
            "file.rename" => Some(self.selection().len() == 1),
            "file.trash" | "file.delete" | "file.duplicate" => Some(!self.selection().is_empty()),
            "file.newFolder" | "file.newFile" => Some(true),
            // Columns belong to the details only.
            _ if Self::column_of(command).is_some() => Some(self.view == ViewMode::Details),
            _ => None,
        }
    }

    pub fn checked(&self, command: &str) -> Option<bool> {
        if let Some(column) = Self::column_of(command) {
            return Some(self.table.is_visible(column));
        }
        if let Some(key) = Self::sort_key_of(command) {
            return Some(self.sort.key == key);
        }
        match command {
            "view.hidden" => Some(self.show_hidden),
            "view.sortDescending" => Some(self.sort.descending),
            "view.details" => Some(self.view == ViewMode::Details),
            "view.icons" => Some(self.view == ViewMode::Icons),
            "view.compact" => Some(self.view == ViewMode::Compact),
            _ => None,
        }
    }

    /// Runs a command of the pane; `false` if it is not one of them.
    pub fn run(&mut self, command: &str) -> bool {
        if let Some(column) = Self::column_of(command) {
            let visible = self.table.is_visible(column);
            self.table.set_visible(column, !visible);
            return true;
        }
        if let Some(key) = Self::sort_key_of(command) {
            self.set_sort(Sort {
                key,
                descending: self.sort.descending,
            });
            return true;
        }
        if command.starts_with("file.") {
            return self.file_command(command);
        }
        match command {
            "nav.back" => self.back(),
            "nav.forward" => self.forward(),
            "nav.up" => self.up(),
            "nav.location" => self.edit_location(),
            "view.refresh" => self.refresh(),
            "view.hidden" => self.toggle_hidden(),
            "view.details" => self.set_view(ViewMode::Details),
            "view.icons" => self.set_view(ViewMode::Icons),
            "view.compact" => self.set_view(ViewMode::Compact),
            "view.sortDescending" => {
                let sort = Sort {
                    descending: !self.sort.descending,
                    ..self.sort
                };
                self.set_sort(sort);
            }
            "view.zoomIn" => self.set_zoom(self.zoom() * ZOOM_STEP),
            "view.zoomOut" => self.set_zoom(self.zoom() / ZOOM_STEP),
            "view.zoomReset" => self.set_zoom(1.0),
            "view.reset" => self.reset_view(),
            _ => return false,
        }
        true
    }

    /// Selects the entries with these names, and only them.
    #[cfg(test)]
    pub fn select_for_test(&mut self, names: &[&str]) {
        let ids: Vec<_> = self
            .tree
            .rows_cached()
            .iter()
            .filter(|r| names.contains(&r.label.as_str()))
            .map(|r| r.id)
            .collect();
        match self.view {
            ViewMode::Details => self.table.selection.select_all(&ids),
            ViewMode::Icons | ViewMode::Compact => self.grid.selection.select_all(&ids),
        }
    }

    /// The selected entries with the identity the listing showed (R5).
    pub fn targets(&self) -> Vec<Target> {
        let selection = self.selection();
        self.tree
            .rows_cached()
            .iter()
            .filter(|r| selection.contains(r.id))
            .map(target_of)
            .collect()
    }

    /// A name for a new entry in this folder: `base`, or `base (2)` and so on.
    fn free_name(&self, base: &str) -> String {
        let taken = |name: &str| {
            self.tree
                .rows_cached()
                .iter()
                .any(|r| r.depth == 0 && r.label == name)
        };
        if !taken(base) {
            return base.to_owned();
        }
        (2..)
            .map(|n| format!("{base} ({n})"))
            .find(|name| !taken(name))
            .unwrap_or_else(|| base.to_owned())
    }

    /// A name is being typed into a field of the list.
    pub fn is_renaming(&self) -> bool {
        match self.view {
            ViewMode::Details => self.table.is_renaming(),
            ViewMode::Icons | ViewMode::Compact => self.grid.is_renaming(),
        }
    }

    /// Puts a field for the name on the entry, as soon as it is in the list.
    pub fn begin_rename(&mut self, path: PathBuf) {
        self.rename_wanted = Some((path, Instant::now()));
        self.start_wanted_rename();
    }

    /// Opens the field once the entry is among the rows; gives up after a while (the folder
    /// may have changed again, or cannot be watched).
    fn start_wanted_rename(&mut self) {
        let Some((path, since)) = self.rename_wanted.take() else {
            return;
        };
        if self.tree.rows_cached().iter().any(|r| r.path == path) {
            match self.view {
                ViewMode::Details => self.table.begin_rename(path),
                ViewMode::Icons | ViewMode::Compact => self.grid.begin_rename(path),
            }
        } else if since.elapsed() < RENAME_WAIT {
            self.rename_wanted = Some((path, since));
        }
    }

    fn file_command(&mut self, command: &str) -> bool {
        let folder = self.history.current().to_owned();
        let targets = self.targets();
        let action = match command {
            "file.rename" => {
                match self.view {
                    ViewMode::Details => self.table.begin_rename_selected(&self.tree),
                    ViewMode::Icons | ViewMode::Compact => {
                        self.grid.begin_rename_selected(&self.tree)
                    }
                };
                return true;
            }
            // Nothing selected, nothing done (R5).
            "file.trash" | "file.delete" | "file.duplicate" if targets.is_empty() => return true,
            "file.trash" if is_temporary(&folder) => FileAction::Delete(targets),
            "file.trash" => FileAction::Trash(targets),
            "file.delete" => FileAction::Delete(targets),
            "file.duplicate" => FileAction::Duplicate { folder, targets },
            "file.newFolder" => FileAction::NewFolder {
                name: self.free_name(t("file.new_folder.name")),
                folder,
            },
            "file.newFile" => FileAction::NewFile {
                name: self.free_name(t("file.new_file.name")),
                folder,
            },
            _ => return false,
        };
        self.events.push(PaneEvent::File(action));
        true
    }

    #[cfg(test)]
    pub fn rows(&self) -> &[kit_fs::Row] {
        self.tree.rows_cached()
    }

    /// Takes in what the background readers found. Call it once per frame.
    pub fn tick(&mut self) {
        let events = self.fs.poll(EVENTS_PER_FRAME);
        if events
            .iter()
            .any(|e| matches!(e, kit_fs::FsEvent::Changed { .. }))
        {
            // The menus of the path bar show folders that may have changed.
            self.bar.refresh();
        }
        self.tree.handle(&mut self.fs, events);
        self.start_wanted_rename();
        self.bar.tick();
        // A folder that cannot be watched is read again now and then.
        if !self.tree.all_watched(&self.fs)
            && !self.tree.busy()
            && self.unwatched_since.elapsed() >= UNWATCHED_REFRESH
        {
            self.unwatched_since = Instant::now();
            self.tree.refresh(&mut self.fs);
        }
    }

    /// The line above the list: the way back, the path, and the choice of the view.
    fn toolbar(
        &mut self,
        ui: &mut Ui,
        folder: &Path,
        out: &mut Vec<PaneEvent>,
    ) -> Option<PathBarEvent> {
        let mut go = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let buttons = [
                ("nav.back", "nav.back", "command.nav.back", self.can_back()),
                (
                    "nav.forward",
                    "nav.forward",
                    "command.nav.forward",
                    self.can_forward(),
                ),
                ("nav.up", "nav.up", "command.nav.up", self.can_up()),
                ("view.refresh", "refresh", "command.view.refresh", true),
            ];
            for (command, icon, tip, enabled) in buttons {
                if icon_button(ui, &mut self.icons, icon, t(tip), enabled, false).clicked() {
                    out.push(PaneEvent::Command(command));
                }
            }
            // The path bar takes what the two buttons on the right leave.
            let right = 2.0 * (BUTTON + ui.spacing().item_spacing.x);
            let width = (ui.available_width() - right).max(120.0);
            let size = egui::vec2(width, BUTTON + 4.0);
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                go = self.bar.show(ui, &mut self.icons, folder);
            });
            let tip = t("command.view.hidden");
            let hidden = self.show_hidden;
            if icon_button(ui, &mut self.icons, "view.hidden", tip, true, hidden).clicked() {
                out.push(PaneEvent::Command("view.hidden"));
            }
            self.view_menu(ui, out);
        });
        go
    }

    /// The button with the menu of the view: how entries are shown and sorted.
    fn view_menu(&mut self, ui: &mut Ui, out: &mut Vec<PaneEvent>) {
        let icon = match self.view {
            ViewMode::Details => "view.details",
            ViewMode::Icons => "view.icons",
            ViewMode::Compact => "view.compact",
        };
        let button = icon_button(ui, &mut self.icons, icon, t("pane.view"), true, false);
        let (view, sort, hidden) = (self.view, self.sort, self.show_hidden);
        let visible = |c: Column| self.table.is_visible(c);
        let mut pick = |command: &'static str| out.push(PaneEvent::Command(command));
        egui::Popup::menu(&button).show(|ui| {
            for (mode, command) in [
                (ViewMode::Details, "view.details"),
                (ViewMode::Icons, "view.icons"),
                (ViewMode::Compact, "view.compact"),
            ] {
                if ui
                    .radio(view == mode, t(&format!("command.{command}")))
                    .clicked()
                {
                    pick(command);
                    ui.close();
                }
            }
            ui.separator();
            ui.menu_button(t("pane.sort"), |ui| {
                for (key, command) in [
                    (SortKey::Name, "view.sortName"),
                    (SortKey::Size, "view.sortSize"),
                    (SortKey::Kind, "view.sortKind"),
                    (SortKey::Modified, "view.sortModified"),
                ] {
                    if ui
                        .radio(sort.key == key, t(&format!("command.{command}")))
                        .clicked()
                    {
                        pick(command);
                    }
                }
                ui.separator();
                if ui
                    .checkbox(&mut { sort.descending }, t("command.view.sortDescending"))
                    .clicked()
                {
                    pick("view.sortDescending");
                }
            });
            ui.add_enabled_ui(view == ViewMode::Details, |ui| {
                ui.menu_button(t("pane.columns"), |ui| {
                    for (column, command) in [
                        (Column::Size, "view.columnSize"),
                        (Column::Kind, "view.columnKind"),
                        (Column::Modified, "view.columnModified"),
                    ] {
                        if ui
                            .checkbox(&mut visible(column), t(column.title()))
                            .clicked()
                        {
                            pick(command);
                        }
                    }
                });
            });
            if ui
                .checkbox(&mut { hidden }, t("command.view.hidden"))
                .clicked()
            {
                pick("view.hidden");
                ui.close();
            }
            ui.separator();
            if ui.button(t("command.view.reset")).clicked() {
                pick("view.reset");
                ui.close();
            }
        });
    }

    /// Draws the pane and returns what the application has to do.
    pub fn show(&mut self, ui: &mut Ui) -> Vec<PaneEvent> {
        let mut out = Vec::new();
        let folder = self.history.current().to_owned();
        // The identity of the panel comes from the pane's own area, so that panes side by side
        // do not share it.
        let bar = egui::Panel::top(ui.id().with("toolbar"))
            .show(ui, |ui| self.toolbar(ui, &folder, &mut out))
            .inner;
        if let Some(PathBarEvent::Go(path)) = bar {
            self.go(path);
            self.table.focus();
            self.grid.focus();
        }
        let events = match self.view {
            ViewMode::Details => self
                .table
                .show(ui, &mut self.tree, &mut self.fs, &mut self.icons),
            ViewMode::Icons | ViewMode::Compact => {
                self.grid
                    .show(ui, &mut self.tree, &mut self.fs, &mut self.icons)
            }
        };
        // The wheel zooms the one that is shown; the other follows.
        let zoom = self.zoom();
        self.table.set_zoom(zoom);
        self.grid.set_zoom(zoom);
        for event in events {
            match event {
                TableEvent::Open(path) => out.push(PaneEvent::Open(path)),
                TableEvent::Enter(path) => self.go(path),
                TableEvent::Sorted(sort) => self.sort = sort,
                TableEvent::Retry => self.refresh(),
                TableEvent::Selected => {}
                TableEvent::Rename { path, new_name } => {
                    let target = self
                        .tree
                        .rows_cached()
                        .iter()
                        .find(|r| r.path == path)
                        .map(target_of);
                    if let Some(target) = target {
                        out.push(PaneEvent::File(FileAction::Rename { target, new_name }));
                    }
                }
            }
        }
        out.append(&mut self.events);
        out
    }
}

fn target_of(row: &kit_fs::Row) -> Target {
    Target {
        path: row.path.clone(),
        ident: row.ident,
        is_dir: row.kind == kit_fs::Kind::Dir,
    }
}

/// The name of a sort key as kept in the saved state.
pub fn sort_key_name(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "name",
        SortKey::Size => "size",
        SortKey::Kind => "kind",
        SortKey::Modified => "modified",
    }
}

/// The sort key of a saved name; an unknown name means the name.
pub fn sort_key_from_name(name: &str) -> SortKey {
    match name {
        "size" => SortKey::Size,
        "kind" => SortKey::Kind,
        "modified" => SortKey::Modified,
        _ => SortKey::Name,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn view_names_round_trip_and_unknown_names_are_refused() {
        for m in [ViewMode::Details, ViewMode::Icons, ViewMode::Compact] {
            assert_eq!(ViewMode::from_name(m.name()), Some(m));
        }
        assert_eq!(ViewMode::from_name("cover flow"), None);
    }

    #[test]
    fn switching_the_view_keeps_the_zoom() {
        let mut pane = Pane::new(PathBuf::from("/"), Arc::new(|| {}));
        pane.set_zoom(2.0);
        for view in [ViewMode::Icons, ViewMode::Compact, ViewMode::Details] {
            pane.set_view(view);
            assert_eq!(pane.view(), view);
            assert_eq!(pane.zoom(), 2.0);
        }
    }
}
