use serde_json::json;
use tablion_core::{Kind, Target};

use crate::setup::*;

fn navigator() -> String {
    json!({"groups": [
        {"name": "Places", "active": true, "expanded": true, "entries": [
            {"label": "Persönlicher Ordner", "active": true, "dynamic": "home"},
            {"label": "Papierkorb", "active": false, "dynamic": "trash"},
            {"label": "Meine Arbeit", "active": true, "dynamic": "documents"},
            {"label": "WORKSPACE", "active": true, "source": "custom", "path": "/mnt/w/WORKSPACE"},
            {"label": "Büro 2", "active": false, "source": "custom", "path": "/mnt/w/BUERO"},
            {"label": "Nirgends", "active": true, "dynamic": "mystery"}
        ]},
        {"name": "Cloud", "active": true, "expanded": true, "entries": [
            {"label": "Dropbox", "source": "custom", "path": "/home/u/Dropbox", "icon": "/x.svg"},
            {"label": "WORKSPACE", "source": "custom", "path": "/mnt/w/WORKSPACE"},
            {"label": "Server", "source": "remote", "remote_id": "r1"}
        ]},
        {"name": "Drives", "active": false, "expanded": false, "dynamic": "system-drives"}
    ]})
    .to_string()
}

#[test]
fn the_old_sidebar_keeps_its_places_and_its_cloud_folders_become_remote_ones() {
    let (places, folders, left_out) = places_from_navigator(&navigator()).unwrap();
    assert_eq!((folders, left_out), ((2, 1), 2));
    let group = |kind| places.groups().iter().find(|g| g.kind == kind).unwrap();

    let system = group(Kind::Places);
    assert_eq!(system.entries[0].target, Some(Target::Home));
    assert_eq!(
        system.entries[0].label, None,
        "the old default name is not kept"
    );
    assert_eq!(system.entries[1].target, Some(Target::Trash));
    assert!(system.entries[1].hidden);
    assert_eq!(system.entries[2].label.as_deref(), Some("Meine Arbeit"));

    let favorites = group(Kind::Favorites);
    let paths = |g: &tablion_core::Group| -> Vec<String> {
        g.entries
            .iter()
            .map(|e| match &e.target {
                Some(Target::Path { path }) => path.to_str().unwrap().to_owned(),
                _ => "—".to_owned(),
            })
            .collect()
    };
    assert_eq!(paths(favorites), ["/mnt/w/WORKSPACE", "/mnt/w/BUERO"]);
    // A folder that is in both is a favorite only.
    assert_eq!(paths(group(Kind::Remote)), ["/home/u/Dropbox"]);
    assert_eq!(
        favorites.entries[0].label, None,
        "the name is the folder's own"
    );
    assert!(favorites.entries[1].hidden);
    assert_eq!(favorites.entries[1].label.as_deref(), Some("Büro 2"));

    let drives = group(Kind::Drives);
    assert!(drives.hidden && !drives.expanded);
}

#[test]
fn a_file_that_is_not_a_sidebar_is_refused() {
    assert!(places_from_navigator("[]").is_err());
    assert!(places_from_navigator("nope").is_err());
}

#[test]
fn the_old_settings_keep_their_names_and_only_valid_values_come_across() {
    let text = json!({
        "tablion_editor": " kate -n ",
        "application_double_click_behavior": "edit",
        "show_group_tab_close_icons": true,
        "show_file_tab_close_icons": false,
        "language_preference": "system",
        "group_creation_behavior": "nonsense",
        "middle_click_new_tab_behavior": "Foreground",
        "show_hidden_files": true,
        "visible_file_tree_columns": [0, 1],
        "remote_enabled": false,
        "settings_dialog_width": 900
    })
    .to_string();
    let (settings, left_out) = settings_from_editor(&text).unwrap();
    let get = |key: &str| {
        settings
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(get("tablion_editor"), Some(json!("kate -n")));
    assert_eq!(
        get("application_double_click_behavior"),
        Some(json!("edit"))
    );
    assert_eq!(get("show_group_tab_close_icons"), Some(json!(true)));
    assert_eq!(get("show_file_tab_close_icons"), Some(json!(false)));
    assert_eq!(
        get("middle_click_new_tab_behavior"),
        Some(json!("foreground"))
    );
    assert_eq!(get("window.language"), Some(json!("auto")));
    assert_eq!(get("group_creation_behavior"), None);
    assert_eq!(left_out, 4);
    assert!(settings_from_editor("[1]").is_err());
}

#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
fn the_files_are_read_from_a_folder_and_a_missing_file_is_skipped() {
    let dir = std::env::temp_dir().join(format!("tablion-import-setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let empty = read_dir(&dir).unwrap();
    assert!(empty.places.is_none() && empty.settings.is_none());
    std::fs::write(dir.join("navigator.json"), navigator()).unwrap();
    let setup = read_dir(&dir).unwrap();
    assert!(setup.places.is_some() && setup.settings.is_none());
    assert_eq!((setup.favorites, setup.remote), (2, 1));
    std::fs::write(dir.join("editor_settings.json"), "{broken").unwrap();
    assert!(
        read_dir(&dir)
            .unwrap_err()
            .starts_with("editor_settings.json")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
