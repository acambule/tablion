//! Starting the application.

use eframe::egui;

use crate::diagnostics;
use crate::frame::{KitApp, Paths};
use crate::session::{DEFAULT_SIZE, MIN_SIZE};
use crate::{Application, Identity};

/// Opens the window and runs the application until it is closed.
pub fn run<A: Application + 'static>(identity: Identity, app: A) -> eframe::Result {
    // Kept until the window is closed: it flushes the log file.
    let _diagnostics = diagnostics::init(identity);
    let app = KitApp::new(identity, app, Paths::user());
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(identity.name)
        .with_app_id(identity.id)
        .with_decorations(!app.custom_title_bar())
        .with_inner_size([DEFAULT_SIZE.0, DEFAULT_SIZE.1])
        .with_min_inner_size([MIN_SIZE.0, MIN_SIZE.1]);
    if let Some(g) = app.start_geometry() {
        viewport = viewport
            .with_inner_size([g.width, g.height])
            .with_maximized(g.maximized);
        if let (Some(x), Some(y)) = (g.x, g.y) {
            viewport = viewport.with_position([x, y]);
        }
    }
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    app.application().configure(&mut options);
    eframe::run_native(
        identity.name,
        options,
        Box::new(move |cc| {
            let mut app = app;
            crate::fonts::install(&cc.egui_ctx);
            app.application_mut().start(cc);
            Ok(Box::new(app))
        }),
    )
}
