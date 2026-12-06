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
