//! Entry point: hands the application to the kit.

mod application;
mod desk;
mod fileops;
mod identity;
mod jobs;
mod openwith;
mod pane;
mod places;
mod places_icons;
mod search;
#[cfg(test)]
mod tests;

fn main() -> kit_app::eframe::Result {
    // Relative paths are made absolute here: the copy that is already running has another
    // working folder.
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/"));
    let folders: Vec<std::path::PathBuf> =
        kit_instance::paths_from_args(std::env::args_os().skip(1), &cwd)
            .iter()
            .map(|p| kit_instance::folder_of(p))
            .collect();
    let (loaded, store) = saved_state();
    let (places, dirs, places_store, may_save) = saved_places();
    let mut app = application::Tablion::new(None, loaded, store)
        .with_arguments(folders.clone())
        .with_places(places, dirs, places_store, may_save)
        .with_journal(kit_settings::state_dir().map(|d| d.join("journal")))
        .with_tools(&saved_tools());
    // One copy only: a later start hands its folders over and ends. If that does not work, a
    // second window is better than none.
    match kit_instance::start(identity::IDENTITY.id, &folders, app.wake()) {
        Ok(kit_instance::Start::Forwarded) => return Ok(()),
        Ok(kit_instance::Start::Primary(instance)) => app = app.with_instance(instance),
        Err(e) => eprintln!("single instance is off: {e}"),
    }
    kit_app::run(identity::IDENTITY, app)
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

/// The sidebar of the last session and the folders of the user, read before the window opens.
fn saved_places() -> (
    tablion_core::Places,
    tablion_core::UserDirs,
    Option<tablion_core::PlacesStore>,
    bool,
) {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/"));
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from);
    let dirs = tablion_core::UserDirs::read(&home, config.as_deref());
    let Some(data) = kit_settings::data_dir() else {
        return (tablion_core::Places::default(), dirs, None, false);
    };
    let store = tablion_core::PlacesStore::new(&data);
    let (places, may_save) = store.load();
    (places, dirs, Some(store), may_save)
}

/// What the user set up for the programs that do archives and the like. A file of a newer
/// version or a damaged one is not replaced (it is read as the defaults, and kept).
fn saved_tools() -> tablion_core::tools::Config {
    let Some(dir) = kit_settings::config_dir() else {
        return tablion_core::tools::Config::default();
    };
    tablion_core::tools::ConfigStore::new(dir.join("tools.json"))
        .load()
        .0
}
