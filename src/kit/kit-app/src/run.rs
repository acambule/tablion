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
    kit_settings::set_app_id(identity.id);
    adopt_old_session();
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
            app.fonts.start(&cc.egui_ctx);
            app.application_mut().start(cc);
            Ok(Box::new(app))
        }),
    )
}

/// Sessions used to be kept in the data folder; what is there moves to the state folder.
fn adopt_old_session() {
    let (Some(data), Some(state)) = (kit_settings::data_dir(), kit_settings::state_dir()) else {
        return;
    };
    if let Err(e) = kit_session::move_missing(&data, &state, &["session.json", "workspaces"]) {
        tracing::warn!("old session not moved: {e}");
    }
}
