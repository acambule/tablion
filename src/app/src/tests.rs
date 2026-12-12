use std::time::{Duration, Instant};

use kit_app::egui;
use kit_app::{Application, KitApp, Paths, testing};
use kit_tasks::Spec;

use crate::application::Tablion;
use crate::identity::IDENTITY;

#[test]
fn the_texts_are_complete_and_drawable() {
    let problems = testing::catalog_problems(Tablion::default().catalogs());
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn the_application_starts_with_an_empty_window() {
    // Empty paths: tests neither read nor write the user's files.
    let mut app = KitApp::new(IDENTITY, Tablion::default(), Paths::default());
    let ctx = egui::Context::default();
    testing::frame(&mut app, &ctx);
    assert_eq!(app.message(), None);
}

/// Draws frames until the status bar shows a message or a second has passed.
fn message_after(app: &mut KitApp<Tablion>) -> Option<String> {
    let ctx = egui::Context::default();
    let end = Instant::now() + Duration::from_secs(1);
    while Instant::now() < end {
        testing::frame(app, &ctx);
        if let Some(message) = app.message() {
            return Some(message.to_owned());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

#[test]
fn a_failing_background_task_ends_as_a_message_and_nothing_else() {
    let mut app = KitApp::new(IDENTITY, Tablion::default(), Paths::default());
    app.application()
        .tasks
        .spawn(Spec::default(), |_| Err("disk full".into()));
    let message = message_after(&mut app).expect("the user is told");
    assert!(message.contains("disk full"), "{message}");
}

#[test]
fn a_panicking_background_task_does_not_end_the_program() {
    let mut app = KitApp::new(IDENTITY, Tablion::default(), Paths::default());
    app.application()
        .tasks
        .spawn(Spec::default(), |_| panic!("broken"));
    let message = message_after(&mut app).expect("the user is told");
    assert!(message.contains("broken"), "{message}");
    // The window goes on.
    testing::frame(&mut app, &egui::Context::default());
}

/// A folder of its own with a few files, removed afterwards.
struct Temp(std::path::PathBuf);

#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
impl Temp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tablion-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).expect("temp folder");
        std::fs::write(dir.join("a.txt"), "a").expect("file");
        std::fs::write(dir.join(".hidden"), "h").expect("file");
        Self(dir)
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn labels(app: &mut KitApp<Tablion>) -> Vec<String> {
    app.application()
        .pane_rows()
        .iter()
        .map(|r| r.label.clone())
        .collect()
}

/// Draws frames until the rows are as wanted (the folder is read in the background).
fn wait_for_rows(app: &mut KitApp<Tablion>, ctx: &egui::Context, wanted: &[&str]) {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        testing::frame(app, ctx);
        if labels(app) == wanted {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("rows {:?}, wanted {wanted:?}", labels(app));
}

#[test]
fn the_folder_of_the_command_line_is_shown_and_navigation_works() {
    let dir = Temp::new("nav");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);

    // Hidden files are off by default; the command shows them and hides them again.
    app.execute("view.hidden", &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", ".hidden", "a.txt"]);
    app.execute("view.hidden", &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);

    // Up shows the parent, back returns, forward goes there again.
    app.execute("nav.up", &ctx);
    testing::frame(&mut app, &ctx);
    assert_eq!(app.application().pane_folder(), dir.0.parent());
    app.execute("nav.back", &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    assert_eq!(app.application().pane_folder(), Some(dir.0.as_path()));
    app.execute("nav.forward", &ctx);
    testing::frame(&mut app, &ctx);
    assert_eq!(app.application().pane_folder(), dir.0.parent());
    assert_eq!(app.message(), None);
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
fn a_file_that_appears_or_goes_in_the_shown_folder_is_seen_without_a_refresh() {
    let dir = Temp::new("watch");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    // The watch is set once the folder is there; give the frames a moment, then change it.
    for _ in 0..5 {
        testing::frame(&mut app, &ctx);
    }
    std::fs::write(dir.0.join("new.txt"), "n").expect("file");
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt", "new.txt"]);
    std::fs::remove_file(dir.0.join("a.txt")).expect("remove");
    wait_for_rows(&mut app, &ctx, &["sub", "new.txt"]);
}

// ---- groups, tabs and split ----

use std::path::Path;

use tablion_core::Store;

fn desk(app: &mut KitApp<Tablion>) -> &mut crate::desk::Desk {
    app.application_mut()
        .desk_mut()
        .expect("the desk exists after a frame")
}

fn counts(app: &mut KitApp<Tablion>) -> (usize, usize) {
    let d = desk(app);
    (d.groups().groups().len(), d.groups().tab_count())
}

fn settle(app: &mut KitApp<Tablion>, ctx: &egui::Context) {
    for _ in 0..4 {
        testing::frame(app, ctx);
    }
}

fn started(dir: &Temp) -> (KitApp<Tablion>, egui::Context) {
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    (app, ctx)
}

#[test]
fn tabs_open_close_come_back_and_only_the_shown_one_is_live() {
    let dir = Temp::new("tabs");
    let (mut app, ctx) = started(&dir);
    // The first tab of a start, and the one of the command line, which is shown.
    assert_eq!(counts(&mut app), (1, 2));
    assert_eq!(desk(&mut app).live_count(), 1);
    app.execute("tab.new", &ctx);
    settle(&mut app, &ctx);
    assert_eq!(counts(&mut app), (1, 3));
    assert_eq!(
        desk(&mut app).live_count(),
        1,
        "hidden tabs hold no readers"
    );
    assert_eq!(app.application().pane_folder(), Some(dir.0.as_path()));

    app.execute("app.closeTab", &ctx);
    settle(&mut app, &ctx);
    assert_eq!(counts(&mut app), (1, 2));
    app.execute("tab.reopen", &ctx);
    settle(&mut app, &ctx);
    assert_eq!(counts(&mut app), (1, 3));
    assert!(!app.application_mut().enabled_for_test("tab.reopen"));
}

#[test]
fn a_pinned_tab_stays_and_navigation_opens_a_new_tab() {
    let dir = Temp::new("pin");
    let (mut app, ctx) = started(&dir);
    app.execute("tab.pin", &ctx);
    settle(&mut app, &ctx);
    let pinned_folder = dir.0.clone();
    app.execute("nav.up", &ctx);
    settle(&mut app, &ctx);
    assert_eq!(counts(&mut app), (1, 3));
    // The new tab shows the parent; the pinned one is where it was and is first.
    assert_eq!(app.application().pane_folder(), dir.0.parent());
    let d = desk(&mut app);
    let first = d
        .groups()
        .active()
        .and_then(|g| g.pane(kit_workspaces::Slot(0)))
        .map(|p| &p.tabs[0]);
    let first = first.expect("a tab");
    assert!(first.pinned);
    assert_eq!(first.data.folder, pinned_folder);
}

#[test]
fn a_split_makes_a_live_pane_for_each_shown_pane_and_gives_them_up_again() {
    let dir = Temp::new("split");
    let (mut app, ctx) = started(&dir);
    app.execute("split.four", &ctx);
    settle(&mut app, &ctx);
    assert_eq!(desk(&mut app).live_count(), 4);
    assert_eq!(counts(&mut app).1, 5, "empty panes got a tab each");
    app.execute("split.two", &ctx);
    settle(&mut app, &ctx);
    assert_eq!(desk(&mut app).live_count(), 2);
    app.execute("split.toggle", &ctx);
    settle(&mut app, &ctx);
    assert_eq!(desk(&mut app).live_count(), 1);
    app.execute("split.toggle", &ctx);
    settle(&mut app, &ctx);
    assert_eq!(desk(&mut app).live_count(), 2, "back to the last split");
}

#[test]
fn grouping_moves_the_tabs_to_a_new_group_and_starts_the_first_over() {
    let dir = Temp::new("group");
    let (mut app, ctx) = started(&dir);
    app.execute("group.group", &ctx);
    settle(&mut app, &ctx);
    assert_eq!(counts(&mut app), (2, 3));
    let d = desk(&mut app);
    let groups = d.groups().groups();
    assert_eq!(
        groups[1].panes[0].tabs.len(),
        2,
        "the tabs are in the new group"
    );
    assert_eq!(
        groups[0].panes[0].tabs.len(),
        1,
        "the first group has one tab again"
    );
    assert_eq!(d.groups().active_id(), groups[1].id);
    // The bar of groups is there now.
    assert!(d.view().geometry.group_bar.is_some());
    // And the first group cannot be grouped again while another is the shown one.
    assert_eq!(d.enabled("group.group"), Some(false));
}

#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it removes only a folder of its own in the temp folder"
)]
fn clean(path: &Path) {
    let _ = std::fs::remove_dir_all(path);
}

fn launch(data: &Path, argument: Option<std::path::PathBuf>) -> (KitApp<Tablion>, egui::Context) {
    let store = Store::new(data);
    let loaded = store.load(|| tablion_core::fresh("", std::path::PathBuf::from("/")));
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(argument, Some(loaded), Some(store)),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    (app, ctx)
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it reads only the file of its own in the temp folder"
)]
fn a_session_comes_back_after_the_program_was_killed() {
    let dir = Temp::new("session");
    let data = std::env::temp_dir().join(format!("tablion-{}-data", std::process::id()));
    clean(&data);
    let (mut app, ctx) = launch(&data, Some(dir.0.clone()));
    app.execute("tab.new", &ctx);
    app.execute("tab.pin", &ctx);
    app.execute("split.two", &ctx);
    app.execute("group.new", &ctx);
    app.execute("split.four", &ctx);
    settle(&mut app, &ctx);
    let before = desk(&mut app).groups().clone();

    // Wait for the state to be written: soon after the changes stop.
    let file = Store::new(&data).path().to_owned();
    let end = Instant::now() + Duration::from_secs(10);
    let mut last = String::new();
    while Instant::now() < end {
        testing::frame(&mut app, &ctx);
        if let Ok(text) = std::fs::read_to_string(&file)
            && text == before.to_json()
        {
            last = text;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!last.is_empty(), "the state was not written in time");
    // No exit(), no on_exit(): like kill -9.
    drop(app);

    let (mut again, _ctx) = launch(&data, None);
    let after = desk(&mut again).groups().clone();
    assert_eq!(after.groups().len(), before.groups().len());
    assert_eq!(after.tab_count(), before.tab_count());
    for (a, b) in after.groups().iter().zip(before.groups()) {
        assert_eq!((&a.name, a.split, a.active), (&b.name, b.split, b.active));
        for (pa, pb) in a.panes.iter().zip(&b.panes) {
            let folders = |p: &kit_workspaces::Pane<tablion_core::TabState>| {
                p.tabs
                    .iter()
                    .map(|t| (t.data.folder.clone(), t.pinned))
                    .collect::<Vec<_>>()
            };
            assert_eq!(folders(pa), folders(pb));
        }
    }
    clean(&data);
}

#[test]
fn the_old_session_is_imported_behind_or_instead_of_the_groups() {
    let dir = Temp::new("import");
    let file = dir.0.join("session.json");
    let text = serde_json::json!({
        "version": 1, "active_group_index": 1,
        "group0": { "pane": { "tabs": [{ "path": "/", "location": { "kind": "local" } }] }, "split_mode": "single" },
        "groups": [{ "title": "OLD", "split_mode": "2-split",
            "pane": { "tabs": [{ "path": dir.0.to_str().unwrap(), "pinned": true }] },
            "secondary_pane": { "tabs": [{ "path": "/tmp" }] } }]
    })
    .to_string();
    let imported = tablion_import::read(&text).unwrap();

    let (mut app, ctx) = started(&dir);
    let before = counts(&mut app);
    desk(&mut app).import_for_test(&file, Ok(imported.clone()));
    // The dialog is drawn with the groups in it.
    settle(&mut app, &ctx);
    // The placeholder group is not chosen by default; the one with tabs is.
    let message =
        desk(&mut app).import_chosen_for_test(tablion_import::Mode::Append, vec![false, true]);
    assert!(message.is_some());
    settle(&mut app, &ctx);
    assert_eq!(counts(&mut app), (before.0 + 1, before.1 + 2));
    let d = desk(&mut app);
    let old = d.groups().groups().last().unwrap();
    assert_eq!(
        (old.name.as_str(), old.split),
        ("OLD", kit_workspaces::Split::Two)
    );
    assert!(old.panes[0].tabs[0].pinned);
    assert_eq!(d.groups().active_id(), old.id);

    desk(&mut app).import_for_test(&file, Ok(imported));
    desk(&mut app).import_chosen_for_test(tablion_import::Mode::Replace, vec![false, true]);
    settle(&mut app, &ctx);
    assert_eq!(counts(&mut app), (1, 2));
    assert_eq!(app.application().pane_folder(), Some(dir.0.as_path()));
    assert_eq!(app.message(), None);
}

#[test]
fn a_file_that_is_not_a_session_is_reported_in_the_dialog_not_imported() {
    let dir = Temp::new("import-bad");
    let (mut app, ctx) = started(&dir);
    let before = counts(&mut app);
    desk(&mut app).import_for_test(
        &dir.0.join("a.txt"),
        tablion_import::read_file(&dir.0.join("a.txt")),
    );
    assert_eq!(
        desk(&mut app).import_chosen_for_test(tablion_import::Mode::Append, vec![]),
        None
    );
    settle(&mut app, &ctx);
    assert_eq!(counts(&mut app), before);
}

// ---- file operations ----

#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it looks only into a folder of its own in the temp folder"
)]
fn exists(dir: &Temp, name: &str) -> bool {
    dir.0.join(name).symlink_metadata().is_ok()
}

/// Draws frames until the condition holds.
fn until(
    app: &mut KitApp<Tablion>,
    ctx: &egui::Context,
    what: &str,
    done: impl Fn(&mut KitApp<Tablion>) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        testing::frame(app, ctx);
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("not reached: {what}");
}

#[test]
fn a_new_folder_is_made_and_its_name_is_asked_for_in_the_list() {
    let dir = Temp::new("newfolder");
    let (mut app, ctx) = started(&dir);
    app.execute("file.newFolder", &ctx);
    let name = kit_app::t("file.new_folder.name").to_owned();
    until(&mut app, &ctx, "the folder exists", |_| exists(&dir, &name));
    until(&mut app, &ctx, "the field is open", |a| {
        desk(a).is_renaming()
    });
    assert_eq!(app.message(), None);
    // A second one does not take the name of the first.
    app.execute("file.newFolder", &ctx);
    let second = format!("{name} (2)");
    until(&mut app, &ctx, "the second folder exists", |_| {
        exists(&dir, &second)
    });
}

#[test]
fn a_duplicate_keeps_both_and_an_empty_selection_does_nothing() {
    let dir = Temp::new("duplicate");
    let (mut app, ctx) = started(&dir);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    app.execute("file.duplicate", &ctx);
    for _ in 0..10 {
        testing::frame(&mut app, &ctx);
    }
    assert!(!exists(&dir, "a (2).txt"));
    desk(&mut app).select_for_test(&["a.txt"]);
    app.execute("file.duplicate", &ctx);
    until(&mut app, &ctx, "the copy exists", |_| {
        exists(&dir, "a (2).txt")
    });
    assert!(exists(&dir, "a.txt"));
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it looks only into a folder of its own in the temp folder"
)]
fn a_link_points_to_the_entry_and_keeps_both() {
    let dir = Temp::new("link");
    let (mut app, ctx) = started(&dir);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    desk(&mut app).select_for_test(&["a.txt"]);
    app.execute("file.link", &ctx);
    until(&mut app, &ctx, "the link exists", |_| {
        std::fs::read_dir(&dir.0)
            .map(|d| {
                d.flatten()
                    .any(|e| e.file_type().is_ok_and(|t| t.is_symlink()))
            })
            .unwrap_or(false)
    });
    assert!(exists(&dir, "a.txt"));
    // The report of the finished job may already be there; nothing went wrong.
    let done = kit_app::tf("job.done", &[("label", kit_app::t("job.link"))]);
    assert!(
        app.message().is_none_or(|m| m == done),
        "{:?}",
        app.message()
    );
}

#[test]
fn deleting_asks_first_and_only_the_answer_yes_deletes() {
    let dir = Temp::new("delete");
    let (mut app, ctx) = started(&dir);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);

    // Nothing selected: nothing to ask, nothing done (rule R5).
    app.execute("file.delete", &ctx);
    testing::frame(&mut app, &ctx);
    assert!(
        app.application_mut()
            .jobs_mut()
            .is_none_or(|j| !j.confirm_pending())
    );

    desk(&mut app).select_for_test(&["a.txt"]);
    app.execute("file.delete", &ctx);
    testing::frame(&mut app, &ctx);
    let jobs = app.application_mut().jobs_mut().expect("the engine exists");
    assert!(jobs.confirm_pending());
    assert!(exists(&dir, "a.txt"), "nothing happens before the answer");
    jobs.answer_confirm_for_test(false);
    for _ in 0..5 {
        testing::frame(&mut app, &ctx);
    }
    assert!(exists(&dir, "a.txt"));

    // In a temporary folder the trash command deletes for good, so it asks the same way.
    app.execute("file.trash", &ctx);
    testing::frame(&mut app, &ctx);
    let jobs = app.application_mut().jobs_mut().expect("the engine exists");
    assert!(jobs.confirm_pending());
    jobs.answer_confirm_for_test(true);
    until(&mut app, &ctx, "the file is gone", |_| {
        !exists(&dir, "a.txt")
    });
    assert!(exists(&dir, "sub"));
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it looks only into a folder of its own in the temp folder"
)]
fn a_rename_that_hits_a_taken_name_is_reported_and_changes_nothing() {
    use crate::fileops::{FileAction, Target};
    let dir = Temp::new("rename");
    let (mut app, ctx) = started(&dir);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    let target = Target {
        path: dir.0.join("a.txt"),
        ident: None,
        is_dir: false,
        name: String::new(),
    };
    app.application_mut().request_for_test(
        FileAction::Rename {
            target: target.clone(),
            new_name: "b.txt".into(),
        },
        &ctx,
    );
    until(&mut app, &ctx, "renamed", |_| exists(&dir, "b.txt"));
    assert!(!exists(&dir, "a.txt"));
    // The name "sub" is taken: the engine refuses and nothing is overwritten.
    let target = Target {
        path: dir.0.join("b.txt"),
        ident: None,
        is_dir: false,
        name: String::new(),
    };
    app.application_mut().request_for_test(
        FileAction::Rename {
            target,
            new_name: "sub".into(),
        },
        &ctx,
    );
    for _ in 0..30 {
        testing::frame(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(exists(&dir, "b.txt"));
    assert!(dir.0.join("sub").is_dir());
}

// ---- clipboard ----

use kit_clipboard::{Clipboard, FileList, Mode};

fn started_with_clipboard(dir: &Temp) -> (KitApp<Tablion>, egui::Context, Clipboard) {
    let clip = Clipboard::memory();
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None).with_clipboard(clip.clone()),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    (app, ctx, clip)
}

/// Shows the folder `sub` of the fixture in a tab of its own.
fn into_sub(app: &mut KitApp<Tablion>, ctx: &egui::Context, dir: &Temp) {
    desk(app).open_folder(dir.0.join("sub"));
    wait_for_rows(app, ctx, &[]);
}

#[test]
fn copied_files_are_pasted_and_the_originals_stay() {
    let dir = Temp::new("clip-copy");
    let (mut app, ctx, clip) = started_with_clipboard(&dir);
    desk(&mut app).select_for_test(&["a.txt"]);
    app.execute("file.copy", &ctx);
    testing::frame(&mut app, &ctx);
    assert_eq!(
        clip.own(),
        Some(FileList {
            mode: Mode::Copy,
            paths: vec![dir.0.join("a.txt")]
        })
    );
    into_sub(&mut app, &ctx, &dir);
    assert!(app.application().enabled_for_test("file.paste"));
    app.execute("file.paste", &ctx);
    until(&mut app, &ctx, "the copy is there", |_| {
        exists(&dir, "sub/a.txt")
    });
    assert!(exists(&dir, "a.txt"));
    assert!(
        clip.own().is_some(),
        "a copy stays in the clipboard for the next paste"
    );
}

#[test]
fn cut_files_are_moved_by_the_paste_and_the_clipboard_is_empty_afterwards() {
    let dir = Temp::new("clip-cut");
    let (mut app, ctx, clip) = started_with_clipboard(&dir);
    desk(&mut app).select_for_test(&["a.txt"]);
    app.execute("file.cut", &ctx);
    testing::frame(&mut app, &ctx);
    assert_eq!(clip.own().map(|l| l.mode), Some(Mode::Cut));
    // Nothing moves before the paste.
    assert!(exists(&dir, "a.txt"));
    into_sub(&mut app, &ctx, &dir);
    app.execute("file.paste", &ctx);
    until(&mut app, &ctx, "the file moved", |_| {
        exists(&dir, "sub/a.txt") && !exists(&dir, "a.txt")
    });
    until(&mut app, &ctx, "the clipboard is empty", |_| {
        clip.own().is_none()
    });
    assert!(!app.application().enabled_for_test("file.paste"));
}

#[test]
fn files_of_another_program_are_pasted_as_that_program_says() {
    let dir = Temp::new("clip-other");
    let (mut app, ctx, clip) = started_with_clipboard(&dir);
    // Dolphin, after "cut": a URI list and the mark of KDE.
    let uri = kit_clipboard::to_uri(&dir.0.join("a.txt"));
    clip.simulate_other_program(vec![
        ("text/uri-list".into(), format!("{uri}\r\n").into_bytes()),
        ("application/x-kde-cutselection".into(), b"1".to_vec()),
    ]);
    into_sub(&mut app, &ctx, &dir);
    assert!(app.application().enabled_for_test("file.paste"));
    app.execute("file.paste", &ctx);
    until(&mut app, &ctx, "the file moved", |_| {
        exists(&dir, "sub/a.txt") && !exists(&dir, "a.txt")
    });
}

#[test]
fn a_paste_without_files_says_so_and_changes_nothing() {
    let dir = Temp::new("clip-none");
    let (mut app, ctx, clip) = started_with_clipboard(&dir);
    // Plain text: there is nothing to paste, and the command says so by being off.
    clip.simulate_other_program(vec![("text/plain;charset=utf-8".into(), b"hello".to_vec())]);
    assert!(!app.application().enabled_for_test("file.paste"));
    // A list of addresses on the web looks like files, but holds none.
    clip.simulate_other_program(vec![(
        "text/uri-list".into(),
        b"https://example.org/x\r\n".to_vec(),
    )]);
    assert!(app.application().enabled_for_test("file.paste"));
    app.execute("file.paste", &ctx);
    until(&mut app, &ctx, "the user is told", |a| {
        a.message().is_some()
    });
    assert_eq!(app.message(), Some(kit_app::t("clip.nothing")));
    assert!(exists(&dir, "a.txt") && exists(&dir, "sub"));
}

#[test]
fn the_same_ctrl_v_seen_twice_pastes_once() {
    let dir = Temp::new("clip-twice");
    let (mut app, ctx, clip) = started_with_clipboard(&dir);
    desk(&mut app).select_for_test(&["a.txt"]);
    app.execute("file.copy", &ctx);
    into_sub(&mut app, &ctx, &dir);
    // The window system's paste and the keyboard of the clipboard both report the press.
    app.execute("file.paste", &ctx);
    clip.simulate_paste_key();
    for _ in 0..20 {
        testing::frame(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    until(&mut app, &ctx, "the copy is there", |_| {
        exists(&dir, "sub/a.txt")
    });
    let jobs = app.application_mut().jobs_mut().expect("the engine exists");
    assert!(
        !jobs.question_pending(),
        "a second paste would have run into the first copy"
    );
}

// ---- the trash as a place ----

/// A folder with a trash (`Trash/files`, `Trash/info`) holding two entries, and the place they
/// came from.
fn trash_fixture(name: &str) -> Temp {
    let dir = Temp::new(name);
    let trash = dir.0.join("Trash");
    write_trash_entry(&dir, "a.txt", "orig/a.txt");
    write_trash_entry(&dir, "b.txt", "orig/b.txt");
    let _ = trash;
    dir
}

#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
fn write_trash_entry(dir: &Temp, stored: &str, original: &str) {
    let trash = dir.0.join("Trash");
    std::fs::create_dir_all(trash.join("files")).expect("files");
    std::fs::create_dir_all(trash.join("info")).expect("info");
    std::fs::write(trash.join("files").join(stored), stored).expect("entry");
    std::fs::write(
        trash.join("info").join(format!("{stored}.trashinfo")),
        format!(
            "[Trash Info]\nPath={}\nDeletionDate=2026-12-06T10:00:00\n",
            dir.0.join(original).display()
        ),
    )
    .expect("info file");
}

fn in_trash(dir: &Temp) -> (KitApp<Tablion>, egui::Context) {
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(kit_fs::trash::location()), None, None)
            .with_trashes(vec![dir.0.join("Trash")]),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    (app, ctx)
}

#[test]
fn the_trash_shows_original_names_and_takes_away_what_cannot_be_done_there() {
    let dir = trash_fixture("trash-view");
    let (mut app, ctx) = in_trash(&dir);
    wait_for_rows(&mut app, &ctx, &["a.txt", "b.txt"]);
    let app_ref = app.application();
    for off in [
        "nav.up",
        "file.rename",
        "file.newFolder",
        "file.newFile",
        "file.paste",
        "file.duplicate",
        "file.link",
        "file.cut",
    ] {
        assert!(
            !app_ref.enabled_for_test(off),
            "{off} must be off in the trash"
        );
    }
    assert!(!app_ref.enabled_for_test("nav.trash"));
    // Nothing is selected: nothing to restore, but the trash can be emptied.
    assert!(!app_ref.enabled_for_test("file.restore"));
    assert!(app_ref.enabled_for_test("file.emptyTrash"));
    desk(&mut app).select_for_test(&["a.txt"]);
    testing::frame(&mut app, &ctx);
    assert!(app.application().enabled_for_test("file.restore"));
    assert!(app.application().enabled_for_test("file.copy"));
}

#[test]
fn restoring_puts_the_entry_back_where_it_came_from() {
    let dir = trash_fixture("trash-restore");
    let (mut app, ctx) = in_trash(&dir);
    wait_for_rows(&mut app, &ctx, &["a.txt", "b.txt"]);
    desk(&mut app).select_for_test(&["a.txt"]);
    app.execute("file.restore", &ctx);
    until(&mut app, &ctx, "the file is back", |_| {
        exists(&dir, "orig/a.txt")
    });
    // The entry left the trash, with its info file; the other one stays.
    until(&mut app, &ctx, "the list follows", |a| {
        labels(a) == ["b.txt"]
    });
    assert!(!exists(&dir, "Trash/files/a.txt") && !exists(&dir, "Trash/info/a.txt.trashinfo"));
    assert!(exists(&dir, "Trash/files/b.txt"));
}

#[test]
fn deleting_in_the_trash_is_for_good_and_asks_first() {
    let dir = trash_fixture("trash-purge");
    let (mut app, ctx) = in_trash(&dir);
    wait_for_rows(&mut app, &ctx, &["a.txt", "b.txt"]);
    desk(&mut app).select_for_test(&["b.txt"]);
    app.execute("file.trash", &ctx);
    testing::frame(&mut app, &ctx);
    let jobs = app.application_mut().jobs_mut().expect("the engine exists");
    assert!(jobs.confirm_pending());
    assert!(exists(&dir, "Trash/files/b.txt"));
    jobs.answer_confirm_for_test(false);
    for _ in 0..5 {
        testing::frame(&mut app, &ctx);
    }
    assert!(exists(&dir, "Trash/files/b.txt"));
    app.execute("file.delete", &ctx);
    testing::frame(&mut app, &ctx);
    let jobs = app.application_mut().jobs_mut().expect("the engine exists");
    jobs.answer_confirm_for_test(true);
    until(&mut app, &ctx, "purged", |_| {
        !exists(&dir, "Trash/files/b.txt")
    });
    assert!(!exists(&dir, "Trash/info/b.txt.trashinfo"));
    assert!(exists(&dir, "Trash/files/a.txt"));
}

#[test]
fn emptying_the_trash_asks_and_leaves_it_empty() {
    let dir = trash_fixture("trash-empty");
    let (mut app, ctx) = in_trash(&dir);
    wait_for_rows(&mut app, &ctx, &["a.txt", "b.txt"]);
    app.execute("file.emptyTrash", &ctx);
    testing::frame(&mut app, &ctx);
    let jobs = app.application_mut().jobs_mut().expect("the engine exists");
    assert!(jobs.confirm_pending());
    jobs.answer_confirm_for_test(true);
    until(&mut app, &ctx, "the trash is empty", |a| {
        labels(a).is_empty()
    });
    assert!(!exists(&dir, "Trash/files/a.txt") && !exists(&dir, "Trash/files/b.txt"));
    assert!(!app.application().enabled_for_test("file.emptyTrash"));
}

// ---- context menu ----

#[test]
fn the_context_menu_asks_for_programs_and_shows_what_comes_back() {
    use crate::openwith::AppChoice;
    use kit_xdg::mime::Database;
    use kit_xdg::{App, Catalog};
    let text = "[Desktop Entry]\nType=Application\nName=Editor\nExec=ed %F\nMimeType=text/plain;\n";
    let editor = App::parse("ed.desktop", std::path::Path::new("/ed.desktop"), text, &[])
        .expect("a valid entry");
    let open_with = crate::openwith::OpenWith::with_catalog(Catalog::from_parts(
        vec![editor],
        "",
        Database::default(),
    ));
    let dir = Temp::new("menu");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None).with_open_with(open_with),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);

    // Nothing selected: the menu is about the folder and has nothing to look up.
    app.application_mut().open_menu_for_test();
    assert_eq!(app.application_mut().menu_apps_for_test(), Some(vec![]));

    desk(&mut app).select_for_test(&["a.txt"]);
    app.application_mut().open_menu_for_test();
    assert_eq!(
        app.application_mut().menu_apps_for_test(),
        None,
        "looking up"
    );
    until(&mut app, &ctx, "the programs arrive", |app| {
        app.application_mut().menu_apps_for_test().is_some()
    });
    assert_eq!(
        app.application_mut().menu_apps_for_test(),
        Some(vec![AppChoice {
            id: "ed.desktop".into(),
            name: "Editor".into()
        }])
    );
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
fn the_menu_of_the_selection_follows_how_much_and_what_is_selected() {
    let dir = Temp::new("menu-selection");
    std::fs::write(dir.0.join("b.zip"), b"PK").expect("file");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt", "b.zip"]);

    desk(&mut app).select_for_test(&["a.txt"]);
    assert_eq!(
        desk(&mut app).menu_lines_for_test(),
        [
            "file.open",
            "OpenWith",
            "-",
            "file.duplicate",
            "file.copy",
            "file.cut",
            "Compress",
            "-",
            "file.rename",
            "file.trash",
            "-",
            "file.properties"
        ]
    );
    // A folder: no program to choose for it.
    desk(&mut app).select_for_test(&["sub"]);
    let lines = desk(&mut app).menu_lines_for_test();
    assert!(!lines.contains(&"OpenWith".to_owned()));
    assert_eq!(lines.last().map(String::as_str), Some("file.properties"));
    // Several: nothing to open, and no properties of them all.
    desk(&mut app).select_for_test(&["a.txt", "b.zip"]);
    assert_eq!(
        desk(&mut app).menu_lines_for_test(),
        [
            "file.duplicate",
            "file.copy",
            "file.cut",
            "Compress",
            "-",
            "file.rename",
            "file.trash"
        ]
    );
    // Archives only: they can be unpacked, and are not packed once more.
    desk(&mut app).select_for_test(&["b.zip"]);
    let lines = desk(&mut app).menu_lines_for_test();
    assert!(lines.contains(&"Extract".to_owned()));
    assert!(!lines.contains(&"Compress".to_owned()));
}

#[test]
fn open_enters_a_folder_and_open_in_tab_makes_a_tab() {
    let dir = Temp::new("open-cmd");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    // A file has no tab to open in.
    desk(&mut app).select_for_test(&["a.txt"]);
    assert!(!app.application_mut().enabled_for_test("file.openTab"));
    assert!(app.application_mut().enabled_for_test("file.copyPath"));
    desk(&mut app).select_for_test(&["sub"]);
    assert!(app.application_mut().enabled_for_test("file.openTab"));
    let tabs = counts(&mut app).1;
    app.execute("file.openTab", &ctx);
    testing::frame(&mut app, &ctx);
    assert_eq!(counts(&mut app).1, tabs + 1);
    assert_eq!(
        app.application().pane_folder(),
        Some(dir.0.join("sub").as_path())
    );
}

#[test]
fn open_on_one_folder_goes_into_it() {
    let dir = Temp::new("open-enter");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    desk(&mut app).select_for_test(&["sub"]);
    app.execute("file.open", &ctx);
    testing::frame(&mut app, &ctx);
    assert_eq!(
        app.application().pane_folder(),
        Some(dir.0.join("sub").as_path())
    );
}

// ---- drag and drop ----

fn dropped(dir: &Temp, name: &str, action: kit_dnd::Action) -> kit_dnd::Drop {
    kit_dnd::Drop {
        items: vec![kit_dnd::Item {
            path: dir.0.join(name),
            ident: None,
            is_dir: false,
        }],
        folder: dir.0.join("sub"),
        action,
    }
}

#[test]
fn a_drop_without_a_key_moves_on_the_same_device() {
    let dir = Temp::new("dnd-auto");
    let (mut app, ctx) = started(&dir);
    let drop = dropped(&dir, "a.txt", kit_dnd::Action::Auto);
    app.application_mut().drop_for_test(drop, &ctx);
    until(&mut app, &ctx, "the file is in sub", |_| {
        exists(&dir, "sub/a.txt")
    });
    assert!(!exists(&dir, "a.txt"), "moved, not copied");
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it reads only the folder of its own in the temp folder"
)]
fn a_drop_with_ctrl_copies_and_with_alt_links() {
    let dir = Temp::new("dnd-copy");
    let (mut app, ctx) = started(&dir);
    let drop = dropped(&dir, "a.txt", kit_dnd::Action::Copy);
    app.application_mut().drop_for_test(drop, &ctx);
    until(&mut app, &ctx, "the copy is in sub", |_| {
        exists(&dir, "sub/a.txt")
    });
    assert!(exists(&dir, "a.txt"));
    let drop = dropped(&dir, "a.txt", kit_dnd::Action::Link);
    app.application_mut().drop_for_test(drop, &ctx);
    until(&mut app, &ctx, "a link is in sub", |_| {
        std::fs::read_dir(dir.0.join("sub"))
            .map(|d| {
                d.flatten()
                    .any(|e| e.file_type().is_ok_and(|t| t.is_symlink()))
            })
            .unwrap_or(false)
    });
}

