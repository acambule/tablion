//! The module: which folder is shown, the file operations, commands and the delete dialog.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use kit_app::egui;
use kit_app::menu::{Menu, MenuItem};
use kit_app::{Catalogs, CommandDef, Context, FileChange, Kind, Module, SettingDef, View, t, tf};
use kit_fileops::{
    FsError, can_trash, create, duplicate, move_entry, relative_to, remove, rename, reveal, trash,
};
use kit_fs::{DEFAULT_EXCLUDES, Excludes, FolderTree, Fs, clean_path};
use kit_icons::IconManager;
use serde_json::{Value, json};

use crate::text::error_text;
use crate::view::{Edit, EditKind, ViewState, Wish, new_parent};

const VIEW: &str = "explorer";

/// How often the disk is looked at for changes, in seconds.
const REFRESH: f64 = 1.0;

/// How many answers of the background readers one frame takes in.
const EVENTS_PER_FRAME: usize = 256;

const COMMANDS: &[CommandDef] = &[
    CommandDef::new("explorer.openFolder", "explorer"),
    CommandDef::new("explorer.closeFolder", "explorer"),
    CommandDef::new("explorer.focus", "explorer"),
    CommandDef::new("explorer.newFile", "explorer"),
    CommandDef::new("explorer.newFolder", "explorer"),
    CommandDef::new("explorer.rename", "explorer"),
    CommandDef::new("explorer.delete", "explorer"),
    CommandDef::new("explorer.duplicate", "explorer"),
    CommandDef::new("explorer.copyPath", "explorer"),
    CommandDef::new("explorer.copyRelativePath", "explorer"),
    CommandDef::new("explorer.reveal", "explorer"),
    CommandDef::new("explorer.refresh", "explorer"),
    CommandDef::new("explorer.collapseAll", "explorer"),
];

const KEYS: &str = r#"[
  { "key": "ctrl+shift+e",     "command": "explorer.focus" },
  { "key": "ctrl+n",           "command": "explorer.newFile",          "when": "explorerFocus" },
  { "key": "ctrl+shift+n",     "command": "explorer.newFolder",        "when": "explorerFocus" },
  { "key": "f2",               "command": "explorer.rename",           "when": "explorerFocus" },
  { "key": "delete",           "command": "explorer.delete",           "when": "explorerFocus" },
  { "key": "ctrl+d",           "command": "explorer.duplicate",        "when": "explorerFocus" },
  { "key": "shift+alt+c",      "command": "explorer.copyPath",         "when": "explorerFocus" },
  { "key": "ctrl+shift+alt+c", "command": "explorer.copyRelativePath", "when": "explorerFocus" },
  { "key": "shift+alt+r",      "command": "explorer.reveal",           "when": "explorerFocus" }
]"#;

/// The question before deleting.
struct Confirm {
    path: PathBuf,
    to_trash: bool,
}

pub struct ExplorerModule {
    pub(crate) tree: Option<FolderTree>,
    /// Reads the folders in the background; made with the first frame, when the window is known.
    fs: Option<Fs>,
    view: ViewState,
    icons: IconManager,
    confirm: Option<Confirm>,
    /// Expanded folders from the session, until a tree takes them over.
    pending_expanded: Vec<PathBuf>,
    last_refresh: f64,
    use_trash: bool,
    /// Text for the clipboard; it is handed over with the next frame.
    clipboard: Option<String>,
    /// The dialog for choosing a folder is to be opened.
    choose: bool,
    chosen: Option<mpsc::Receiver<Option<PathBuf>>>,
}

impl Default for ExplorerModule {
    fn default() -> Self {
        Self {
            tree: None,
            fs: None,
            view: ViewState::default(),
            icons: IconManager::new(),
            confirm: None,
            pending_expanded: Vec::new(),
            last_refresh: 0.0,
            use_trash: true,
            clipboard: None,
            choose: false,
            chosen: None,
        }
    }
}

impl ExplorerModule {
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps the tree in step with the folder and the settings.
    fn sync(&mut self, cx: &Context<'_>) {
        let excludes = Excludes::parse(
            cx.setting("explorer.exclude")
                .as_str()
                .unwrap_or(DEFAULT_EXCLUDES),
        );
        let compact = cx
            .setting("explorer.compactFolders")
            .as_bool()
            .unwrap_or(true);
        self.use_trash = cx.setting("explorer.useTrash").as_bool().unwrap_or(true);
        let wanted = cx.folder().map(clean_path);
        if self.tree.as_ref().map(FolderTree::root) != wanted.as_deref() {
            self.view.edit = None;
            self.confirm = None;
            if let Some(old) = &self.tree {
                self.pending_expanded = old.expanded_paths();
            }
            self.tree = wanted.map(|root| {
                let mut tree = FolderTree::new(root, excludes.clone(), compact);
                tree.restore_expanded(self.pending_expanded.clone());
                tree
            });
        }
        if let Some(tree) = self.tree.as_mut() {
            tree.configure(excludes, compact);
        }
    }

