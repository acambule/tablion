//! One file pane: a folder shown as a table, with the way back and forward. Everything here
//! lives on the window thread; reading folders is done by `kit-fs` in the background.

use std::path::{Path, PathBuf};

use kit_app::egui::{self, Ui};
use kit_fileview::{History, TableEvent, TableState};
use kit_fs::{Excludes, FolderTree, Fs, Sort};
use kit_icons::IconManager;
use kit_pathbar::{PathBar, PathBarEvent};
use kit_tasks::Wake;

/// Answers of the readers taken in per frame.
const EVENTS_PER_FRAME: usize = 256;

/// What the pane asks of the application.
#[derive(Debug, PartialEq, Eq)]
pub enum PaneEvent {
    /// A file is to be opened with the program of the system.
    Open(PathBuf),
}

pub struct Pane {
    fs: Fs,
    tree: FolderTree,
    pub table: TableState,
    icons: IconManager,
    history: History,
    show_hidden: bool,
    sort: Sort,
    bar: PathBar,
}

impl Pane {
    pub fn new(start: PathBuf, wake: Wake) -> Self {
        let mut pane = Self {
            bar: PathBar::new(wake.clone()),
            fs: Fs::new(wake),
            tree: FolderTree::new(start.clone(), Excludes::default(), false),
            table: TableState::default(),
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

    pub fn folder(&self) -> &Path {
        self.history.current()
    }

    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    pub fn can_back(&self) -> bool {
        self.history.can_back()
    }

    pub fn can_forward(&self) -> bool {
        self.history.can_forward()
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
        self.table.reset(select);
    }

    pub fn go(&mut self, to: PathBuf) {
        self.history.go(to);
        self.show_folder(None);
    }

    pub fn back(&mut self) {
        let left = self.history.back().map(Path::to_owned);
        if left.is_some() {
            self.show_folder(left);
        }
    }

    pub fn forward(&mut self) {
        let left = self.history.forward().map(Path::to_owned);
        if left.is_some() {
            self.show_folder(left);
        }
    }

    pub fn up(&mut self) {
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

    pub fn zoom(&self) -> f32 {
        self.table.zoom()
    }

    pub fn set_zoom(&mut self, zoom: f32) {
        self.table.set_zoom(zoom);
    }

    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.tree.set_show_hidden(self.show_hidden);
    }

    #[cfg(test)]
    pub fn rows(&self) -> &[kit_fs::Row] {
        self.tree.rows_cached()
    }

    /// Takes in what the background readers found. Call it once per frame.
    pub fn tick(&mut self) {
        for event in self.fs.poll(EVENTS_PER_FRAME) {
            self.tree.apply(event);
        }
        self.bar.tick();
    }

    /// Draws the pane and returns what the application has to do.
    pub fn show(&mut self, ui: &mut Ui) -> Vec<PaneEvent> {
        let mut out = Vec::new();
        let folder = self.history.current().to_owned();
        let bar = egui::Panel::top("pathbar")
            .show(ui, |ui| self.bar.show(ui, &folder))
            .inner;
        if let Some(PathBarEvent::Go(path)) = bar {
            self.go(path);
            self.table.focus();
        }
        for event in self
            .table
            .show(ui, &mut self.tree, &mut self.fs, &mut self.icons)
        {
            match event {
                TableEvent::Open(path) => out.push(PaneEvent::Open(path)),
                TableEvent::Enter(path) => self.go(path),
                TableEvent::Sorted(sort) => self.sort = sort,
                TableEvent::Selected => {}
            }
        }
        out
    }
}
