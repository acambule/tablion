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
        Tablion::new(Some(dir.0.clone())),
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
        Tablion::new(Some(dir.0.clone())),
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