    /// Reads the tree again and shows `show`.
    fn changed(&mut self, show: Option<&Path>) {
        if let (Some(tree), Some(fs)) = (self.tree.as_mut(), self.fs.as_mut()) {
            tree.refresh(fs);
            if let Some(path) = show
                && tree.reveal(path)
            {
                self.view.scroll_to = Some(path.to_owned());
            }
        }
    }

    fn begin_new(&mut self, parent: PathBuf, as_dir: bool, cx: &mut Context<'_>) {
        let Some(tree) = self.tree.as_mut() else {
            return;
        };
        tree.expand(&parent);
        cx.show_view(VIEW);
        self.view.edit = Some(Edit::new(EditKind::New { parent, as_dir }, String::new()));
    }

    fn begin_rename(&mut self, path: PathBuf, cx: &mut Context<'_>) {
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        cx.show_view(VIEW);
        self.view.edit = Some(Edit::new(EditKind::Rename { path }, name));
    }

    fn commit_edit(&mut self, cx: &mut Context<'_>) {
        let Some(mut edit) = self.view.edit.take() else {
            return;
        };
        let result: Result<(), FsError> = match edit.kind.clone() {
            EditKind::New { parent, as_dir } => create(&parent, &edit.text, as_dir).map(|made| {
                self.changed(Some(&made.path));
                if made.is_dir {
                    self.view.request_focus = true;
                } else {
                    cx.open_file(made.path, false);
                }
            }),
            EditKind::Rename { path } => rename(&path, &edit.text).map(|new| {
                if let Some(new) = new {
                    self.moved(path, new, cx);
                }
                self.view.request_focus = true;
            }),
        };
        if let Err(e) = result {
            edit.fail(error_text(&e));
            self.view.edit = Some(edit);
        }
    }

    fn moved(&mut self, from: PathBuf, to: PathBuf, cx: &mut Context<'_>) {
        // Expanded folders below the entry stay expanded at the new place.
        if let Some(tree) = self.tree.as_mut() {
            let below: Vec<PathBuf> = tree
                .expanded_paths()
                .iter()
                .filter_map(|p| p.strip_prefix(&from).ok().map(|rest| to.join(rest)))
                .collect();
            tree.restore_expanded(below);
        }
        self.changed(Some(&to));
        cx.file_changed(FileChange::Renamed { from, to });
    }

    fn delete(&mut self, confirm: &Confirm, cx: &mut Context<'_>) {
        let result = if confirm.to_trash {
            trash(&confirm.path)
        } else {
            remove(&confirm.path)
        };
        let shown = confirm.path.display().to_string();
        match result {
            Ok(()) => {
                let key = if confirm.to_trash {
                    "explorer.trashed"
                } else {
                    "explorer.deleted"
                };
                cx.message(tf(key, &[("path", &shown)]));
                cx.file_changed(FileChange::Removed(confirm.path.clone()));
                self.changed(None);
                self.view.request_focus = true;
            }
            Err(e) => cx.message(error_text(&e)),
        }
    }

    fn copy(&mut self, text: String, cx: &mut Context<'_>) {
        cx.message(tf("explorer.copied", &[("text", &text)]));
        self.clipboard = Some(text);
    }

    fn carry_out(&mut self, wish: Wish, cx: &mut Context<'_>) {
        match wish {
            Wish::Open { path, preview } => cx.open_file(path, preview),
            Wish::ChooseFolder => self.choose = true,
            Wish::CloseFolder => cx.set_folder(None),
            Wish::Refresh => self.changed(None),
            Wish::CollapseAll => {
                if let Some(tree) = self.tree.as_mut() {
                    tree.collapse_all();
                }
            }
            Wish::New { parent, as_dir } => self.begin_new(parent, as_dir, cx),
            Wish::Rename(path) => self.begin_rename(path, cx),
            Wish::Delete(path) => {
                self.confirm = Some(Confirm {
                    path,
                    to_trash: self.use_trash && can_trash(),
                });
            }
            Wish::Duplicate(path) => match duplicate(&path, t("explorer.copy_word")) {
                Ok(copy) => {
                    self.changed(Some(&copy));
                    self.begin_rename(copy, cx);
                }
                Err(e) => cx.message(error_text(&e)),
            },
            Wish::CopyPath(path) => self.copy(path.display().to_string(), cx),
            Wish::CopyRelativePath(path) => {
                let base = self.tree.as_ref().map(|t| t.root().to_owned());
                self.copy(relative_to(&path, &base.unwrap_or_default()), cx);
            }
            Wish::Reveal(path) => {
                if let Err(e) = reveal(&path) {
                    cx.message(error_text(&e));
                }
            }
            Wish::Move { from, to } => {
                let Some(name) = from.file_name() else {
                    return;
                };
                let target = to.join(name);
                match move_entry(&from, &target) {
                    Ok(()) => self.moved(from, target, cx),
                    Err(e) => cx.message(error_text(&e)),
                }
            }
            Wish::EditCommit => self.commit_edit(cx),
            Wish::EditCancel => self.view.edit = None,
        }
    }

