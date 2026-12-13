//! The desk: groups, panes and tabs of Tablion, and the live file panes of the tabs that are
//! shown.
//!
//! The state of every tab is plain data (`TabState`, in `tablion-core`). Only the tab that is
//! shown in a pane has a live `Pane` with its readers and watchers; a tab that is hidden gives
//! its pane up and keeps what it needs to bring it back. The desk never touches files: saving
//! is handed to the application as an [`Effect::Write`] for a background task.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use kit_app::egui::{self, Ui};
use kit_app::{t, tf};
use kit_iconpicker::{IconPicker, Outcome};
use kit_icons::IconManager;
use kit_tasks::Wake;
use kit_workspaces::{Closed, Place, Slot, Split, Tab, TabId, WorkspaceId};
use kit_workspaces_view::{Event, GroupAction, TabAction, ViewColors, ViewHost, WorkspacesView};
use tablion_core::{Groups, Loaded, Notice, SaveClock, Store, TabState, folder_title};
use tablion_import::{Imported, Mode};

use crate::batch::{Answer, BatchDialog};
use crate::fileops::{ClipAction, FileAction};
use crate::pane::{Pane, PaneEvent, Summary};
use crate::properties::{Answer as PropsAnswer, Change, PropertiesDialog};

/// How many closed tabs can be brought back.
const REOPEN_LIMIT: usize = 20;

/// What the desk asks the application to do.
#[derive(Debug)]
pub enum Effect {
    /// Open a file with the program of the system.
    Open(PathBuf),
    /// A command of the application, queued like a menu entry.
    Command(String),
    /// Read the session of the old version in the background and report it back.
    ReadLegacy(PathBuf),
    /// Read an entry for the dialog "Properties" in the background and report it back.
    ReadProperties(PathBuf),
    /// Make this program the default for the type.
    SetDefaultApp { mime: String, id: String },
    /// Tell the user.
    Message(String),
    /// A change of files the user asked for; the engine does it.
    File(FileAction),
    /// Something for the clipboard.
    Clip(ClipAction),
    /// Entries were dropped on a folder (see `kit-dnd`).
    Drop(kit_dnd::Drop),
    /// Entries are dragged out of the window, to other programs.
    DragOut(kit_dnd::Payload),
    /// Find the programs that open these files and report them back (`Desk::set_open_with`).
    OpenWithList(Vec<PathBuf>),
    /// Let the user choose a file for the session (import) or a name to write it to (export),
    /// starting at `start`.
    ChooseFile {
        purpose: FilePurpose,
        start: PathBuf,
    },
    /// Open this file in the editor of the user.
    Edit(PathBuf),
    /// Open these files with the program of this desktop file ID.
    OpenWith { app: String, paths: Vec<PathBuf> },
    /// Write the saved state in the background.
    Write { store: Store, json: String },
}

/// A question the user has to answer before something is done.
enum Dialog {
    Rename {
        group: WorkspaceId,
        name: String,
        icon: String,
        color: String,
        /// The dialog for choosing the icon, on top of this one.
        picker: Option<Box<IconPicker>>,
    },
    Close {
        group: WorkspaceId,
    },
    Import(ImportDialog),
    Batch(Box<BatchDialog>),
    Properties(Box<PropertiesDialog>),
}

/// What the import of the old session shows and what the user chose.
struct ImportDialog {
    path: String,
    /// The path that was asked for last; an answer for another path is old.
    asked: PathBuf,
    state: ImportState,
    mode: Mode,
    chosen: Vec<bool>,
}

enum ImportState {
    Reading,
    Ready(Imported),
    Failed(String),
}

/// What a file chosen by the user is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilePurpose {
    ImportSession,
    ExportSession,
}

/// Where the Python version kept its session: `$XDG_STATE_HOME/Tablion/Tablion/session.json`.
fn legacy_session_path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("state")))
        .unwrap_or_else(|| PathBuf::from("/"));
    base.join("Tablion").join("Tablion").join("session.json")
}

/// Seconds since 1970.
fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub struct Desk {
    groups: Groups,
    live: HashMap<TabId, Pane>,
    view: WorkspacesView,
    options: crate::settings::Options,
    closed: Vec<Closed<TabState>>,
    clock: SaveClock,
    store: Option<Store>,
    /// `false` while saving would replace a file of a newer version.
    may_save: bool,
    /// The text handed over last, so that nothing is written twice.
    saved: String,
    /// What the user did with each live list at the last look, to notice a change.
    marks: HashMap<TabId, (usize, Option<kit_fs::EntryId>, i32)>,
    wake: Wake,
    icons: IconManager,
    dialog: Option<Dialog>,
    home: PathBuf,
    notice: Option<Notice>,
    /// Cut entries, shown faded in every list.
    dimmed: std::collections::HashSet<PathBuf>,
    /// The trash folders to list instead of searching the system (tests).
    trashes: Option<Vec<PathBuf>>,
    /// The shortcuts of the commands of the context menus.
    shortcuts: Arc<HashMap<&'static str, String>>,
    /// What was asked for in the bar of groups, for the next [`Desk::show`].
    bar_events: Vec<Event>,
}

/// The room of the burger menu in the bar of groups.
const BURGER_ROOM: f32 = 40.0;

/// The part of the desk the view draws into: the live panes, and what they report.
struct Host<'a> {
    live: &'a mut HashMap<TabId, Pane>,
    reports: Vec<(TabId, PaneEvent)>,
    /// Draws the button of the burger menu, at the left of the bar of groups (only while that
    /// bar is drawn).
    burger: Option<&'a mut dyn FnMut(&mut Ui)>,
}

impl ViewHost<TabState> for Host<'_> {
    fn group_bar_lead(&self) -> f32 {
        BURGER_ROOM
    }

    fn group_bar_lead_ui(&mut self, ui: &mut Ui) {
        if let Some(burger) = &mut self.burger {
            // The button stands in the corner above the sidebar.
            ui.add_space((BURGER_ROOM - kit_app::BURGER) / 2.0);
            burger(ui);
        }
    }

    fn tab_title(&self, tab: &Tab<TabState>) -> String {
        if kit_fs::trash::is_location(&tab.data.folder) {
            return t("tab.trash").to_owned();
        }
        folder_title(&tab.data.folder)
    }

    fn tab_folder(&self, tab: &Tab<TabState>) -> Option<(PathBuf, String)> {
        let folder = &tab.data.folder;
        if kit_fs::trash::is_location(folder) {
            return None;
        }
        Some((folder.clone(), folder_title(folder)))
    }

    fn tab_tooltip(&self, tab: &Tab<TabState>) -> Option<String> {
        Some(tab.data.folder.display().to_string())
    }

    fn paint_group_icon(&mut self, ui: &Ui, name: &str, rect: egui::Rect, color: egui::Color32) {
        kit_iconpicker::paint(ui, name, rect, color);
    }

    fn pane_ui(
        &mut self,
        ui: &mut Ui,
        _group: WorkspaceId,
        _slot: Slot,
        tab: &Tab<TabState>,
        _focused: bool,
    ) {
        if let Some(pane) = self.live.get_mut(&tab.id) {
            for event in pane.show(ui) {
                self.reports.push((tab.id, event));
            }
        }
    }
}