fn files_from_outside(dir: &Temp, name: &str) -> kit_clipboard::DropContent {
    kit_clipboard::DropContent::Files(FileList {
        mode: Mode::Copy,
        paths: vec![dir.0.join(name)],
    })
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
fn files_dropped_from_another_program_are_copied_or_moved_as_the_drag_says() {
    let dir = Temp::new("dnd-outside");
    let (mut app, ctx) = started(&dir);
    app.application_mut().drop_from_outside_for_test(
        files_from_outside(&dir, "a.txt"),
        kit_clipboard::DragAction::Copy,
        dir.0.join("sub"),
        &ctx,
    );
    until(&mut app, &ctx, "the copy is in sub", |_| {
        exists(&dir, "sub/a.txt")
    });
    assert!(exists(&dir, "a.txt"), "a copy leaves the original");
    std::fs::write(dir.0.join("b.txt"), "b").expect("file");
    app.application_mut().drop_from_outside_for_test(
        files_from_outside(&dir, "b.txt"),
        kit_clipboard::DragAction::Move,
        dir.0.join("sub"),
        &ctx,
    );
    until(&mut app, &ctx, "the file is in sub", |_| {
        exists(&dir, "sub/b.txt")
    });
    assert!(!exists(&dir, "b.txt"), "a move takes it away");
}

#[test]
fn a_drag_from_another_program_is_shown_until_it_leaves_or_drops() {
    let clip = Clipboard::memory();
    let dir = Temp::new("dnd-over");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None).with_clipboard(clip.clone()),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    assert!(!kit_dnd::is_active(&ctx));
    clip.simulate_event(kit_clipboard::Event::DragOver {
        x: 50.0,
        y: 50.0,
        action: kit_clipboard::DragAction::Copy,
    });
    testing::frame(&mut app, &ctx);
    assert!(kit_dnd::is_active(&ctx));
    clip.simulate_event(kit_clipboard::Event::DragLeave);
    testing::frame(&mut app, &ctx);
    assert!(!kit_dnd::is_active(&ctx));
}

