//! One file pane: a folder shown as a table, with the way back and forward. Everything here
//! lives on the window thread; reading folders is done by `kit-fs` in the background.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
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
use tablion_core::tools;

use crate::fileops::{ClipAction, FileAction, Target, is_temporary};
use crate::openwith::AppChoice;
use crate::search::{SearchEvent, SearchView};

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
    /// A folder was clicked with the middle button: a new tab, behind or in front as set.
    NewTabByMiddleClick(PathBuf),
    /// The user asks to change files.
    File(FileAction),
    /// The user asks of the clipboard.
    Clip(ClipAction),
    /// The context menu opened on these files: the application finds the programs for them and
    /// hands them back with `Pane::set_open_with`.
    OpenWithList(Vec<PathBuf>),
    /// Open this file in the editor of the user.
    Edit(PathBuf),
    /// Open these files with the program of this desktop file ID.
    OpenWith { app: String, paths: Vec<PathBuf> },
    /// Rename these entries by a rule: the application asks for the rule and shows the result.
    /// `existing` are the names in the folder of the pane.
    /// Show the properties of this entry; `read_only` in the trash.
    Properties { path: PathBuf, read_only: bool },
    BatchRename {
        folder: PathBuf,
        targets: Vec<Target>,
        existing: std::collections::HashSet<String>,
    },
}

/// Which entries the context menu of selected files offers (the settings decide).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileMenu {
    pub new_folder: bool,
    pub new_file: bool,
    pub open: bool,
    pub edit: bool,
    pub open_with: bool,
    pub duplicate: bool,
    pub copy: bool,
    pub cut: bool,
    pub paste: bool,
    pub copy_path: bool,
    pub link: bool,
    pub extract: bool,
    pub compress: bool,
    pub rename: bool,
    pub trash: bool,
    pub properties: bool,
}

impl Default for FileMenu {
    /// The short menu of a first start.
    fn default() -> Self {
        Self {
            new_folder: false,
            new_file: false,
            open: true,
            edit: false,
            open_with: true,
            duplicate: true,
            copy: true,
            cut: true,
            paste: false,
            copy_path: false,
            link: false,
            extract: true,
            compress: true,
            rename: true,
            trash: true,
            properties: true,
        }
    }
}

/// The context menu while it is open.
struct ContextMenu {
    pos: egui::Pos2,
    /// The files it is about (empty on the free place of the list).
    paths: Vec<PathBuf>,
    /// The programs for `paths`; `None` while they are looked up.
    apps: Option<Vec<AppChoice>>,
    /// It has been told to egui as an open popup, which also keeps what lies behind it still.
    shown: bool,
}

/// One line of the context menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuLine {
    Command(&'static str),
    Separator,
    /// The submenu with the programs that open the files.
    OpenWith,
    /// The submenu with the commands that unpack the selected archives.
    Extract,
    /// The submenu with the commands that make an archive of the selection.
    Compress,
}

/// The commands of the context menu; the application looks up their shortcuts.
pub const MENU_COMMANDS: &[&str] = &[
    "file.open",
    "file.edit",
    "file.newFolder",
    "file.newFile",
    "file.duplicate",
    "file.copy",
    "file.cut",
    "file.paste",
    "file.copyPath",
    "file.link",
    "file.rename",
    "file.trash",
    "file.delete",
    "file.restore",
    "file.emptyTrash",
    "file.properties",
    "view.refresh",
    "view.hidden",
    "view.details",
    "view.icons",
    "view.compact",
];

/// The icon of an entry of the menu.
fn menu_icon(command: &str) -> Option<&'static str> {
    Some(match command {
        "file.open" => "file.open",
        "file.edit" => "tree.code",
        "file.newFolder" => "tree.newFolder",
        "file.newFile" => "file.new",
        "file.duplicate" | "file.copy" => "copy",
        "file.cut" => "edit.cut",
        "file.paste" => "edit.paste",
        "file.copyPath" => "tree.text",
        "file.link" => "activity.references",
        "file.rename" => "path.edit",
        "file.trash" | "file.delete" | "file.emptyTrash" => "trash",
        "file.restore" => "edit.undo",
        "file.properties" => "help.about",
        "view.refresh" => "refresh",
        _ => return None,
    })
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
    /// The folder is one the system cleans up: Delete removes for good there.
    pub temporary: bool,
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
    /// The context menu, if it is open.
    menu: Option<ContextMenu>,
    file_menu: FileMenu,
    /// The shortcuts of the commands, shown at the right of the menu.
    shortcuts: Arc<HashMap<&'static str, String>>,
    /// Whether the clipboard holds files to paste (the application knows, the pane does not).
    paste_available: bool,
    /// A text for the clipboard of the window, put there while drawing.
    copy_text: Option<String>,
    wake: Wake,
    /// The name search; while it is open, its hits take the place of the list.
    search: Option<SearchView>,
}