impl Desk {
    /// The desk for what was loaded (or a first start without a store, in tests).
    /// What the settings say; drawn and used from the next frame on.
    pub fn set_options(&mut self, options: &crate::settings::Options) {
        self.view.tab_close_always = options.file_tab_close;
        self.view.group_close = options.group_close;
        self.view.tab_menu = options.tab_menu;
        self.view.group_menu = options.group_menu;
        self.options = options.clone();
    }

    pub fn new(loaded: Option<Loaded>, store: Option<Store>, home: PathBuf, wake: Wake) -> Self {
        let (groups, notice, may_save) = match loaded {
            Some(l) => (l.groups, l.notice, l.may_save),
            None => (
                tablion_core::fresh(t("group.default"), home.clone()),
                None,
                true,
            ),
        };
        let mut groups = groups;
        // A group without a name (the one of a first start) gets the usual one.
        let nameless: Vec<(WorkspaceId, String)> = groups
            .groups()
            .iter()
            .filter(|g| g.name.is_empty())
            .map(|g| (g.id, g.icon.clone()))
            .collect();
        for (id, icon) in nameless {
            let _ = groups.rename_group(id, t("group.default"), icon);
        }
        Self {
            groups,
            live: HashMap::new(),
            view: WorkspacesView::default(),
            options: crate::settings::Options::default(),
            closed: Vec::new(),
            clock: SaveClock::default(),
            store,
            may_save,
            saved: String::new(),
            marks: HashMap::new(),
            wake,
            icons: IconManager::new(),
            dialog: None,
            bar_events: Vec::new(),
            shortcuts: Arc::default(),
            home,
            notice,
            dimmed: std::collections::HashSet::new(),
            trashes: None,
        }
    }

    #[cfg(test)]
    pub fn groups(&self) -> &Groups {
        &self.groups
    }

    #[cfg(test)]
    pub fn view(&self) -> &WorkspacesView {
        &self.view
    }