    /// The wish a command stands for, with the selected entry.
    fn wish_of(&self, command: &str) -> Option<Wish> {
        let tree = self.tree.as_ref()?;
        let selected = || tree.selected().map(Path::to_owned);
        let new = |as_dir| Wish::New {
            parent: new_parent(tree),
            as_dir,
        };
        Some(match command {
            "explorer.closeFolder" => Wish::CloseFolder,
            "explorer.newFile" => new(false),
            "explorer.newFolder" => new(true),
            "explorer.rename" => Wish::Rename(selected()?),
            "explorer.delete" => Wish::Delete(selected()?),
            "explorer.duplicate" => Wish::Duplicate(selected()?),
            "explorer.copyPath" => Wish::CopyPath(selected()?),
            "explorer.copyRelativePath" => Wish::CopyRelativePath(selected()?),
            "explorer.reveal" => Wish::Reveal(selected()?),
            "explorer.refresh" => Wish::Refresh,
            "explorer.collapseAll" => Wish::CollapseAll,
            _ => return None,
        })
    }

    /// Opens the dialog of the system for choosing a folder and takes its answer.
    fn folder_dialog(&mut self, ctx: &egui::Context, cx: &mut Context<'_>) {
        if std::mem::take(&mut self.choose) && self.chosen.is_none() {
            let (send, receive) = mpsc::channel();
            let start = cx.folder().map(Path::to_owned);
            let title = t("explorer.choose_title").to_owned();
            let ctx = ctx.clone();
            // The dialog blocks, so it gets a thread of its own.
            std::thread::spawn(move || {
                let mut dialog = rfd::FileDialog::new().set_title(title);
                if let Some(start) = start {
                    dialog = dialog.set_directory(start);
                }
                let _ = send.send(dialog.pick_folder());
                ctx.request_repaint();
            });
            self.chosen = Some(receive);
        }
        let Some(receive) = &self.chosen else {
            return;
        };
        match receive.try_recv() {
            Ok(folder) => {
                self.chosen = None;
                if let Some(folder) = folder {
                    cx.set_folder(Some(folder));
                    cx.show_view(VIEW);
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => self.chosen = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, cx: &mut Context<'_>) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        let name = confirm
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (question, action) = if confirm.to_trash {
            ("explorer.confirm_trash", "explorer.move_to_trash")
        } else {
            ("explorer.confirm_delete", "explorer.delete_for_good")
        };
        let mut yes = false;
        let mut no = false;
        let response = kit_app::modal(ctx, "kit_fileview_delete").show(ctx, |ui| {
            ui.set_width(420.0);
            no |= kit_app::dialog_header(ui, t(action));
            ui.label(tf(question, &[("name", &name)]));
            ui.weak(confirm.path.display().to_string());
            kit_app::action_bar(ui, |ui| {
                // From right to left.
                no |= ui.add(kit_app::push_button(t("explorer.cancel"))).clicked();
                yes = ui.add(kit_app::push_button(t(action))).clicked();
            });
        });
        yes |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        if yes {
            self.delete(&confirm, cx);
        } else if !no && !response.should_close() {
            self.confirm = Some(confirm);
        }
    }
}

impl Module for ExplorerModule {
    fn id(&self) -> &'static str {
        "explorer"
    }

    fn catalogs(&self) -> Catalogs {
        Catalogs {
            en: crate::EN,
            de: crate::DE,
        }
    }

    fn commands(&self) -> &'static [CommandDef] {
        COMMANDS
    }

    fn menus(&self, menus: &mut Vec<Menu>) {
        if let Some(file) = menus.iter_mut().find(|m| m.id == "file") {
            file.items.splice(
                0..0,
                [
                    MenuItem::Command("explorer.openFolder"),
                    MenuItem::Command("explorer.closeFolder"),
                    MenuItem::Separator,
                ],
            );
        }
        if let Some(view) = menus.iter_mut().find(|m| m.id == "view") {
            view.items
                .extend([MenuItem::Separator, MenuItem::Command("explorer.focus")]);
        }
    }

    fn keybindings(&self) -> Option<&'static str> {
        Some(KEYS)
    }

