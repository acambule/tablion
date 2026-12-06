//! Entry point: hands the application to the kit.

mod application;
mod desk;
mod fileops;
mod identity;
mod jobs;
mod openwith;
mod pane;
#[cfg(test)]
mod tests;

fn main() -> kit_app::eframe::Result {
    let argument = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let (loaded, store) = saved_state();
    kit_app::run(
        identity::IDENTITY,
        application::Tablion::new(argument, loaded, store)
            .with_journal(kit_settings::state_dir().map(|d| d.join("journal"))),
    )
}

/// The groups of the last session, read before the window opens: nothing waits for this yet.
fn saved_state() -> (Option<tablion_core::Loaded>, Option<tablion_core::Store>) {
    kit_settings::set_app_id(identity::IDENTITY.id);
    let Some(dir) = kit_settings::data_dir() else {
        return (None, None);
    };
    let store = tablion_core::Store::new(&dir);
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/"));
    // The texts are not there yet: the first group has no name, and the desk gives it one.
    let loaded = store.load(|| tablion_core::fresh("", home));
    (Some(loaded), Some(store))
}