    /// What the user has to be told about loading, once.
    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take().map(|n| {
            t(match n {
                Notice::Recovered => "notice.state_recovered",
                Notice::Fresh => "notice.state_fresh",
                Notice::TooNew => "notice.state_too_new",
            })
            .to_owned()
        })
    }

    // ---- what is live ----

    /// The tabs that are shown: the shown tab of every shown pane of the shown group.
    fn visible(&self) -> Vec<TabId> {
        let Some(group) = self.groups.active() else {
            return Vec::new();
        };
        group
            .shown()
            .filter_map(|slot| group.pane(slot)?.active)
            .collect()
    }

    /// The live pane of the tab that has the focus.
    fn focused(&self) -> Option<(TabId, &Pane)> {
        let id = self.groups.focused_tab()?.id;
        self.live.get(&id).map(|p| (id, p))
    }

    fn focused_mut(&mut self) -> Option<(TabId, &mut Pane)> {
        let id = self.groups.focused_tab()?.id;
        self.live.get_mut(&id).map(|p| (id, p))
    }

    /// A shown pane has a tab, always: a pane that lost its last one gets a new tab, in every
    /// group (a group that is not shown starts at the home folder).
    fn fill_empty_panes(&mut self) {
        let active = self.groups.active_id();
        let look = self.groups.focused_tab().map(|t| t.data.sibling());
        let empty: Vec<(WorkspaceId, Slot)> = self
            .groups
            .groups()
            .iter()
            .flat_map(|g| {
                g.shown()
                    .filter(|s| g.pane(*s).is_some_and(|p| p.tabs.is_empty()))
                    .map(|s| (g.id, s))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (group, slot) in empty {
            let base = match (&look, group == active) {
                (Some(look), true) => look.clone(),
                _ => TabState::new(self.home.clone()),
            };
            let _ = self.groups.open_tab(
                Place {
                    group,
                    slot,
                    index: 0,
                },
                base,
            );
            self.clock.mark(Instant::now());
        }
    }

    /// Gives up the panes of tabs that are not shown and makes the ones that are.
    fn sync_live(&mut self) {
        let visible = self.visible();
        let hidden: Vec<TabId> = self
            .live
            .keys()
            .filter(|id| !visible.contains(id))
            .copied()
            .collect();
        for id in hidden {
            if let Some(pane) = self.live.remove(&id) {
                self.keep(id, &pane);
            }
            self.marks.remove(&id);
        }
        let focused = self.groups.focused_tab().map(|t| t.id);
        for id in visible {
            if self.live.contains_key(&id) {
                continue;
            }
            let Some(tab) = self.groups.tab(id) else {
                continue;
            };
            let mut pane = Pane::from_state(&tab.data, self.wake.clone());
            if Some(id) == focused {
                pane.focus();
            }
            pane.set_dimmed(&self.dimmed);
            if let Some(trashes) = &self.trashes {
                pane.set_trashes(trashes);
            }
            self.live.insert(id, pane);
        }
        for (id, pane) in &mut self.live {
            pane.pinned = self.groups.tab(*id).is_some_and(|t| t.pinned);
        }
    }

    /// Takes what a pane knows into the state of its tab (with selection and scroll position).
    fn keep(&mut self, id: TabId, pane: &Pane) {
        if let Some(tab) = self.groups.tab_mut(id) {
            let state = pane.state(true);
            if tab.data != state {
                tab.data = state;
                self.clock.mark(Instant::now());
            }
        }
    }

    /// Notices what the live panes did: a folder, a view, a selection.
    fn watch(&mut self, now: Instant) {
        let ids: Vec<TabId> = self.live.keys().copied().collect();
        for id in ids {
            let Some(pane) = self.live.get(&id) else {
                continue;
            };
            let state = pane.state(false);
            let marks = pane.marks();
            let mut changed = self.marks.insert(id, marks) != Some(marks);
            if let Some(tab) = self.groups.tab_mut(id)
                && !tab.data.same_place_and_look(&state)
            {
                tab.data = TabState {
                    selected: tab.data.selected.clone(),
                    scroll: tab.data.scroll,
                    ..state
                };
                changed = true;
            }
            if changed {
                self.clock.mark(now);
            }
        }
    }

    /// Opens a folder in a new tab of the shown pane (the folder of the command line).
    pub fn open_folder(&mut self, folder: PathBuf) {
        let group = self.groups.active_id();
        let slot = self.groups.active().map_or(Slot(0), |g| g.active);
        let data = self
            .groups
            .focused_tab()
            .map(|t| t.data.at(folder.clone()))
            .unwrap_or_else(|| TabState::new(folder));
        if let Ok(id) = self.groups.open_tab_after_active(group, slot, data) {
            self.activated(id);
        }
    }

    /// The folder of the focused pane, to mark it in the sidebar.
    pub fn current_folder(&self) -> Option<&std::path::Path> {
        self.focused().map(|(_, p)| p.folder())
    }

    /// Shows a folder in the focused pane (a pinned tab opens a new one).
    pub fn go_focused(&mut self, folder: PathBuf) {
        if let Some((_, pane)) = self.focused_mut() {
            pane.go(folder);
        }
    }

    // ---- per frame ----

    /// The shortcuts the context menus of the lists show.
    pub fn set_shortcuts(&mut self, shortcuts: HashMap<&'static str, String>) {
        if *self.shortcuts != shortcuts {
            self.shortcuts = Arc::new(shortcuts);
        }
    }

    /// Draws the bar with the burger menu and the groups, across the whole window. What the
    /// user asks for in it is carried out with the rest of the desk, by [`Desk::show`].
    pub fn show_bar(&mut self, ui: &mut Ui, burger: &mut dyn FnMut(&mut Ui)) {
        let colors = ViewColors::from_visuals(ui.visuals());
        let mut host = Host {
            live: &mut self.live,
            reports: Vec::new(),
            burger: Some(burger),
        };
        let events = self
            .view
            .show_group_bar(ui, &self.groups, &mut host, &colors);
        self.bar_events.extend(events);
    }

    /// Draws the desk into `ui` and carries out what the user asked for.
    pub fn show(&mut self, ui: &mut Ui) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.fill_empty_panes();
        self.sync_live();
        for pane in self.live.values_mut() {
            pane.set_menu(self.options.file_menu, &self.shortcuts);
        }
        let colors = ViewColors::from_visuals(ui.visuals());
        let mut host = Host {
            live: &mut self.live,
            reports: Vec::new(),
            burger: None,
        };
        let mut events = std::mem::take(&mut self.bar_events);
        events.extend(self.view.show(ui, &self.groups, &mut host, &colors));
        let reports = host.reports;
        // After everything is drawn: the hint at the pointer, and what was dropped where.
        effects.extend(kit_dnd::leaving(ui.ctx()).map(Effect::DragOut));
        effects.extend(kit_dnd::end_frame(ui.ctx()).map(Effect::Drop));
        for (tab, report) in reports {
            self.report(tab, report, &mut effects);
        }
        for event in events {
            self.apply(event, &mut effects);
        }
        effects
    }

    /// Once a frame, before drawing: takes in what the readers found, notices changes and hands
    /// over the state to be saved when it is time.
    pub fn tick(&mut self, ctx: &egui::Context, now: Instant) -> Vec<Effect> {
        for pane in self.live.values_mut() {
            pane.tick();
        }
        self.watch(now);
        let mut effects = Vec::new();
        if self.clock.due(now) {
            effects.extend(self.write_now());
        } else if let Some(wait) = self.clock.wait(now) {
            ctx.request_repaint_after(wait);
        }
        effects
    }

    /// The state to save, as text for a background task; `None` if there is nothing to write.
    /// What the shown panes know of their tabs goes back into the groups.
    fn keep_live_states(&mut self) {
        let ids: Vec<TabId> = self.live.keys().copied().collect();
        for id in ids {
            if let Some(pane) = self.live.remove(&id) {
                self.keep(id, &pane);
                self.live.insert(id, pane);
            }
        }
    }

    fn write_now(&mut self) -> Option<Effect> {
        self.clock.saved();
        let store = self.store.clone().filter(|_| self.may_save)?;
        self.keep_live_states();
        let json = self.groups.to_json();
        if json == self.saved {
            return None;
        }
        self.saved.clone_from(&json);
        Some(Effect::Write { store, json })
    }

    /// The state to write when the window closes, if it changed since the last write.
    pub fn final_write(&mut self) -> Option<Effect> {
        self.write_now()
    }

    // ---- reports of panes ----

    fn report(&mut self, tab: TabId, report: PaneEvent, effects: &mut Vec<Effect>) {
        match report {
            PaneEvent::Open(path) => effects.push(Effect::Open(path)),
            PaneEvent::Command(command) => effects.push(Effect::Command(command.to_owned())),
            PaneEvent::NewTab(path) => self.open_next_to(tab, path, true),
            PaneEvent::NewTabByMiddleClick(path) => {
                let show = self.options.middle_click_foreground;
                self.open_next_to(tab, path, show);
            }
            PaneEvent::File(action) => effects.push(Effect::File(action)),
            PaneEvent::Clip(action) => effects.push(Effect::Clip(action)),
            PaneEvent::OpenWithList(paths) => effects.push(Effect::OpenWithList(paths)),
            PaneEvent::Edit(path) => effects.push(Effect::Edit(path)),
            PaneEvent::OpenWith { app, paths } => effects.push(Effect::OpenWith { app, paths }),
            PaneEvent::Properties { path, read_only } => {
                effects.push(Effect::ReadProperties(path.clone()));
                self.dialog = Some(Dialog::Properties(Box::new(PropertiesDialog::new(
                    path, read_only,
                ))));
            }
            PaneEvent::BatchRename {
                folder,
                targets,
                existing,
            } => {
                self.dialog = Some(Dialog::Batch(Box::new(BatchDialog::new(
                    folder, targets, existing,
                ))))
            }
        }
    }

    /// The programs for the files of an open context menu have been found.
    pub fn set_open_with(&mut self, paths: &[PathBuf], apps: &[crate::openwith::AppChoice]) {
        for pane in self.live.values_mut() {
            pane.set_open_with(paths, apps.to_vec());
        }
    }

    /// Whether the clipboard holds files (for "Paste" in the context menus).
    pub fn set_paste_available(&mut self, available: bool) {
        for pane in self.live.values_mut() {
            pane.set_paste_available(available);
        }
    }

    /// A new entry exists: the list that shows its folder puts a field for its name on it.
    pub fn begin_rename_in(&mut self, path: &std::path::Path) {
        let Some(folder) = path.parent() else { return };
        let target = self
            .visible()
            .into_iter()
            .find(|id| self.live.get(id).is_some_and(|p| p.folder() == folder));
        if let Some(pane) = target.and_then(|id| self.live.get_mut(&id)) {
            pane.begin_rename(path.to_owned());
            pane.focus();
        }
    }

    #[cfg(test)]
    pub fn open_menu_for_test(&mut self, effects: &mut Vec<Effect>) {
        let mut events = Vec::new();
        let tab = self.focused_mut().map(|(id, pane)| {
            pane.open_menu_for_test(&mut events);
            id
        });
        if let Some(tab) = tab {
            for event in events {
                self.report(tab, event, effects);
            }
        }
    }

    #[cfg(test)]
    pub fn menu_lines_for_test(&mut self) -> Vec<String> {
        self.focused_mut()
            .map(|(_, pane)| pane.menu_lines_for_test())
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub fn menu_apps_for_test(&self) -> Option<Vec<crate::openwith::AppChoice>> {
        let id = self.groups.focused_tab()?.id;
        self.live.get(&id)?.menu_apps_for_test()
    }

    #[cfg(test)]
    /// Acts as if a folder was clicked with the middle button in the shown tab.
    pub fn middle_click_for_test(&mut self, folder: PathBuf) {
        if let Some(tab) = self.groups.focused_tab().map(|t| t.id) {
            let mut effects = Vec::new();
            self.report(tab, PaneEvent::NewTabByMiddleClick(folder), &mut effects);
        }
    }

    #[cfg(test)]
    pub fn select_for_test(&mut self, names: &[&str]) {
        if let Some((_, pane)) = self.focused_mut() {
            pane.select_for_test(names);
        }
    }

    /// Searches in the focused pane and waits for the end; the number of hits (tests).
    #[cfg(test)]
    pub fn search_for_test(&mut self, text: &str) -> usize {
        self.focused_mut()
            .map_or(0, |(_, pane)| pane.search_for_test(text).len())
    }

    /// Lists these trash folders in every list instead of searching the system (tests).
    #[cfg(test)]
    pub fn set_trashes_for_test(&mut self, trashes: Vec<PathBuf>) {
        for pane in self.live.values_mut() {
            pane.set_trashes(&trashes);
        }
        self.trashes = Some(trashes);
    }

    /// Fades these entries in every list (what was cut); an empty set shows all as usual.
    pub fn set_dimmed(&mut self, paths: std::collections::HashSet<PathBuf>) {
        for pane in self.live.values_mut() {
            pane.set_dimmed(&paths);
        }
        self.dimmed = paths;
    }

    /// A name is being typed in the focused list.
    pub fn is_renaming(&self) -> bool {
        self.focused().is_some_and(|(_, p)| p.is_renaming())
    }

    /// Opens a tab behind another, in a folder, with the look of the other.
    /// A tab for `folder` next to `tab`; `show`: it becomes the shown tab, else the shown one
    /// stays.
    fn open_next_to(&mut self, tab: TabId, folder: PathBuf, show: bool) {
        let Some((group, slot)) = self.groups.find(tab) else {
            return;
        };
        let Some(data) = self.groups.tab(tab).map(|t| t.data.at(folder)) else {
            return;
        };
        let index = self
            .groups
            .group(group)
            .and_then(|g| g.pane(slot))
            .and_then(|p| p.index_of(tab))
            .map_or(0, |i| i + 1);
        if let Ok(id) = self.groups.open_tab(Place { group, slot, index }, data) {
            if show {
                self.activated(id);
            } else {
                // The new tab was made the shown one: the one we came from takes its place back.
                let _ = self.groups.activate_tab(tab);
            }
        }
    }

    /// A tab became the shown one: its list gets the keyboard.
    fn activated(&mut self, id: TabId) {
        if let Some(pane) = self.live.get_mut(&id) {
            pane.focus();
        }
        self.clock.mark(Instant::now());
    }

    // ---- events of the view ----

    fn apply(&mut self, event: Event, effects: &mut Vec<Effect>) {
        self.clock.mark(Instant::now());
        match event {
            Event::ActivateTab(id) => {
                let _ = self.groups.activate_tab(id);
                self.activated(id);
            }
            Event::FocusPane(group, slot) => {
                let _ = self.groups.focus(group, slot);
                if let Some(id) = self.groups.focused_tab().map(|t| t.id) {
                    self.activated(id);
                }
            }
            Event::NewTab(group, slot) => self.new_tab(group, slot),
            Event::Tab(id, action) => self.tab_action(id, action),
            Event::MoveTab { tab, to } => {
                let _ = self.groups.move_tab(tab, to);
            }
            Event::ActivateGroup(id) => {
                let _ = self.groups.activate_group(id);
            }
            Event::NewGroup => self.new_group(self.options.copy_group_tabs),
            Event::Group(id, action) => self.group_action(id, action),
            Event::MoveGroup { group, index } => {
                let _ = self.groups.move_group(group, index);
            }
            Event::SetSplit(group, split) => {
                let _ = self.groups.set_split(group, split);
            }
        }
        let _ = effects;
    }

    fn new_tab(&mut self, group: WorkspaceId, slot: Slot) {
        let data = self
            .groups
            .group(group)
            .and_then(|g| g.pane(slot))
            .and_then(|p| p.active_tab())
            .map(|t| t.data.sibling())
            .unwrap_or_else(|| TabState::new(self.home.clone()));
        if let Ok(id) = self.groups.open_tab_after_active(group, slot, data) {
            let _ = self.groups.focus(group, slot);
            self.activated(id);
        }
    }

    fn close_tab(&mut self, id: TabId) {
        // The pane is asked for what it knows, so that a closed tab comes back as it was.
        if let Some(pane) = self.live.remove(&id) {
            self.keep(id, &pane);
        }
        if let Ok(closed) = self.groups.close_tab(id) {
            self.closed.push(closed);
            if self.closed.len() > REOPEN_LIMIT {
                self.closed.remove(0);
            }
        }
        if let Some(new) = self.groups.focused_tab().map(|t| t.id) {
            self.activated(new);
        }
    }

    fn tab_action(&mut self, id: TabId, action: TabAction) {
        let Some((group, slot)) = self.groups.find(id) else {
            return;
        };
        let pane_tabs: Vec<(TabId, bool)> = self
            .groups
            .group(group)
            .and_then(|g| g.pane(slot))
            .map(|p| p.tabs.iter().map(|t| (t.id, t.pinned)).collect())
            .unwrap_or_default();
        let position = pane_tabs.iter().position(|(t, _)| *t == id).unwrap_or(0);
        match action {
            TabAction::Close => self.close_tab(id),
            TabAction::CloseOthers => {
                for (other, pinned) in &pane_tabs {
                    if *other != id && !pinned {
                        self.close_tab(*other);
                    }
                }
            }
            TabAction::CloseToLeft => {
                for (other, pinned) in pane_tabs.iter().take(position) {
                    if !pinned {
                        self.close_tab(*other);
                    }
                }
            }
            TabAction::CloseToRight => {
                for (other, pinned) in pane_tabs.iter().skip(position + 1) {
                    if !pinned {
                        self.close_tab(*other);
                    }
                }
            }
            TabAction::TogglePin => {
                let pinned = self.groups.tab(id).is_some_and(|t| t.pinned);
                let _ = self.groups.set_pinned(id, !pinned);
            }
            TabAction::Duplicate => {
                if let Some(pane) = self.live.get(&id) {
                    let state = pane.state(true);
                    if let Some(tab) = self.groups.tab_mut(id) {
                        tab.data = state;
                    }
                }
                if let Some(data) = self.groups.tab(id).map(|t| t.data.clone()) {
                    let place = Place {
                        group,
                        slot,
                        index: position + 1,
                    };
                    if let Ok(new) = self.groups.open_tab(place, data) {
                        self.activated(new);
                    }
                }
            }
            TabAction::MoveToGroup(target) => {
                if let Some(g) = self.groups.group(target) {
                    let slot = g.active;
                    let index = g.pane(slot).map_or(0, |p| p.tabs.len());
                    let _ = self.groups.move_tab(
                        id,
                        Place {
                            group: target,
                            slot,
                            index,
                        },
                    );
                }
            }
            TabAction::MoveToNewGroup => {
                let name = self.next_group_name();
                let target = self.groups.add_group(name, "");
                let _ = self.groups.move_tab(
                    id,
                    Place {
                        group: target,
                        slot: Slot(0),
                        index: 0,
                    },
                );
            }
        }
    }

    // ---- groups ----

    fn next_group_name(&self) -> String {
        tf(
            "group.name",
            &[("number", &self.groups.groups().len().to_string())],
        )
    }

    /// A new group with a tab where the shown tab is, or with copies of all tabs.
    fn new_group(&mut self, copy_tabs: bool) {
        self.sync_states_for_copy();
        let from = self.groups.active_id();
        if copy_tabs {
            let name = self
                .groups
                .active()
                .map(|g| tf("group.copy_name", &[("name", &g.name)]))
                .unwrap_or_default();
            let icon = self
                .groups
                .active()
                .map(|g| g.icon.clone())
                .unwrap_or_default();
            let _ = self.groups.duplicate_group(from, name, icon);
            return;
        }
        let data = self
            .groups
            .focused_tab()
            .map(|t| t.data.sibling())
            .unwrap_or_else(|| TabState::new(self.home.clone()));
        let name = self.next_group_name();
        let id = self.groups.add_group(name, "");
        let _ = self.groups.open_tab(
            Place {
                group: id,
                slot: Slot(0),
                index: 0,
            },
            data,
        );
    }

    /// Before tabs are copied, their states must be what the panes show.
    fn sync_states_for_copy(&mut self) {
        let ids: Vec<TabId> = self.live.keys().copied().collect();
        for id in ids {
            if let Some(pane) = self.live.remove(&id) {
                self.keep(id, &pane);
                self.live.insert(id, pane);
            }
        }
    }

    /// Moves all tabs of the first group into a new group; the first group starts over. This is
    /// "Group" (Ctrl+G).
    fn group_the_tabs(&mut self) {
        let Some(first) = self.groups.groups().first().map(|g| g.id) else {
            return;
        };
        if self.groups.active_id() != first {
            return;
        }
        let moves: Vec<(TabId, Slot, usize)> = self
            .groups
            .group(first)
            .map(|g| {
                g.panes
                    .iter()
                    .enumerate()
                    .flat_map(|(i, p)| {
                        p.tabs
                            .iter()
                            .enumerate()
                            .map(move |(n, t)| (t.id, Slot(i as u8), n))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if moves.is_empty() {
            return;
        }
        let (split, active, shown) = match self.groups.group(first) {
            Some(g) => (
                g.split,
                g.active,
                g.panes.iter().map(|p| p.active).collect::<Vec<_>>(),
            ),
            None => return,
        };
        let name = self.next_group_name();
        let target = self.groups.add_group(name, "");
        let _ = self.groups.set_split(target, split);
        for (tab, slot, index) in moves {
            let _ = self.groups.move_tab(
                tab,
                Place {
                    group: target,
                    slot,
                    index,
                },
            );
        }
        // The order and the shown tabs are those of the first group.
        for (slot, tab) in shown.into_iter().enumerate() {
            if let (Some(tab), Some(g)) = (tab, self.groups.group_mut(target))
                && let Some(p) = g.pane_mut(Slot(slot as u8))
            {
                p.active = Some(tab);
            }
        }
        let _ = self.groups.focus(target, active);
        let _ = self.groups.set_split(first, Split::One);
    }

    fn group_action(&mut self, id: WorkspaceId, action: GroupAction) {
        match action {
            GroupAction::Rename => {
                if let Some(g) = self.groups.group(id) {
                    self.dialog = Some(Dialog::Rename {
                        group: id,
                        name: g.name.clone(),
                        icon: g.icon.clone(),
                        color: g.color.clone(),
                        picker: None,
                    });
                }
            }
            GroupAction::Close => {
                if self.groups.groups().len() > 1 {
                    self.dialog = Some(Dialog::Close { group: id });
                }
            }
            GroupAction::Duplicate => {
                let _ = self.groups.activate_group(id);
                self.new_group(true);
            }
        }
    }

    // ---- commands ----

    /// Whether a command of the desk can be used now; `None` if it is not one of them.
    pub fn enabled(&self, command: &str) -> Option<bool> {
        let group = self.groups.active();
        let pane_tabs = group
            .and_then(|g| g.active_pane())
            .map_or(0, |p| p.tabs.len());
        Some(match command {
            "tab.new" | "tab.pin" | "app.closeTab" => self.groups.focused_tab().is_some(),
            "tab.reopen" => !self.closed.is_empty(),
            "app.nextTab" | "app.previousTab" => pane_tabs > 1,
            "app.closeAllTabs" => false,
            "group.group" => {
                self.groups.groups().first().map(|g| g.id) == Some(self.groups.active_id())
                    && self.groups.tab_count() > 0
            }
            "group.new" | "group.copy" | "group.rename" | "session.import" | "session.export" => {
                true
            }
            "group.close" => self.groups.groups().len() > 1,
            "split.one" | "split.two" | "split.four" | "split.toggle" => true,
            "pane.next" => group.is_some_and(|g| g.split != Split::One),
            _ => return None,
        })
    }

    pub fn checked(&self, command: &str) -> Option<bool> {
        let split = self.groups.active().map(|g| g.split)?;
        match command {
            "split.one" => Some(split == Split::One),
            "split.two" => Some(split == Split::Two),
            "split.four" => Some(split == Split::Four),
            "tab.pin" => Some(self.groups.focused_tab().is_some_and(|t| t.pinned)),
            _ => self.focused()?.1.checked(command),
        }
    }

    /// Whether the list of the focused pane has the keyboard.
    pub fn files_focus(&self) -> bool {
        self.focused().is_some_and(|(_, p)| p.focused())
    }

    pub fn summary(&self) -> Option<Summary> {
        self.focused().map(|(_, p)| p.summary())
    }

    /// The selected entries of the focused pane, as the list showed them.
    pub fn selected_targets(&self) -> Vec<crate::fileops::Target> {
        self.focused().map(|(_, p)| p.targets()).unwrap_or_default()
    }

    pub fn pane_enabled(&self, command: &str) -> Option<bool> {
        match self.focused() {
            Some((_, p)) => p.enabled(command),
            None => Some(false),
        }
    }

    /// Runs a command; `false` if it is not one of the desk or its panes.
    pub fn run(&mut self, command: &str, effects: &mut Vec<Effect>) -> bool {
        let active = self.groups.active_id();
        let slot = self.groups.active().map_or(Slot(0), |g| g.active);
        match command {
            "tab.new" => self.new_tab(active, slot),
            "tab.reopen" => self.reopen(),
            "tab.pin" => {
                if let Some(tab) = self.groups.focused_tab().map(|t| (t.id, t.pinned)) {
                    let _ = self.groups.set_pinned(tab.0, !tab.1);
                }
            }
            "app.closeTab" => {
                if let Some(id) = self.groups.focused_tab().map(|t| t.id) {
                    self.close_tab(id);
                }
            }
            "app.nextTab" => self.cycle_tab(1),
            "app.previousTab" => self.cycle_tab(-1),
            "app.closeAllTabs" => {}
            "group.group" => self.group_the_tabs(),
            "group.new" => self.new_group(self.options.copy_group_tabs),
            "group.copy" => self.new_group(true),
            "group.rename" => self.group_action(active, GroupAction::Rename),
            "group.close" => self.group_action(active, GroupAction::Close),
            "split.one" => {
                let _ = self.groups.set_split(active, Split::One);
            }
            "split.two" => {
                let _ = self.groups.set_split(active, Split::Two);
            }
            "split.four" => {
                let _ = self.groups.set_split(active, Split::Four);
            }
            "split.toggle" => {
                if let Some(g) = self.groups.active() {
                    let to = if g.split == Split::One {
                        g.last_split
                    } else {
                        Split::One
                    };
                    let _ = self.groups.set_split(active, to);
                }
            }
            "pane.next" => self.next_pane(),
            "session.import" => effects.push(Effect::ChooseFile {
                purpose: FilePurpose::ImportSession,
                start: self.home.clone(),
            }),
            "session.export" => effects.push(Effect::ChooseFile {
                purpose: FilePurpose::ExportSession,
                start: self
                    .home
                    .join(tablion_core::bundle::suggested_name(now_secs())),
            }),
            _ => return self.run_in_pane(command, effects),
        }
        self.clock.mark(Instant::now());
        true
    }

    fn run_in_pane(&mut self, command: &str, effects: &mut Vec<Effect>) -> bool {
        let Some((id, pane)) = self.focused_mut() else {
            return false;
        };
        if !pane.run(command) {
            return false;
        }
        for event in pane.take_events() {
            self.report(id, event, effects);
        }
        true
    }

    fn reopen(&mut self) {
        let Some(mut closed) = self.closed.pop() else {
            return;
        };
        // The group may be gone: then the tab goes where the user is.
        if self.groups.group(closed.place.group).is_none() {
            closed.place = Place {
                group: self.groups.active_id(),
                slot: self.groups.active().map_or(Slot(0), |g| g.active),
                index: usize::MAX,
            };
        }
        if let Ok(id) = self.groups.reopen(closed) {
            self.activated(id);
        }
    }

    fn cycle_tab(&mut self, step: isize) {
        let Some(pane) = self.groups.active().and_then(|g| g.active_pane()) else {
            return;
        };
        let Some(active) = pane.active.and_then(|a| pane.index_of(a)) else {
            return;
        };
        let n = pane.tabs.len() as isize;
        if n < 2 {
            return;
        }
        let next = (active as isize + step).rem_euclid(n) as usize;
        if let Some(id) = pane.tabs.get(next).map(|t| t.id) {
            let _ = self.groups.activate_tab(id);
            self.activated(id);
        }
    }

    fn next_pane(&mut self) {
        let Some(group) = self.groups.active() else {
            return;
        };
        let count = group.split.count();
        let next = Slot(((usize::from(group.active.0) + 1) % count) as u8);
        let id = group.id;
        let _ = self.groups.focus(id, next);
        if let Some(tab) = self.groups.focused_tab().map(|t| t.id) {
            self.activated(tab);
        }
    }

    // ---- import of the old session ----

    /// The entry of the open dialog "Properties" was read.
    pub fn properties_loaded(
        &mut self,
        path: &std::path::Path,
        result: Result<crate::properties::Loaded, String>,
    ) {
        if let Some(Dialog::Properties(d)) = &mut self.dialog {
            d.loaded(path, result);
        }
    }

    /// The dialog "Properties": the answer hands the changes to the engine and the desktop.
    fn properties_dialog(
        &mut self,
        ctx: &egui::Context,
        mut dialog: PropertiesDialog,
        effects: &mut Vec<Effect>,
    ) -> Option<PropertiesDialog> {
        if dialog.reload_due() {
            effects.push(Effect::ReadProperties(dialog.path().to_owned()));
        }
        match crate::properties::show(ctx, &mut self.icons, &mut dialog) {
            PropsAnswer::Pending => Some(dialog),
            PropsAnswer::Cancel => None,
            PropsAnswer::Apply { close } => {
                for change in dialog.changes() {
                    effects.push(match change {
                        Change::Mode { target, mode } => {
                            Effect::File(FileAction::SetMode { target, mode })
                        }
                        Change::Default { mime, id } => Effect::SetDefaultApp { mime, id },
                        Change::Rename { target, new_name } => {
                            Effect::File(FileAction::Rename { target, new_name })
                        }
                    });
                }
                if close {
                    None
                } else {
                    dialog.applied();
                    Some(dialog)
                }
            }
        }
    }

    /// The dialog of "Rename many": the answer starts one job for all files, or nothing.
    fn batch_dialog(
        &mut self,
        ctx: &egui::Context,
        mut dialog: BatchDialog,
        effects: &mut Vec<Effect>,
    ) -> Option<BatchDialog> {
        match crate::batch::show(ctx, &mut dialog) {
            Answer::Pending => Some(dialog),
            Answer::Cancel => None,
            Answer::Apply => {
                if let Some(action) = dialog.action() {
                    effects.push(Effect::File(action));
                }
                None
            }
        }
    }

    /// Waits for the open dialog "Properties" to hold its entry; the changes of `edit` as jobs.
    #[cfg(test)]
    pub fn properties_for_test(
        &mut self,
        edit: impl FnOnce(&mut PropertiesDialog),
    ) -> Option<Vec<Change>> {
        let Some(Dialog::Properties(d)) = &mut self.dialog else {
            return None;
        };
        edit(d);
        Some(d.changes())
    }

    /// Sets the rule in the open dialog of "Rename many" and gives the job it would start.
    #[cfg(test)]
    pub fn batch_for_test(&mut self, rule: &str, regex: bool) -> Option<Option<FileAction>> {
        let Some(Dialog::Batch(d)) = &mut self.dialog else {
            return None;
        };
        d.set_rule_for_test(rule, regex);
        Some(d.action())
    }

    /// Opens the dialog of the import and asks for the file to be read.
    /// Reads the session file the user chose (or the one of the old version) and asks which
    /// groups to take.
    pub fn import_from(&mut self, path: PathBuf, effects: &mut Vec<Effect>) {
        self.start_import(path, effects);
    }

    /// The old version's session file, the fallback when no file dialog is installed.
    pub fn legacy_path() -> PathBuf {
        legacy_session_path()
    }

    /// The whole session as the text of a bundle, as the panes show it now.
    pub fn export_text(&mut self) -> String {
        self.keep_live_states();
        tablion_core::bundle::write(&self.groups, now_secs())
    }

    fn start_import(&mut self, path: PathBuf, effects: &mut Vec<Effect>) {
        effects.push(Effect::ReadLegacy(path.clone()));
        self.dialog = Some(Dialog::Import(ImportDialog {
            path: path.display().to_string(),
            asked: path,
            state: ImportState::Reading,
            mode: Mode::Append,
            chosen: Vec::new(),
        }));
    }

    /// The answer of the background reader of the old session.
    pub fn legacy_loaded(&mut self, path: &std::path::Path, result: Result<Imported, String>) {
        let Some(Dialog::Import(d)) = &mut self.dialog else {
            return;
        };
        if d.asked != path {
            return;
        }
        d.state = match result {
            Ok(imported) => {
                d.chosen = imported.groups.iter().map(|g| g.default_selected).collect();
                ImportState::Ready(imported)
            }
            Err(e) => ImportState::Failed(e),
        };
    }

    /// Puts the chosen groups in; returns the message for the user.
    fn finish_import(&mut self, d: &ImportDialog) -> Option<String> {
        let ImportState::Ready(imported) = &d.state else {
            return None;
        };
        // Keep what the panes know, so that the groups that stay are as the user left them.
        self.sync_states_for_copy();
        let base = if d.mode == Mode::Append {
            self.groups.groups().len()
        } else {
            0
        };
        let (groups, tabs) =
            tablion_import::apply(&mut self.groups, imported, &d.chosen, d.mode, |n| {
                tf("group.name", &[("number", &(base + n).to_string())])
            });
        if groups == 0 {
            return None;
        }
        if d.mode == Mode::Replace {
            self.live.clear();
            self.marks.clear();
            self.closed.clear();
        }
        self.clock.mark(Instant::now());
        let mut text = tf(
            "import.done",
            &[("groups", &groups.to_string()), ("tabs", &tabs.to_string())],
        );
        if imported.skipped > 0 {
            text = format!(
                "{text} {}",
                tf(
                    "import.skipped",
                    &[("count", &imported.skipped.to_string())]
                )
            );
        }
        Some(text)
    }

    // ---- dialogs ----

    /// Draws the questions of the desk.
    pub fn overlay(&mut self, ctx: &egui::Context) -> Vec<Effect> {
        let mut effects = Vec::new();
        let Some(dialog) = self.dialog.take() else {
            return effects;
        };
        self.dialog = match dialog {
            Dialog::Rename {
                group,
                mut name,
                mut icon,
                mut color,
                mut picker,
            } => {
                let mut answer = None;
                let mut choose = false;
                let choosing = picker.is_some();
                let modal = kit_app::modal(ctx, "tablion_rename_group").show(ctx, |ui| {
                    ui.set_width(380.0);
                    if kit_app::dialog_header(ui, t("group.rename.title")) {
                        answer = Some(false);
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let hint = t("group.rename.choose_icon");
                        if kit_iconpicker::icon_button_in(ui, &icon, &color, hint).clicked() {
                            choose = true;
                        }
                        let field = egui::TextEdit::singleline(&mut name)
                            .vertical_align(egui::Align::Center);
                        let size = egui::vec2(ui.available_width(), kit_iconpicker::ICON_BUTTON);
                        let edit = ui.add_sized(size, field);
                        if !choosing && ui.memory(|m| m.focused().is_none()) {
                            edit.request_focus();
                        }
                    });
                    kit_app::action_bar(ui, |ui| {
                        // From right to left.
                        if ui.add(kit_app::push_button(t("dialog.cancel"))).clicked() {
                            answer = Some(false);
                        }
                        let enter = !choosing && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.add(kit_app::push_button(t("dialog.ok"))).clicked() || enter {
                            answer = Some(true);
                        }
                    });
                });
                if modal.should_close() {
                    answer = Some(false);
                }
                if choose {
                    let dialog = IconPicker::new(icon.clone())
                        .own_folder("tablion")
                        .with_color(color.clone())
                        .reset_label(t("group.rename.no_icon"));
                    picker = Some(Box::new(dialog));
                }
                if let Some(mut open) = picker.take() {
                    match open.show(ctx) {
                        Some(Outcome::Chosen(value)) => {
                            icon = value;
                            open.chosen_color().clone_into(&mut color);
                        }
                        Some(Outcome::Cancelled) => {}
                        None => picker = Some(open),
                    }
                }
                match answer {
                    Some(true) => {
                        if !name.trim().is_empty() {
                            let _ = self.groups.rename_group(group, name.trim(), icon);
                            let _ = self.groups.set_group_color(group, color);
                            self.clock.mark(Instant::now());
                        }
                        None
                    }
                    Some(false) => None,
                    None => Some(Dialog::Rename {
                        group,
                        name,
                        icon,
                        color,
                        picker,
                    }),
                }
            }
            Dialog::Import(mut d) => {
                let mut answer = None;
                let mut reread = false;
                let existing = self.groups.groups().len();
                let modal = kit_app::modal(ctx, "tablion_import").show(ctx, |ui| {
                    ui.set_width(420.0);
                    if kit_app::dialog_header(ui, t("import.title")) {
                        answer = Some(false);
                    }
                    ui.add_space(4.0);
                    ui.label(t("import.intro"));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut d.path)
                                .desired_width(ui.available_width() - 90.0),
                        );
                        let enter =
                            edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if ui.add(kit_app::push_button(t("import.reload"))).clicked() || enter {
                            reread = true;
                        }
                    });
                    ui.add_space(6.0);
                    match &d.state {
                        ImportState::Reading => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(t("import.reading"));
                            });
                        }
                        ImportState::Failed(e) => {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                tf("import.failed", &[("reason", e)]),
                            );
                        }
                        ImportState::Ready(imported) => {
                            let tabs: usize = imported.groups.iter().map(|g| g.tab_count()).sum();
                            ui.label(tf(
                                "import.found",
                                &[
                                    ("groups", &imported.groups.len().to_string()),
                                    ("tabs", &tabs.to_string()),
                                ],
                            ));
                            if imported.skipped > 0 {
                                ui.weak(tf(
                                    "import.skipped",
                                    &[("count", &imported.skipped.to_string())],
                                ));
                            }
                            ui.add_space(4.0);
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    for (i, g) in imported.groups.iter().enumerate() {
                                        let name = g
                                            .name
                                            .clone()
                                            .unwrap_or_else(|| t("group.default").to_owned());
                                        let label = tf(
                                            "import.group",
                                            &[
                                                ("name", &name),
                                                ("count", &g.tab_count().to_string()),
                                            ],
                                        );
                                        if let Some(on) = d.chosen.get_mut(i) {
                                            ui.add_enabled(
                                                g.tab_count() > 0,
                                                egui::Checkbox::new(on, label),
                                            );
                                        }
                                    }
                                });
                            ui.add_space(6.0);
                            ui.radio_value(&mut d.mode, Mode::Append, t("import.append"));
                            ui.radio_value(&mut d.mode, Mode::Replace, t("import.replace"));
                            if d.mode == Mode::Replace {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    tf(
                                        "import.replace_warning",
                                        &[("count", &existing.to_string())],
                                    ),
                                );
                            }
                        }
                    }
                    kit_app::action_bar(ui, |ui| {
                        // From right to left.
                        if ui.add(kit_app::push_button(t("dialog.cancel"))).clicked() {
                            answer = Some(false);
                        }
                        let ready =
                            matches!(d.state, ImportState::Ready(_)) && d.chosen.iter().any(|c| *c);
                        let start = kit_app::push_button(t("import.start"));
                        if ui.add_enabled(ready, start).clicked() {
                            answer = Some(true);
                        }
                    });
                });
                if modal.should_close() {
                    answer = Some(false);
                }
                if reread {
                    d.asked = PathBuf::from(d.path.trim());
                    d.state = ImportState::Reading;
                    effects.push(Effect::ReadLegacy(d.asked.clone()));
                }
                match answer {
                    Some(true) => match self.finish_import(&d) {
                        Some(text) => {
                            effects.push(Effect::Message(text));
                            None
                        }
                        None => Some(Dialog::Import(d)),
                    },
                    Some(false) => None,
                    None => Some(Dialog::Import(d)),
                }
            }
            Dialog::Properties(d) => self
                .properties_dialog(ctx, *d, &mut effects)
                .map(|d| Dialog::Properties(Box::new(d))),
            Dialog::Batch(d) => self
                .batch_dialog(ctx, *d, &mut effects)
                .map(|d| Dialog::Batch(Box::new(d))),
            Dialog::Close { group } => {
                let Some(g) = self.groups.group(group) else {
                    return effects;
                };
                let tabs: usize = g.panes.iter().map(|p| p.tabs.len()).sum();
                let ask = tf(
                    "group.close.ask",
                    &[("name", &g.name), ("count", &tabs.to_string())],
                );
                let mut answer = None;
                let modal = kit_app::modal(ctx, "tablion_close_group").show(ctx, |ui| {
                    ui.set_width(320.0);
                    if kit_app::dialog_header(ui, t("group.close.title")) {
                        answer = Some(false);
                    }
                    ui.add_space(6.0);
                    ui.label(ask);
                    kit_app::action_bar(ui, |ui| {
                        // From right to left.
                        if ui.add(kit_app::push_button(t("dialog.cancel"))).clicked() {
                            answer = Some(false);
                        }
                        let confirm = kit_app::push_button(t("group.close.confirm"));
                        if ui.add(confirm).clicked() {
                            answer = Some(true);
                        }
                    });
                });
                if modal.should_close() {
                    answer = Some(false);
                }
                match answer {
                    Some(true) => {
                        let _ = self.groups.remove_group(group);
                        self.clock.mark(Instant::now());
                        None
                    }
                    Some(false) => None,
                    None => Some(Dialog::Close { group }),
                }
            }
        };
        effects
    }

    /// Opens the import for a file of the test, and answers it with `result` as the reader would.
    #[cfg(test)]
    pub fn import_for_test(&mut self, path: &std::path::Path, result: Result<Imported, String>) {
        let mut effects = Vec::new();
        self.start_import(path.to_owned(), &mut effects);
        assert!(matches!(effects.as_slice(), [Effect::ReadLegacy(p)] if p == path));
        self.legacy_loaded(path, result);
    }

    /// Chooses what the dialog would offer and imports.
    #[cfg(test)]
    pub fn import_chosen_for_test(&mut self, mode: Mode, chosen: Vec<bool>) -> Option<String> {
        let Some(Dialog::Import(mut d)) = self.dialog.take() else {
            return None;
        };
        d.mode = mode;
        d.chosen = chosen;
        self.finish_import(&d)
    }

    #[cfg(test)]
    pub fn rows(&self) -> &[kit_fs::Row] {
        self.focused().map_or(&[], |(_, p)| p.rows())
    }

    #[cfg(test)]
    pub fn folder(&self) -> Option<&std::path::Path> {
        self.focused().map(|(_, p)| p.folder())
    }

    #[cfg(test)]
    pub fn live_count(&self) -> usize {
        self.live.len()
    }
}