    fn settings(&self) -> Vec<SettingDef> {
        let d = |key, title, kind, default, description| SettingDef {
            key,
            title,
            kind,
            default,
            description,
            category: "Explorer",
        };
        vec![
            d(
                "explorer.exclude",
                "Hidden names",
                Kind::Text,
                DEFAULT_EXCLUDES.into(),
                "Names the explorer hides, separated by commas; \"*.tmp\" and \"Temp*\" work too.",
            ),
            d(
                "explorer.compactFolders",
                "Compact folders",
                Kind::Bool,
                true.into(),
                "Show a folder that only holds one folder together with it.",
            ),
            d(
                "explorer.useTrash",
                "Delete into the trash",
                Kind::Bool,
                true.into(),
                "Move deleted entries into the trash (needs the program \"gio\"), else delete them for good.",
            ),
        ]
    }

    fn views(&self) -> &'static [View] {
        &[View {
            id: VIEW,
            icon: "activity.explorer",
        }]
    }

    fn view_ui(&mut self, _view: &str, ui: &mut egui::Ui, cx: &mut Context<'_>) {
        self.sync(cx);
        let Some(fs) = self.fs.as_mut() else {
            return;
        };
        for wish in self.view.show(ui, self.tree.as_mut(), fs, &mut self.icons) {
            self.carry_out(wish, cx);
        }
    }

    fn key_context(&self) -> &'static [&'static str] {
        if self.view.focused {
            &["explorerFocus"]
        } else {
            &[]
        }
    }

    fn enabled(&self, command: &str) -> Option<bool> {
        match command {
            "explorer.openFolder" | "explorer.focus" => Some(true),
            _ if command.starts_with("explorer.") => Some(self.wish_of(command).is_some()),
            _ => None,
        }
    }

    fn run(&mut self, command: &str, cx: &mut Context<'_>) -> bool {
        if !command.starts_with("explorer.") {
            return false;
        }
        self.sync(cx);
        match command {
            "explorer.openFolder" => self.choose = true,
            "explorer.focus" => {
                cx.show_view(VIEW);
                self.view.request_focus = true;
            }
            _ => {
                if let Some(wish) = self.wish_of(command) {
                    self.carry_out(wish, cx);
                }
            }
        }
        true
    }

    fn tick(&mut self, ctx: &egui::Context, _panels: &[kit_app::PanelId], cx: &mut Context<'_>) {
        self.sync(cx);
        // Set again by the view if it is drawn with the focus.
        self.view.focused = false;
        let fs = self.fs.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Fs::new(std::sync::Arc::new(move || ctx.request_repaint()))
        });
        // Answers are taken in even without a folder, so that old ones do not pile up.
        let events = fs.poll(EVENTS_PER_FRAME);
        let Some(tree) = self.tree.as_mut() else {
            return;
        };
        tree.handle(fs, events);
        // Folders that are watched tell when they change. Only for the others the sidebar looks
        // again every second.
        if tree.all_watched(fs) {
            return;
        }
        let now = ctx.input(|i| i.time);
        // Not while the last reading is still under way: on a slow drive it would never end.
        if now - self.last_refresh >= REFRESH && !tree.busy() {
            self.last_refresh = now;
            tree.refresh(fs);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(REFRESH));
    }

    fn overlay(&mut self, ctx: &egui::Context, cx: &mut Context<'_>) {
        if let Some(text) = self.clipboard.take() {
            ctx.copy_text(text);
        }
        self.folder_dialog(ctx, cx);
        self.confirm_dialog(ctx, cx);
    }

    /// While the question about deleting is open, no shortcut works.
    fn captures_keyboard(&self) -> Option<&'static [&'static str]> {
        self.confirm.is_some().then_some(&[])
    }

    fn file_changed(&mut self, _change: &FileChange, _cx: &mut Context<'_>) {
        self.changed(None);
    }

    fn save_state(&self) -> Option<Value> {
        let expanded = self
            .tree
            .as_ref()
            .map_or_else(|| self.pending_expanded.clone(), FolderTree::expanded_paths);
        Some(json!({ "expanded": expanded }))
    }

    fn restore_state(&mut self, state: &Value) {
        if let Some(list) = state.get("expanded").and_then(Value::as_array) {
            self.pending_expanded = list
                .iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect();
        }
    }
}