impl Pane {
    pub fn new(start: PathBuf, wake: Wake) -> Self {
        let mut pane = Self {
            pinned: false,
            events: Vec::new(),
            bar: PathBar::new(wake.clone()),
            fs: Fs::new(wake.clone()),
            wake,
            search: None,
            tree: FolderTree::new(start.clone(), Excludes::default(), false),
            table: TableState::default(),
            grid: GridState::default(),
            view: ViewMode::default(),
            unwatched_since: Instant::now(),
            rename_wanted: None,
            menu: None,
            file_menu: FileMenu::default(),
            shortcuts: Arc::default(),
            paste_available: true,
            copy_text: None,
            icons: IconManager::new(),
            history: History::new(start),
            show_hidden: false,
            sort: Sort::default(),
        };
        pane.tree.set_show_hidden(false);
        pane.sync_location();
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
        pane.sync_location();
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
        self.close_search();
        self.tree = FolderTree::new(
            self.history.current().to_owned(),
            Excludes::default(),
            false,
        );
        self.tree.set_show_hidden(self.show_hidden);
        self.tree.set_sort(self.sort);
        self.sync_location();
        self.grid.reset(select.clone());
        self.table.reset(select);
    }

    pub fn go(&mut self, to: PathBuf) {
        // The folder of the home trash is the trash: with its original names and places.
        let to = if kit_fs::trash::home_trash().is_some_and(|t| to == t.join("files") || to == t) {
            kit_fs::trash::location()
        } else {
            to
        };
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
        if self.search.is_some() {
            return false;
        }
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
        let (entries, selected, bytes) = match &self.search {
            Some(search) => (search.hits().len(), search.selected_count(), 0),
            None => (rows.len(), selection.len(), bytes),
        };
        Summary {
            entries,
            selected,
            bytes,
            state: self.tree.status(self.tree.root()),
            zoom: self.zoom(),
            temporary: is_temporary(self.history.current()),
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
            "view.columnOriginal" => Some(Column::Original),
            "view.columnDeleted" => Some(Column::Deleted),
            _ => None,
        }
    }

    fn sort_key_of(command: &str) -> Option<SortKey> {
        match command {
            "view.sortName" => Some(SortKey::Name),
            "view.sortSize" => Some(SortKey::Size),
            "view.sortKind" => Some(SortKey::Kind),
            "view.sortModified" => Some(SortKey::Modified),
            "view.sortOriginal" => Some(SortKey::Original),
            "view.sortDeleted" => Some(SortKey::Deleted),
            _ => None,
        }
    }

