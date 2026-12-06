use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use kit_app::egui::{self, Event, Key, Modifiers};
use kit_app::{
    Application, Catalogs, Context, FileChange, Identity, KitApp, Module, Paths, testing,
};

use crate::view::can_drop;
use crate::{Column, ExplorerModule, TableState};

#[derive(Default)]
struct Seen {
    opened: Vec<(PathBuf, bool)>,
    changes: Vec<FileChange>,
}

struct Host(Rc<RefCell<Seen>>);

impl Application for Host {
    fn catalogs(&self) -> Catalogs {
        Catalogs { en: "{}", de: "{}" }
    }

    fn modules(&self) -> Vec<Box<dyn Module>> {
        vec![Box::new(ExplorerModule::new())]
    }

    fn open_file(&mut self, path: &Path, preview: bool, _cx: &mut Context<'_>) -> bool {
        self.0.borrow_mut().opened.push((path.to_owned(), preview));
        true
    }

    fn file_changed(&mut self, change: &FileChange, _cx: &mut Context<'_>) {
        self.0.borrow_mut().changes.push(change.clone());
    }
}

const IDENTITY: Identity = Identity {
    id: "kit-fileview-test",
    name: "Explorer Test",
    version: "0",
};

/// A window with the explorer on a folder of its own, which is removed afterwards.
struct Window {
    app: KitApp<Host>,
    ctx: egui::Context,
    seen: Rc<RefCell<Seen>>,
    dir: PathBuf,
}

impl Window {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("kit-fileview-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("one.txt"), "1").unwrap();
        let seen = Rc::new(RefCell::new(Seen::default()));
        let mut app = KitApp::new(IDENTITY, Host(seen.clone()), Paths::default());
        // Tests must not fill the user's trash.
        app.set_setting_for_test("explorer.useTrash", false);
        app.open_folder(Some(dir.clone()));
        let mut window = Self {
            app,
            ctx: egui::Context::default(),
            seen,
            dir,
        };
        window.frames(2);
        window
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            testing::frame(&mut self.app, &self.ctx);
        }
    }

    fn command(&mut self, id: &str) {
        self.app.execute(id, &self.ctx);
        self.frames(2);
    }

    fn input(&mut self, event: Event) {
        testing::frame_with(&mut self.app, &self.ctx, vec![event]);
        self.frames(2);
    }

    fn press(&mut self, key: Key) {
        let event = |pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        self.input(event(true));
        // Without the release the next press would count as a repetition.
        self.input(event(false));
    }

    /// Focuses the tree and selects the entry at this place from the top.
    fn select(&mut self, index: usize) {
        self.command("explorer.focus");
        self.press(Key::Home);
        for _ in 0..index {
            self.press(Key::ArrowDown);
        }
    }

    fn name_it(&mut self, name: &str) {
        self.input(Event::Text(name.to_owned()));
        self.press(Key::Enter);
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_texts_are_complete_and_drawable() {
    let problems = testing::catalog_problems(Catalogs {
        en: crate::EN,
        de: crate::DE,
    });
    // The settings are English in their definition; only the German catalog translates them.
    let unexpected: Vec<_> = problems
        .iter()
        .filter(|p| !p.starts_with("\"setting."))
        .collect();
    assert!(unexpected.is_empty(), "{unexpected:?}");
}

#[test]
fn enter_opens_the_selected_file_through_the_application() {
    let mut w = Window::new();
    // Folders come first: sub, then one.txt.
    w.select(1);
    w.press(Key::Enter);
    assert_eq!(w.seen.borrow().opened, [(w.dir.join("one.txt"), false)]);
    w.press(Key::Space);
    assert_eq!(w.seen.borrow().opened[1], (w.dir.join("one.txt"), true));
}

#[test]
fn a_new_file_is_named_in_the_tree_and_opened() {
    let mut w = Window::new();
    w.command("explorer.newFile");
    w.name_it("two.txt");
    assert!(w.dir.join("two.txt").is_file());
    assert_eq!(w.seen.borrow().opened, [(w.dir.join("two.txt"), false)]);
}

#[test]
fn a_taken_name_keeps_the_input_line_open() {
    let mut w = Window::new();
    w.command("explorer.newFile");
    w.name_it("one.txt");
    assert!(w.seen.borrow().opened.is_empty());
    assert_eq!(std::fs::read_to_string(w.dir.join("one.txt")).unwrap(), "1");
    w.input(Event::Text("x".to_owned()));
    w.press(Key::Enter);
    assert!(w.dir.join("one.txtx").is_file());
}

#[test]
fn renaming_reports_the_change() {
    let mut w = Window::new();
    w.select(1);
    w.press(Key::F2);
    // The name without the extension is selected, so typing replaces it.
    w.name_it("renamed");
    assert!(w.dir.join("renamed.txt").is_file());
    assert_eq!(
        w.seen.borrow().changes,
        [FileChange::Renamed {
            from: w.dir.join("one.txt"),
            to: w.dir.join("renamed.txt"),
        }]
    );
}

#[test]
fn deleting_asks_first() {
    let mut w = Window::new();
    w.select(1);
    w.press(Key::Delete);
    assert!(
        w.dir.join("one.txt").exists(),
        "nothing happens before the answer"
    );
    w.press(Key::Escape);
    assert!(w.dir.join("one.txt").exists());
    w.select(1);
    w.press(Key::Delete);
    w.press(Key::Enter);
    assert!(!w.dir.join("one.txt").exists());
    assert_eq!(
        w.seen.borrow().changes,
        [FileChange::Removed(w.dir.join("one.txt"))]
    );
}

#[test]
fn without_a_folder_the_file_commands_do_nothing() {
    let mut w = Window::new();
    w.app.open_folder(None);
    w.frames(2);
    w.command("explorer.newFile");
    w.name_it("two.txt");
    assert!(!w.dir.join("two.txt").exists());
}

#[test]
fn dropping_is_only_possible_into_other_folders() {
    let (a, b) = (Path::new("/r/a"), Path::new("/r/b"));
    assert!(can_drop(a, b));
    assert!(!can_drop(a, a));
    assert!(!can_drop(a, &a.join("inner")));
    assert!(!can_drop(a, Path::new("/r")));
}

#[test]
fn the_trash_swaps_the_date_of_change_for_its_own_columns() {
    let mut table = TableState::default();
    assert!(table.offered(Column::Modified) && !table.offered(Column::Original));
    assert!(!table.offered(Column::Deleted));
    table.set_trash(true);
    assert!(table.is_trash());
    assert!(!table.offered(Column::Modified));
    assert!(table.offered(Column::Original) && table.offered(Column::Deleted));
    // What the user hid stays hidden in either kind of list.
    table.set_visible(Column::Deleted, false);
    table.set_trash(false);
    table.set_trash(true);
    assert!(!table.is_visible(Column::Deleted));
    assert!(Column::Original.trash_only() && !Column::Size.trash_only());
}

#[test]
fn a_deletion_date_reads_like_a_date_of_change() {
    crate::register_catalogs();
    let date = kit_fs::trash::DeletionDate::parse("2026-12-06T15:04:05").unwrap();
    let text = crate::deleted_text(&date);
    assert!(text.contains("2026") && text.contains("15:04"), "{text}");
}