#[test]
fn a_drag_that_leaves_the_window_goes_on_as_a_drag_of_the_files() {
    let dir = Temp::new("dnd-out");
    let (mut app, ctx, clip) = started_with_clipboard(&dir);
    app.application_mut().drag_out_for_test(kit_dnd::Payload {
        items: vec![kit_dnd::Item {
            path: dir.0.join("a.txt"),
            ident: None,
            is_dir: false,
        }],
    });
    let _ = &ctx;
    assert_eq!(
        clip.dragged(),
        Some(FileList {
            mode: Mode::Copy,
            paths: vec![dir.0.join("a.txt")]
        })
    );
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: the socket lives in a folder of its own in the temp folder"
)]
fn a_second_start_hands_its_folder_to_the_running_program() {
    let dir = Temp::new("instance");
    let socket = std::env::temp_dir().join(format!("tablion-{}-instance.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let app = Tablion::new(Some(dir.0.clone()), None, None);
    let Ok(kit_instance::Start::Primary(primary)) =
        kit_instance::start_at(&socket, &[], app.wake())
    else {
        panic!("the first start listens");
    };
    let mut app = KitApp::new(IDENTITY, app.with_instance(primary), Paths::default());
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    let tabs = counts(&mut app).1;

    // The second start: it hands over the folder and would end.
    let sub = dir.0.join("sub");
    let second = kit_instance::start_at(
        &socket,
        std::slice::from_ref(&sub),
        std::sync::Arc::new(|| {}),
    );
    assert!(matches!(second, Ok(kit_instance::Start::Forwarded)));

    let end = Instant::now() + Duration::from_secs(3);
    while counts(&mut app).1 == tabs && Instant::now() < end {
        testing::frame(&mut app, &ctx);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(counts(&mut app).1, tabs + 1);
    settle(&mut app, &ctx);
    assert_eq!(app.application().pane_folder(), Some(sub.as_path()));
}

#[test]
fn the_default_file_manager_command_is_in_the_file_menu_and_usable() {
    let dir = Temp::new("default-manager");
    let (app, _ctx) = started(&dir);
    assert!(app.application().enabled_for_test("app.defaultManager"));
    let mut menus = vec![kit_app::menu::Menu {
        id: "file",
        items: Vec::new(),
    }];
    app.application().menus(&mut menus);
    let in_file_menu = menus
        .iter()
        .filter(|m| m.id == "file")
        .flat_map(|m| m.items.iter())
        .any(|i| matches!(i, kit_app::menu::MenuItem::Command("app.defaultManager")));
    assert!(in_file_menu);
}

#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
#[test]
fn the_search_command_shows_the_hits_and_keeps_the_files_safe() {
    let dir = Temp::new("search");
    std::fs::write(dir.0.join("sub/a-deep.txt"), "x").expect("file");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    assert!(app.application_mut().enabled_for_test("nav.search"));
    app.execute("nav.search", &ctx);
    testing::frame(&mut app, &ctx);
    // `a.txt` and `a-deep.txt` fit; the hidden file does not carry an `a`.
    assert_eq!(desk(&mut app).search_for_test("a"), 2);
    for _ in 0..3 {
        testing::frame(&mut app, &ctx);
    }
    // The hits are shown: what the list holds cannot be deleted from here.
    assert!(!app.application_mut().enabled_for_test("file.trash"));
    assert!(!app.application_mut().enabled_for_test("file.delete"));
    assert!(dir.0.join("a.txt").exists());
    // Another place ends the search.
    app.execute("nav.up", &ctx);
    testing::frame(&mut app, &ctx);
    assert!(app.application_mut().enabled_for_test("file.newFolder"));
}

#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
#[test]
fn archive_functions_follow_the_selection() {
    let dir = Temp::new("archives");
    std::fs::write(dir.0.join("p.zip"), "z").expect("file");
    std::fs::create_dir_all(dir.0.join("d.zip")).expect("folder");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    wait_for_rows(&mut app, &ctx, &["d.zip", "sub", "a.txt", "p.zip"]);
    let enabled = |app: &mut KitApp<Tablion>, c: &str| app.application_mut().enabled_for_test(c);
    let all = tablion_core::tools::ARCHIVE;
    // Nothing selected: nothing to pack or unpack.
    assert!(all.iter().all(|c| !enabled(&mut app, c)));
    desk(&mut app).select_for_test(&["p.zip"]);
    assert!(all.iter().all(|c| enabled(&mut app, c)));
    // A text file can be packed, not unpacked; a folder is never an archive.
    desk(&mut app).select_for_test(&["a.txt"]);
    assert!(!enabled(&mut app, "archive.extractHere"));
    assert!(enabled(&mut app, "archive.compressZip"));
    desk(&mut app).select_for_test(&["d.zip"]);
    assert!(!enabled(&mut app, "archive.extractTo"));
    assert!(enabled(&mut app, "archive.compress"));
    // The hits of a search are not the folder: no program gets what hides behind them.
    desk(&mut app).select_for_test(&["p.zip"]);
    assert_eq!(desk(&mut app).search_for_test("zip"), 2);
    testing::frame(&mut app, &ctx);
    assert!(all.iter().all(|c| !enabled(&mut app, c)));
}

#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
#[test]
fn rename_many_asks_for_a_rule_and_renames_all_files_in_one_job() {
    let dir = Temp::new("batch");
    std::fs::write(dir.0.join("b.txt"), "b").expect("file");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt", "b.txt"]);
    // One file is renamed in its field; with several the dialog opens.
    desk(&mut app).select_for_test(&["a.txt", "b.txt"]);
    assert!(app.application_mut().enabled_for_test("file.rename"));
    app.execute("file.rename", &ctx);
    testing::frame(&mut app, &ctx);
    // Two files that would get one name are refused ...
    assert_eq!(desk(&mut app).batch_for_test("b{ext}", false), Some(None));
    // ... a good rule gives the job.
    let action = desk(&mut app)
        .batch_for_test("x_{0n}{ext}", false)
        .expect("the dialog is open")
        .expect("the rule is good");
    app.application_mut().request_for_test(action, &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "x_01.txt", "x_02.txt"]);
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it reads back a file in its own temp folder"
)]
fn properties_show_the_selected_entry_and_apply_name_and_permissions_as_jobs() {
    use std::os::unix::fs::PermissionsExt;

    use crate::fileops::FileAction;
    let dir = Temp::new("props");
    let mut app = KitApp::new(
        IDENTITY,
        Tablion::new(Some(dir.0.clone()), None, None),
        Paths::default(),
    );
    let ctx = egui::Context::default();
    settle(&mut app, &ctx);
    wait_for_rows(&mut app, &ctx, &["sub", "a.txt"]);
    // Nothing selected: the folder itself. Several entries: none.
    assert!(app.application_mut().enabled_for_test("file.properties"));
    desk(&mut app).select_for_test(&["sub", "a.txt"]);
    assert!(!app.application_mut().enabled_for_test("file.properties"));
    desk(&mut app).select_for_test(&["a.txt"]);
    assert!(app.application_mut().enabled_for_test("file.properties"));
    app.execute("file.properties", &ctx);
    // The entry is read on a task; the dialog holds it after a few frames.
    let end = Instant::now() + Duration::from_secs(5);
    let mut changes = None;
    while Instant::now() < end && changes.as_ref().is_none_or(Vec::is_empty) {
        testing::frame(&mut app, &ctx);
        changes =
            desk(&mut app).properties_for_test(|d| d.edit_for_test(Some("b.txt"), Some(0o600)));
        std::thread::sleep(Duration::from_millis(2));
    }
    let changes = changes.expect("the dialog is open");
    assert_eq!(changes.len(), 2, "{changes:?}");
    for change in changes {
        let action = match change {
            crate::properties::Change::Mode { target, mode } => {
                FileAction::SetMode { target, mode }
            }
            crate::properties::Change::Rename { target, new_name } => {
                FileAction::Rename { target, new_name }
            }
            other => panic!("unexpected {other:?}"),
        };
        app.application_mut().request_for_test(action, &ctx);
    }
    wait_for_rows(&mut app, &ctx, &["sub", "b.txt"]);
    let mode = std::fs::metadata(dir.0.join("b.txt"))
        .expect("renamed")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn the_settings_decide_where_a_middle_click_opens_and_what_a_new_group_holds() {
    let dir = Temp::new("options");
    let (mut app, ctx) = started(&dir);
    let shown = |app: &mut KitApp<Tablion>| desk(app).groups().focused_tab().map(|t| t.id);
    let first = shown(&mut app);
    let (_, start) = counts(&mut app);
    // By default the new tab stays behind.
    desk(&mut app).middle_click_for_test(dir.0.join("sub"));
    assert_eq!(counts(&mut app), (1, start + 1));
    assert_eq!(
        shown(&mut app),
        first,
        "the tab behind does not take the place"
    );
    // Set to the foreground, the new tab is shown.
    app.set_setting_for_test("middle_click_new_tab_behavior", "foreground");
    settle(&mut app, &ctx);
    desk(&mut app).middle_click_for_test(dir.0.join("sub"));
    assert_eq!(counts(&mut app), (1, start + 2));
    assert_ne!(shown(&mut app), first);
    // A new group holds one tab, or copies of all the tabs when the setting says so.
    let (mut other, ctx) = started(&dir);
    let (_, base) = counts(&mut other);
    desk(&mut other).middle_click_for_test(dir.0.join("sub"));
    other.execute("group.new", &ctx);
    assert_eq!(counts(&mut other), (2, base + 1 + 1));
    let (mut copying, ctx) = started(&dir);
    copying.set_setting_for_test("group_creation_behavior", "copy_tabs");
    settle(&mut copying, &ctx);
    desk(&mut copying).middle_click_for_test(dir.0.join("sub"));
    copying.execute("group.new", &ctx);
    assert_eq!(counts(&mut copying), (2, 2 * (base + 1)));
}

#[test]
fn an_exported_session_has_the_tabs_as_the_panes_show_them_and_reads_back() {
    let dir = Temp::new("export");
    let (mut app, ctx) = started(&dir);
    app.execute("tab.new", &ctx);
    settle(&mut app, &ctx);
    let (groups, tabs) = counts(&mut app);
    let text = desk(&mut app).export_text();
    let imported = tablion_import::read(&text).expect("a bundle of this version");
    assert_eq!(imported.groups.len(), groups);
    assert_eq!(
        imported.groups.iter().map(|g| g.tab_count()).sum::<usize>(),
        tabs
    );
    // The folder of the command line is among the tabs.
    let folders: Vec<_> = imported.groups[0].panes[0]
        .tabs
        .iter()
        .map(|t| t.state.folder.clone())
        .collect();
    assert!(folders.contains(&dir.0), "{folders:?}");
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it reads only from a folder of its own in the temp folder"
)]
fn what_the_user_sets_up_for_the_programs_is_used_at_once_and_kept_in_the_file() {
    use crate::programs::Change;
    use tablion_core::tools::{COMPRESS, ConfigStore};

    let dir = std::env::temp_dir().join(format!("tablion-{}-programs", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = ConfigStore::new(dir.join("tools.json"));
    let file = store.path().to_owned();
    let app = Tablion::default().with_tools(Default::default(), store, true);
    let mut app = KitApp::new(IDENTITY, app, Paths::default());
    let ctx = egui::Context::default();
    testing::frame(&mut app, &ctx);

    let added = Change::Add {
        name: "My Pack".into(),
        program: "my-pack".into(),
    };
    let command = Change::Command {
        provider: "my-pack".into(),
        function: COMPRESS.into(),
        words: Some(vec!["my-pack".into(), "{files}".into()]),
    };
    let choose = Change::Choose {
        function: COMPRESS.into(),
        provider: Some("my-pack".into()),
    };
    app.application_mut()
        .change_programs_for_test(vec![added, command, choose], &ctx);
    // Used at once: the function now has two providers, and the user's is the chosen one.
    let tools = app.application().tools_for_test();
    assert_eq!(tools.registry().offering(COMPRESS).count(), 2);
    assert_eq!(tools.registry().choice(COMPRESS), Some("my-pack"));
    // And written, on a task.
    let end = Instant::now() + Duration::from_secs(3);
    while !file.exists() && Instant::now() < end {
        testing::frame(&mut app, &ctx);
    }
    let text = std::fs::read_to_string(&file).expect("the setup is written");
    assert!(
        text.contains("my-pack") && text.contains("My Pack"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
fn the_sidebar_and_settings_of_the_old_version_are_taken_over_and_the_old_files_stay() {
    use tablion_core::{Kind, Target};

    let dir = std::env::temp_dir().join(format!("tablion-{}-legacy", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp folder");
    let navigator = r#"{"groups":[{"name":"Places","entries":[
        {"label":"Home","dynamic":"home","active":true},
        {"label":"W","source":"custom","path":"/mnt/w/W","active":true}]}]}"#;
    let settings = r#"{"application_double_click_behavior":"edit","remote_enabled":true}"#;
    std::fs::write(dir.join("navigator.json"), navigator).expect("file");
    std::fs::write(dir.join("editor_settings.json"), settings).expect("file");

    let mut app = KitApp::new(IDENTITY, Tablion::default(), Paths::default());
    app.application_mut().take_legacy_for_test(dir.clone());
    let message = message_after(&mut app).expect("the user is told");
    assert!(message.contains("1 "), "{message}");

    let places = app.application().places_for_test();
    let favorites = places
        .groups()
        .iter()
        .find(|g| g.kind == Kind::Favorites)
        .expect("favorites");
    assert!(
        favorites
            .entries
            .iter()
            .any(|e| matches!(&e.target, Some(Target::Path { path }) if path == std::path::Path::new("/mnt/w/W")))
    );
    // Only read: the files are as they were.
    assert_eq!(
        std::fs::read_to_string(dir.join("navigator.json")).expect("read"),
        navigator
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_about_dialog_is_drawn() {
    let mut app = KitApp::new(IDENTITY, Tablion::default(), Paths::default());
    let ctx = egui::Context::default();
    testing::frame(&mut app, &ctx);
    app.execute("app.about", &ctx);
    for _ in 0..3 {
        testing::frame(&mut app, &ctx);
    }
    assert_eq!(app.message(), None);
}