    pub fn enabled(&self, command: &str) -> Option<bool> {
        let trash = self.is_trash();
        if let Some(search) = &self.search {
            let selected = search.selected_count() > 0;
            match command {
                "file.open" | "file.copyPath" => return Some(selected),
                _ if command.starts_with("file.") => return Some(false),
                _ => {}
            }
        }
        let selected = !self.selection().is_empty();
        match command {
            "nav.search" => Some(!trash),
            // One entry, or the folder itself when nothing is selected (not in the trash).
            "file.properties" => Some(match self.selection().len() {
                0 => !trash,
                1 => true,
                _ => false,
            }),
            c if tools::ARCHIVE.contains(&c) => {
                let targets = self.targets();
                let fits = if tools::extracts(c) {
                    targets
                        .iter()
                        .all(|t| !t.is_dir && tools::is_archive_name(&t.name))
                } else {
                    true
                };
                Some(!trash && !targets.is_empty() && fits)
            }
            "nav.back" => Some(self.can_back()),
            "nav.forward" => Some(self.can_forward()),
            "nav.up" => Some(self.can_up()),
            "nav.trash" => Some(!trash),
            // The trash holds entries under the names it gave them: nothing to rename, nothing
            // to put into it, nothing to cut out of it (the info files would be left behind).
            "file.rename" => Some(!trash && !self.selection().is_empty()),
            "file.duplicate" | "file.link" | "file.cut" => Some(!trash && selected),
            "file.newFolder" | "file.newFile" | "file.paste" => Some(!trash),
            "file.trash" | "file.delete" | "file.copy" | "file.open" => Some(selected),
            "file.openTab" => Some(!trash && self.targets().iter().any(|t| t.is_dir)),
            // Text to edit: files only.
            "file.edit" => Some(!trash && selected && self.targets().iter().all(|t| !t.is_dir)),
            "file.copyPath" => Some(!trash && selected),
            "file.restore" => Some(trash && selected),
            "file.emptyTrash" => Some(trash && self.can_empty_trash()),
            // Columns belong to the details only.
            _ if Self::column_of(command).is_some() => {
                let offered = Self::column_of(command).is_some_and(|c| self.table.offered(c));
                Some(self.view == ViewMode::Details && offered)
            }
            _ if Self::sort_key_of(command).is_some() => Some(match Self::sort_key_of(command) {
                Some(SortKey::Original | SortKey::Deleted) => trash,
                Some(SortKey::Modified) => !trash,
                _ => true,
            }),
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
        if self.search.is_some() && command.starts_with("file.") {
            self.search_command(command);
            return true;
        }
        if command == "file.properties" {
            self.properties_command();
            return true;
        }
        if matches!(
            command,
            "file.open" | "file.openTab" | "file.edit" | "file.copyPath"
        ) {
            self.open_command(command);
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
            "nav.search" => self.open_search(),
            "nav.trash" => self.go(kit_fs::trash::location()),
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

    /// Lists these trash folders for the trash location instead of searching the system
    /// (tests, so that they never look at the trash of the user).
    pub fn set_trashes(&mut self, trashes: &[PathBuf]) {
        self.fs.set_trashes(trashes.to_vec());
    }

    /// Whether the pane shows the trash, not a folder.
    pub fn is_trash(&self) -> bool {
        kit_fs::trash::is_location(self.history.current())
    }

    /// The trash can be emptied when it has been read completely (R9: nothing is deleted on
    /// the strength of a listing with holes) and holds something.
    fn can_empty_trash(&self) -> bool {
        self.tree.status(self.history.current()) == Status::Ready
            && !self.trash_folders().is_empty()
    }

    /// The trash folders the entries shown come from.
    fn trash_folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = self
            .tree
            .rows_cached()
            .iter()
            .filter_map(|r| r.trash.as_ref().map(|t| t.trash.clone()))
            .collect();
        folders.sort();
        folders.dedup();
        folders
    }

    /// What depends on where the pane is: the columns of the list, and whether names can be
    /// changed in it.
    fn sync_location(&mut self) {
        let trash = self.is_trash();
        self.table.set_trash(trash);
        self.table.set_rename_allowed(!trash);
        self.grid.set_rename_allowed(!trash);
        // Nothing is dragged out of the trash or dropped into it: that is what restore and delete are for.
        self.table.set_dnd_allowed(!trash);
        self.grid.set_dnd_allowed(!trash);
    }

    #[cfg(test)]
    pub fn open_menu_for_test(&mut self, out: &mut Vec<PaneEvent>) {
        self.open_menu(egui::pos2(10.0, 10.0), out);
    }

    /// The lines of the context menu as it would be now, a command by its id.
    #[cfg(test)]
    pub fn menu_lines_for_test(&self) -> Vec<String> {
        self.menu_items()
            .into_iter()
            .map(|line| match line {
                MenuLine::Command(command) => command.to_owned(),
                MenuLine::Separator => "-".to_owned(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[cfg(test)]
    pub fn menu_apps_for_test(&self) -> Option<Vec<AppChoice>> {
        self.menu.as_ref().and_then(|m| m.apps.clone())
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
        // The hits of a search are not the folder: no file operation works on what is hidden
        // behind them (R5).
        if self.search.is_some() {
            return Vec::new();
        }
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

    /// Open the selected entries, in a new tab, or copy their paths as text. Nothing selected,
    /// nothing done (R5).
    fn open_command(&mut self, command: &str) {
        let targets = self.targets();
        match command {
            "file.open" => {
                // One folder is entered here; several open in tabs; files with their program.
                let folders = targets.iter().filter(|t| t.is_dir).count();
                for target in targets {
                    if !target.is_dir {
                        self.events.push(PaneEvent::Open(target.path));
                    } else if folders == 1 && !self.is_trash() {
                        self.go(target.path);
                    } else {
                        self.events.push(PaneEvent::NewTab(target.path));
                    }
                }
            }
            "file.edit" if !self.is_trash() => {
                for target in targets.into_iter().filter(|t| !t.is_dir) {
                    self.events.push(PaneEvent::Edit(target.path));
                }
            }
            "file.openTab" if !self.is_trash() => {
                for target in targets.into_iter().filter(|t| t.is_dir) {
                    self.events.push(PaneEvent::NewTab(target.path));
                }
            }
            "file.copyPath" if !self.is_trash() && !targets.is_empty() => {
                let lines: Vec<String> = targets
                    .iter()
                    .map(|t| t.path.to_string_lossy().into_owned())
                    .collect();
                self.copy_text = Some(lines.join("\n"));
            }
            _ => {}
        }
    }

    /// Asks for the properties of the selected entry, or of the folder if nothing is selected.
    fn properties_command(&mut self) {
        let targets = self.targets();
        let trash = self.is_trash();
        let path = match targets.as_slice() {
            [one] => one.path.clone(),
            [] if !trash => self.history.current().to_owned(),
            _ => return,
        };
        self.events.push(PaneEvent::Properties {
            path,
            read_only: trash,
        });
    }

    /// The commands of the trash: what is done to entries in it.
    fn trash_command(&mut self, command: &str) -> bool {
        let targets = self.targets();
        let action = match command {
            // Nothing selected, nothing done (R5).
            "file.trash" | "file.delete" | "file.restore" | "file.copy" if targets.is_empty() => {
                return true;
            }
            // In the trash, "delete" is the end: for good, after asking.
            "file.trash" | "file.delete" => FileAction::Purge(targets),
            "file.restore" => FileAction::Restore(targets),
            "file.emptyTrash" if self.can_empty_trash() => {
                FileAction::EmptyTrash(self.trash_folders())
            }
            "file.copy" => {
                let paths = targets.into_iter().map(|t| t.path).collect();
                self.events.push(PaneEvent::Clip(ClipAction::Copy(paths)));
                return true;
            }
            // Not possible here (rename, duplicate, cut, new, paste): the command is off.
            "file.emptyTrash" | "file.rename" | "file.duplicate" | "file.link" | "file.cut"
            | "file.newFolder" | "file.newFile" | "file.paste" => return true,
            _ => return false,
        };
        self.events.push(PaneEvent::File(action));
        true
    }

    /// A name is being typed into a field of the list.
    pub fn is_renaming(&self) -> bool {
        match self.view {
            ViewMode::Details => self.table.is_renaming(),
            ViewMode::Icons | ViewMode::Compact => self.grid.is_renaming(),
        }
    }

    /// Shows these entries faded (cut, not pasted yet).
    pub fn set_dimmed(&mut self, paths: &std::collections::HashSet<PathBuf>) {
        self.table.set_dimmed(paths.clone());
        self.grid.set_dimmed(paths.clone());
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
        if self.is_trash() {
            return self.trash_command(command);
        }
        let folder = self.history.current().to_owned();
        let targets = self.targets();
        let action = match command {
            // One entry gets a field for its name, several get the dialog with a rule.
            "file.rename" if targets.len() > 1 => {
                let existing = self
                    .tree
                    .rows_cached()
                    .iter()
                    .map(|r| r.label.clone())
                    .collect();
                self.events.push(PaneEvent::BatchRename {
                    folder,
                    targets,
                    existing,
                });
                return true;
            }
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
            "file.trash" | "file.delete" | "file.duplicate" | "file.link" if targets.is_empty() => {
                return true;
            }
            "file.copy" | "file.cut" if targets.is_empty() => return true,
            "file.copy" | "file.cut" => {
                let paths = targets.into_iter().map(|t| t.path).collect();
                let action = if command == "file.copy" {
                    ClipAction::Copy(paths)
                } else {
                    ClipAction::Cut(paths)
                };
                self.events.push(PaneEvent::Clip(action));
                return true;
            }
            "file.paste" => {
                self.events.push(PaneEvent::Clip(ClipAction::Paste(folder)));
                return true;
            }
            "file.trash" if is_temporary(&folder) => FileAction::Delete(targets),
            "file.trash" => FileAction::Trash(targets),
            "file.delete" => FileAction::Delete(targets),
            "file.duplicate" => FileAction::Duplicate { folder, targets },
            "file.link" => FileAction::Link { folder, targets },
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
        if let Some(search) = &mut self.search {
            search.tick();
        }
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
                ("nav.trash", "trash", "command.nav.trash", !self.is_trash()),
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
            let tip = t("command.nav.search");
            let (offered, open) = (!self.is_trash(), self.search.is_some());
            if icon_button(ui, &mut self.icons, "search", tip, offered, open).clicked() {
                // The button that opened the search also closes it.
                if open {
                    self.close_search();
                } else {
                    out.push(PaneEvent::Command("nav.search"));
                }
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
        let offered = |c: Column| self.table.offered(c);
        let trash = self.is_trash();
        let shortcuts = &self.shortcuts;
        let mut pick = |command: &'static str| out.push(PaneEvent::Command(command));
        // A choice that is on has a tick where the other entries have their icon.
        let tick = |on: bool| on.then_some("path.accept");
        let title = |command: &str| t(&format!("command.{command}")).to_owned();
        // An entry with an icon of its own shows that it is on by its background.
        let switch = |ui: &mut Ui, icon: &str, command: &str, on: bool| {
            let mut button = kit_app::menu_button_of(ui, Some(icon), &title(command)).selected(on);
            if let Some(text) = shortcuts.get(command) {
                button = button.shortcut_text(text.as_str());
            }
            ui.add(button).clicked()
        };
        egui::Popup::menu(&button)
            .style(kit_app::menu_style)
            .show(|ui| {
                ui.set_min_width(190.0);
                for (mode, command) in [
                    (ViewMode::Details, "view.details"),
                    (ViewMode::Icons, "view.icons"),
                    (ViewMode::Compact, "view.compact"),
                ] {
                    // The icons of these entries have the names of their commands.
                    if switch(ui, command, command, view == mode) {
                        pick(command);
                        ui.close();
                    }
                }
                ui.separator();
                kit_app::sub_menu(ui, Some("view.sort"), t("pane.sort"), |ui| {
                    for (key, command) in [
                        (SortKey::Name, "view.sortName"),
                        (SortKey::Size, "view.sortSize"),
                        (SortKey::Kind, "view.sortKind"),
                        (SortKey::Modified, "view.sortModified"),
                        (SortKey::Original, "view.sortOriginal"),
                        (SortKey::Deleted, "view.sortDeleted"),
                    ] {
                        let offered = match key {
                            SortKey::Original | SortKey::Deleted => trash,
                            SortKey::Modified => !trash,
                            _ => true,
                        };
                        if offered
                            && kit_app::menu_item(ui, tick(sort.key == key), &title(command))
                                .clicked()
                        {
                            pick(command);
                        }
                    }
                    ui.separator();
                    let command = "view.sortDescending";
                    if kit_app::menu_item(ui, tick(sort.descending), &title(command)).clicked() {
                        pick(command);
                    }
                });
                ui.add_enabled_ui(view == ViewMode::Details, |ui| {
                    kit_app::sub_menu(ui, Some("view.columns"), t("pane.columns"), |ui| {
                        for (column, command) in [
                            (Column::Size, "view.columnSize"),
                            (Column::Kind, "view.columnKind"),
                            (Column::Modified, "view.columnModified"),
                            (Column::Original, "view.columnOriginal"),
                            (Column::Deleted, "view.columnDeleted"),
                        ] {
                            if offered(column)
                                && kit_app::menu_item(ui, tick(visible(column)), t(column.title()))
                                    .clicked()
                            {
                                pick(command);
                            }
                        }
                    });
                });
                if switch(ui, "view.hidden", "view.hidden", hidden) {
                    pick("view.hidden");
                    ui.close();
                }
                ui.separator();
                if kit_app::menu_item(ui, Some("edit.undo"), &title("view.reset")).clicked() {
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
        if self.search.is_some() {
            self.show_search(ui, &mut out);
            if let Some(text) = self.copy_text.take() {
                ui.ctx().copy_text(text);
            }
            out.append(&mut self.events);
            return out;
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
                // The trash has no folders to look into.
                TableEvent::OpenInTab(path) if !self.is_trash() => {
                    self.events.push(PaneEvent::NewTabByMiddleClick(path));
                }
                TableEvent::OpenInTab(_) => {}
                TableEvent::Sorted(sort) => self.sort = sort,
                TableEvent::Retry => self.refresh(),
                TableEvent::Selected => {}
                TableEvent::Context(pos) => self.open_menu(pos, &mut out),
                TableEvent::Rename { .. } if self.is_trash() => {}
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
        // Shift+F10 opens the menu where the pointer is.
        let key = ui.input(|i| i.modifiers.shift && i.key_pressed(egui::Key::F10));
        if key && self.focused() && self.menu.is_none() {
            let at = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|p| ui.max_rect().contains(*p))
                .unwrap_or_else(|| ui.max_rect().left_top() + egui::vec2(48.0, 64.0));
            self.open_menu(at, &mut out);
        }
        self.context_menu(ui, &mut out);
        if let Some(text) = self.copy_text.take() {
            ui.ctx().copy_text(text);
        }
        out.append(&mut self.events);
        out
    }

    /// Opens the search bar (or gives its text field the keyboard again). The search looks in
    /// the folder that is shown; the trash has no folders to look in.
    pub fn open_search(&mut self) {
        if self.is_trash() {
            return;
        }
        match &mut self.search {
            Some(search) => search.focus(),
            None => {
                self.search = Some(SearchView::new(
                    self.wake.clone(),
                    self.history.current().to_owned(),
                ));
            }
        }
    }

    /// Closes the search, stops it if it runs, and gives the list the keyboard.
    pub fn close_search(&mut self) {
        if self.search.take().is_some() {
            self.focus();
        }
    }

    #[cfg(test)]
    pub fn searching(&self) -> bool {
        self.search.is_some()
    }

    /// Searches `text` in the folder and waits for the end (tests).
    #[cfg(test)]
    pub fn search_for_test(&mut self, text: &str) -> Vec<tablion_core::search::Hit> {
        self.open_search();
        let (folder, hidden) = (self.history.current().to_owned(), self.show_hidden);
        if let Some(search) = &mut self.search {
            search.text = text.to_owned();
            search.start(folder, hidden);
        }
        let begun = Instant::now();
        while self.search.as_ref().is_some_and(|s| s.running()) && begun.elapsed().as_secs() < 10 {
            self.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.search
            .as_ref()
            .map(|s| s.hits().to_vec())
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub fn select_hit_for_test(&mut self, path: &Path) {
        if let Some(search) = &mut self.search {
            search.select_for_test(path);
        }
    }

    /// The hits of the search, in place of the list.
    fn show_search(&mut self, ui: &mut Ui, out: &mut Vec<PaneEvent>) {
        let folder = self.history.current().to_owned();
        let hidden = self.show_hidden;
        let Some(search) = &mut self.search else {
            return;
        };
        let events = search.show(ui, &mut self.icons, &folder, hidden);
        for event in events {
            match event {
                SearchEvent::Close => self.close_search(),
                SearchEvent::Open(hits) => self.open_hits(&hits, out),
                SearchEvent::Reveal(path) => self.reveal(path),
                SearchEvent::CopyPaths(paths) => {
                    let lines: Vec<String> = paths
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect();
                    self.copy_text = Some(lines.join("\n"));
                }
            }
        }
    }

    /// Opens hits: one folder is entered here, several open in tabs, files with their program.
    fn open_hits(&mut self, hits: &[tablion_core::search::Hit], out: &mut Vec<PaneEvent>) {
        let folders = hits.iter().filter(|h| h.is_dir).count();
        for hit in hits {
            if !hit.is_dir {
                out.push(PaneEvent::Open(hit.path.clone()));
            } else if folders == 1 {
                self.go(hit.path.clone());
            } else {
                out.push(PaneEvent::NewTab(hit.path.clone()));
            }
        }
    }

    /// Shows a hit in the folder it lies in, selected.
    fn reveal(&mut self, path: PathBuf) {
        let Some(parent) = path.parent().map(Path::to_owned) else {
            return;
        };
        self.go(parent);
        // A pinned tab opened the folder in a new tab and stays as it is.
        if !self.pinned {
            self.table.reset(Some(path.clone()));
            self.grid.reset(Some(path));
        }
    }

    /// `file.open` and `file.copyPath` for the selected hits; everything else of the files
    /// does nothing while the hits are shown.
    fn search_command(&mut self, command: &str) {
        let Some(search) = &self.search else {
            return;
        };
        let hits = search.selected_hits();
        match command {
            "file.open" => {
                let mut events = Vec::new();
                self.open_hits(&hits, &mut events);
                self.events.append(&mut events);
            }
            "file.copyPath" if !hits.is_empty() => {
                let lines: Vec<String> = hits
                    .iter()
                    .map(|h| h.path.to_string_lossy().into_owned())
                    .collect();
                self.copy_text = Some(lines.join("\n"));
            }
            _ => {}
        }
    }

    /// Opens the context menu and asks for the programs that open the selected files.
    fn open_menu(&mut self, pos: egui::Pos2, out: &mut Vec<PaneEvent>) {
        let paths: Vec<PathBuf> = self.targets().into_iter().map(|t| t.path).collect();
        let apps = if paths.is_empty() {
            Some(Vec::new())
        } else {
            out.push(PaneEvent::OpenWithList(paths.clone()));
            None
        };
        self.menu = Some(ContextMenu {
            pos,
            paths,
            apps,
            shown: false,
        });
    }

    /// The programs for these files have been found: the menu shows them if it is still about
    /// the same files.
    pub fn set_open_with(&mut self, paths: &[PathBuf], apps: Vec<AppChoice>) {
        if let Some(menu) = self.menu.as_mut()
            && menu.paths == paths
        {
            menu.apps = Some(apps);
        }
    }

    /// Whether the clipboard holds files, for the entry "Paste".
    pub fn set_paste_available(&mut self, available: bool) {
        self.paste_available = available;
    }

    /// What the menu of selected files offers, and the shortcuts it shows.
    pub fn set_menu(&mut self, menu: FileMenu, shortcuts: &Arc<HashMap<&'static str, String>>) {
        self.file_menu = menu;
        self.shortcuts = Arc::clone(shortcuts);
    }

    /// The lines of the context menu.
    fn menu_items(&self) -> Vec<MenuLine> {
        use MenuLine::{Command as C, Separator as S};
        let on_entry = !self.selection().is_empty();
        let items: &[MenuLine] = match (self.is_trash(), on_entry) {
            (true, true) => &[
                C("file.open"),
                S,
                C("file.restore"),
                C("file.copy"),
                C("file.delete"),
                S,
                C("file.emptyTrash"),
                S,
                C("file.properties"),
            ],
            (true, false) => &[C("file.emptyTrash"), S, C("view.refresh")],
            (false, true) => return self.selection_menu(),
            (false, false) => &[
                C("file.newFolder"),
                C("file.newFile"),
                S,
                C("file.paste"),
                S,
                C("view.refresh"),
                C("view.hidden"),
                S,
                C("file.properties"),
            ],
        };
        items.to_vec()
    }

    /// The menu of the selected files: what the settings ask for of what fits the selection.
    fn selection_menu(&self) -> Vec<MenuLine> {
        use MenuLine::{Command as C, Compress, Extract, OpenWith};
        let show = self.file_menu;
        // Opening is for one entry; with several the menu is about what is done with them all.
        let targets = self.targets();
        let single = targets.len() == 1;
        // A folder is entered, not opened with a program.
        let one_file = single && targets.iter().all(|t| !t.is_dir);
        let archives = self.enabled("archive.extractHere") == Some(true);
        let blocks = [
            vec![
                (show.new_folder, C("file.newFolder")),
                (show.new_file, C("file.newFile")),
            ],
            vec![
                (show.open && single, C("file.open")),
                (show.edit, C("file.edit")),
                (show.open_with && one_file, OpenWith),
            ],
            vec![
                (show.duplicate, C("file.duplicate")),
                (show.copy, C("file.copy")),
                (show.cut, C("file.cut")),
                (show.paste, C("file.paste")),
                (show.copy_path, C("file.copyPath")),
                (show.link, C("file.link")),
                (show.extract && archives, Extract),
                // An archive is not packed once more.
                (show.compress && !archives, Compress),
            ],
            vec![
                (show.rename, C("file.rename")),
                (show.trash, C("file.trash")),
            ],
            vec![(show.properties && single, C("file.properties"))],
        ];
        let mut lines = Vec::new();
        for block in blocks {
            let mut wanted = block
                .into_iter()
                .filter_map(|(shown, line)| shown.then_some(line))
                .peekable();
            if wanted.peek().is_some() && !lines.is_empty() {
                lines.push(MenuLine::Separator);
            }
            lines.extend(wanted);
        }
        lines
    }

    /// Whether the menu may offer this command now (the pane's own rule, and for "Paste" what
    /// the clipboard holds).
    fn menu_enabled(&self, command: &str) -> bool {
        if command == "file.paste" && !self.paste_available {
            return false;
        }
        self.enabled(command).unwrap_or(true)
    }

    /// The menu of the secondary button: it only hands commands to the application.
    fn context_menu(&mut self, ui: &mut Ui, out: &mut Vec<PaneEvent>) {
        let id = ui.id().with("context-menu");
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        if !std::mem::replace(&mut menu.shown, true) {
            egui::Popup::open_id(ui.ctx(), id);
        } else if !egui::Popup::is_id_open(ui.ctx(), id) {
            // Closed by a click beside it, by Escape or by another menu.
            self.menu = None;
            return;
        }
        let (pos, paths) = (menu.pos, menu.paths.clone());
        let apps = menu.apps.clone();
        let items = self.menu_items();
        let mut chosen: Option<&'static str> = None;
        let mut program: Option<String> = None;
        let hidden = self.show_hidden;
        let popup = egui::Popup::new(id, ui.ctx().clone(), pos, ui.layer_id())
            .kind(egui::PopupKind::Menu)
            .layout(Layout::top_down_justified(Align::Min))
            .style(kit_app::menu_style)
            .open_memory(None);
        popup.show(|ui| {
            ui.set_min_width(190.0);
            for item in &items {
                match item {
                    MenuLine::Separator => {
                        ui.separator();
                    }
                    MenuLine::Command(command) => {
                        let label = t(&format!("command.{command}")).to_owned();
                        let enabled = self.menu_enabled(command);
                        // A switch shows a tick in the place of the icon.
                        let icon = if *command == "view.hidden" {
                            hidden.then_some("path.accept")
                        } else {
                            menu_icon(command)
                        };
                        let mut button = kit_app::menu_button_of(ui, icon, &label);
                        if let Some(text) = self.shortcuts.get(command) {
                            button = button.shortcut_text(text.as_str());
                        }
                        if ui.add_enabled(enabled, button).clicked() {
                            chosen = Some(command);
                        }
                    }
                    MenuLine::Extract | MenuLine::Compress => {
                        let unpacks = *item == MenuLine::Extract;
                        let (title, icon) = if unpacks {
                            ("file.extract", "tree.folderOpen")
                        } else {
                            ("file.compress", "tree.zip")
                        };
                        let commands = || {
                            tools::ARCHIVE
                                .iter()
                                .copied()
                                .filter(move |c| tools::extracts(c) == unpacks)
                        };
                        let enabled = commands().any(|c| self.menu_enabled(c));
                        ui.add_enabled_ui(enabled, |ui| {
                            kit_app::sub_menu(ui, Some(icon), t(title), |ui| {
                                for command in commands() {
                                    let label = t(&format!("command.{command}")).to_owned();
                                    if kit_app::menu_item(ui, None, &label).clicked() {
                                        chosen = Some(command);
                                        ui.close();
                                    }
                                }
                            });
                        });
                    }
                    MenuLine::OpenWith => {
                        kit_app::sub_menu(ui, Some("tab.move"), t("file.open_with"), |ui| {
                            match &apps {
                                None => {
                                    ui.add_enabled(
                                        false,
                                        egui::Button::new(t("file.open_with.loading")),
                                    );
                                }
                                Some(list) if list.is_empty() => {
                                    ui.add_enabled(
                                        false,
                                        egui::Button::new(t("file.open_with.none")),
                                    );
                                }
                                Some(list) => {
                                    for app in list {
                                        if ui.button(&app.name).clicked() {
                                            program = Some(app.id.clone());
                                            ui.close();
                                        }
                                    }
                                }
                            }
                        });
                    }
                }
            }
        });
        if let Some(command) = chosen {
            out.push(PaneEvent::Command(command));
        }
        let picked = program.is_some();
        if let Some(app) = program {
            out.push(PaneEvent::OpenWith { app, paths });
        }
        if chosen.is_some() || picked {
            egui::Popup::close_id(ui.ctx(), id);
            self.menu = None;
        }
    }
}

fn target_of(row: &kit_fs::Row) -> Target {
    Target {
        path: row.path.clone(),
        ident: row.ident,
        is_dir: row.kind == kit_fs::Kind::Dir,
        name: row.label.clone(),
    }
}

/// The name of a sort key as kept in the saved state.
pub fn sort_key_name(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "name",
        SortKey::Size => "size",
        SortKey::Kind => "kind",
        SortKey::Modified => "modified",
        SortKey::Original => "original",
        SortKey::Deleted => "deleted",
    }
}

/// The sort key of a saved name; an unknown name means the name.
pub fn sort_key_from_name(name: &str) -> SortKey {
    match name {
        "size" => SortKey::Size,
        "kind" => SortKey::Kind,
        "modified" => SortKey::Modified,
        "original" => SortKey::Original,
        "deleted" => SortKey::Deleted,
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

    #[test]
    fn the_context_menu_offers_what_fits_the_place() {
        let pane = Pane::new(PathBuf::from("/"), Arc::new(|| {}));
        // Nothing selected: what makes something new.
        let empty = pane.menu_items();
        assert!(empty.contains(&MenuLine::Command("file.newFolder")));
        assert!(!empty.contains(&MenuLine::Command("file.trash")));
        assert!(!empty.contains(&MenuLine::OpenWith));
        // Every offered command is one the pane knows.
        let commands = |lines: &[MenuLine]| -> Vec<&'static str> {
            lines
                .iter()
                .filter_map(|l| match l {
                    MenuLine::Command(c) => Some(*c),
                    _ => None,
                })
                .collect()
        };
        for command in commands(&empty) {
            assert!(
                pane.enabled(command).is_some()
                    || pane.checked(command).is_some()
                    || command == "view.refresh",
                "{command}"
            );
        }
        assert!(!pane.summary().temporary);
        let tmp = Pane::new(PathBuf::from("/tmp/x"), Arc::new(|| {}));
        assert!(tmp.summary().temporary);
    }

    #[test]
    fn paste_in_the_menu_follows_the_clipboard() {
        let mut pane = Pane::new(PathBuf::from("/"), Arc::new(|| {}));
        assert!(pane.menu_enabled("file.paste"));
        pane.set_paste_available(false);
        assert!(!pane.menu_enabled("file.paste"));
        assert!(pane.menu_enabled("file.newFolder"));
    }

    #[test]
    fn programs_arrive_only_for_the_files_the_menu_is_about() {
        let mut pane = Pane::new(PathBuf::from("/"), Arc::new(|| {}));
        let apps = vec![AppChoice {
            id: "a.desktop".into(),
            name: "A".into(),
        }];
        pane.menu = Some(ContextMenu {
            shown: false,
            pos: egui::pos2(0.0, 0.0),
            paths: vec![PathBuf::from("/x")],
            apps: None,
        });
        pane.set_open_with(&[PathBuf::from("/other")], apps.clone());
        assert_eq!(pane.menu_apps_for_test(), None);
        pane.set_open_with(&[PathBuf::from("/x")], apps.clone());
        assert_eq!(pane.menu_apps_for_test(), Some(apps));
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "test fixture: it removes only the folder of its own in the temp folder"
    )]
    fn remove_fixture(dir: &Path) {
        let _ = std::fs::remove_dir_all(dir);
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "test fixture: it writes only into a folder of its own in the temp folder"
    )]
    fn search_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tablion-pane-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub/deeper")).unwrap();
        std::fs::write(d.join("note-1.txt"), b"x").unwrap();
        std::fs::write(d.join("sub/deeper/note-2.txt"), b"x").unwrap();
        std::fs::write(d.join("sub/other.txt"), b"x").unwrap();
        d
    }

    #[test]
    fn the_search_finds_below_the_folder_and_the_file_commands_stay_away_from_the_hits() {
        let root = search_dir("find");
        let mut pane = Pane::new(root.clone(), Arc::new(|| {}));
        let hits = pane.search_for_test("note");
        assert_eq!(hits.len(), 2);
        assert!(pane.searching());
        // Nothing of the folder behind the hits can be changed (R5) ...
        assert!(pane.targets().is_empty());
        assert!(!pane.focused());
        for command in ["file.trash", "file.delete", "file.rename", "file.newFolder"] {
            assert_eq!(pane.enabled(command), Some(false), "{command}");
            assert!(pane.run(command));
        }
        assert!(pane.take_events().is_empty());
        // ... but the hits can be opened and their paths copied.
        assert_eq!(pane.enabled("file.open"), Some(false));
        pane.select_hit_for_test(&root.join("sub/deeper/note-2.txt"));
        assert_eq!(pane.enabled("file.open"), Some(true));
        assert!(pane.run("file.open"));
        assert_eq!(
            pane.take_events(),
            [PaneEvent::Open(root.join("sub/deeper/note-2.txt"))]
        );
        pane.close_search();
        assert!(!pane.searching());
        assert_eq!(pane.enabled("file.newFolder"), Some(true));
        remove_fixture(&root);
    }

    #[test]
    fn opening_a_folder_hit_enters_it_and_ends_the_search() {
        let root = search_dir("enter");
        let mut pane = Pane::new(root.clone(), Arc::new(|| {}));
        let hits = pane.search_for_test("deeper");
        assert_eq!(hits.len(), 1);
        pane.select_hit_for_test(&root.join("sub/deeper"));
        assert!(pane.run("file.open"));
        assert_eq!(pane.folder(), root.join("sub/deeper"));
        assert!(!pane.searching());
        remove_fixture(&root);
    }

    #[test]
    fn going_elsewhere_ends_the_search_and_the_trash_has_none() {
        let root = search_dir("leave");
        let mut pane = Pane::new(root.clone(), Arc::new(|| {}));
        pane.search_for_test("note");
        pane.up();
        assert!(!pane.searching());
        pane.go(kit_fs::trash::location());
        pane.run("nav.search");
        assert!(!pane.searching());
        assert_eq!(pane.enabled("nav.search"), Some(false));
        remove_fixture(&root);
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "test fixture: it writes only into a folder of its own in the temp folder"
    )]
    #[test]
    fn hidden_folders_are_searched_only_when_hidden_files_are_shown() {
        let root = search_dir("hidden");
        std::fs::create_dir_all(root.join(".cache")).unwrap();
        std::fs::write(root.join(".cache/note-3.txt"), b"x").unwrap();
        let mut pane = Pane::new(root.clone(), Arc::new(|| {}));
        assert_eq!(pane.search_for_test("note").len(), 2);
        pane.close_search();
        pane.toggle_hidden();
        assert_eq!(pane.search_for_test("note").len(), 3);
        remove_fixture(&root);
    }
}
