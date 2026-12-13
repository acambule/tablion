use std::path::PathBuf;

use crate::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tablion-places-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn favorites(p: &Places) -> Vec<&Entry> {
    p.groups()
        .iter()
        .find(|g| g.kind == Kind::Favorites)
        .unwrap()
        .entries
        .iter()
        .collect()
}

fn path(p: &str) -> Target {
    Target::Path {
        path: PathBuf::from(p),
    }
}

#[test]
fn the_user_dirs_file_is_read_and_missing_names_fall_back() {
    let home = PathBuf::from("/home/x");
    let dirs = UserDirs::parse(
        &home,
        "# comment\nXDG_DOCUMENTS_DIR=\"$HOME/Dokumente\"\nXDG_MUSIC_DIR=\"/data/music\"\nXDG_VIDEOS_DIR=\"$HOMEX\"\nnonsense\n",
    );
    assert_eq!(dirs.path(&Target::Documents), Some(home.join("Dokumente")));
    assert_eq!(
        dirs.path(&Target::Music),
        Some(PathBuf::from("/data/music"))
    );
    assert_eq!(dirs.path(&Target::Videos), Some(home.join("Videos")));
    assert_eq!(dirs.path(&Target::Home), Some(home));
    assert_eq!(dirs.path(&Target::Trash), None);
}

#[test]
fn a_first_start_has_the_places_and_hides_media_folders() {
    let p = Places::default();
    let kinds: Vec<Kind> = p.groups().iter().map(|g| g.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Places, Kind::Favorites, Kind::Remote, Kind::Drives]
    );
    let places = &p.groups()[0].entries;
    assert!(places.iter().any(|e| e.target == Some(Target::Trash)));
    assert!(
        places
            .iter()
            .any(|e| e.target == Some(Target::Music) && e.hidden)
    );
    let ids: std::collections::HashSet<u64> = p
        .groups()
        .iter()
        .flat_map(|g| std::iter::once(g.id).chain(g.entries.iter().map(|e| e.id)))
        .collect();
    assert!(!ids.contains(&0));
}

#[test]
fn favorites_are_added_once_renamed_and_removed() {
    let mut p = Places::default();
    assert!(p.add_folder(Kind::Favorites, PathBuf::from("/data/a"), None));
    assert!(!p.add_folder(Kind::Favorites, PathBuf::from("/data/a"), None));
    assert!(p.add_folder(Kind::Favorites, PathBuf::from("/data/b"), Some(0)));
    let order: Vec<_> = favorites(&p).iter().map(|e| e.target.clone()).collect();
    assert_eq!(order, [Some(path("/data/b")), Some(path("/data/a"))]);

    let id = favorites(&p)[1].id;
    p.rename(id, "  Work ");
    p.set_icon(id, Some("place.documents"));
    let e = p.find(id).unwrap();
    assert_eq!(e.label.as_deref(), Some("Work"));
    assert_eq!(e.icon_name(), "place.documents");
    p.rename(id, "");
    p.set_icon(id, None);
    let e = p.find(id).unwrap();
    assert_eq!((e.label.clone(), e.icon_name()), (None, "tree.folder"));

    assert!(p.remove(id));
    assert_eq!(favorites(&p).len(), 1);
}

#[test]
fn a_system_place_can_be_hidden_but_not_removed() {
    let mut p = Places::default();
    let id = p.groups()[0].entries[0].id;
    assert!(!p.remove(id));
    p.set_hidden(id, true);
    assert!(p.has_hidden());
    p.show_all();
    assert!(!p.groups()[0].entries.iter().any(|e| e.hidden));
}

#[test]
fn entries_move_within_and_between_groups_but_system_places_stay() {
    let mut p = Places::default();
    p.add_folder(Kind::Favorites, PathBuf::from("/a"), None);
    p.add_folder(Kind::Favorites, PathBuf::from("/b"), None);
    let b = favorites(&p)[1].id;
    assert!(p.move_entry(b, Kind::Favorites, 0));
    assert_eq!(favorites(&p)[0].id, b);

    let home = p.groups()[0].entries[0].id;
    assert!(
        !p.move_entry(home, Kind::Favorites, 0),
        "a system place is not a favorite"
    );
    assert!(p.move_entry(home, Kind::Places, 3));
    assert_eq!(p.groups()[0].entries[3].id, home);

    assert!(
        p.move_entry(b, Kind::Places, 0),
        "a favorite may live among the places"
    );
    assert_eq!(p.groups()[0].entries[0].id, b);
    assert!(!p.move_entry(b, Kind::Drives, 0));
}

#[test]
fn the_sidebar_survives_a_round_trip_without_the_drives() {
    let mut p = Places::default();
    p.add_folder(Kind::Favorites, PathBuf::from("/data/a"), None);
    p.add_separator(Kind::Favorites);
    p.set_drives(vec![
        (path("/"), "place.drive"),
        (path("/mnt/x"), "place.usb"),
    ]);
    p.toggle_group(Kind::Places);
    let json = p.to_json();
    assert!(
        !json.contains("/mnt/x"),
        "drives nobody changed are not saved"
    );
    let back = Places::from_json(&json).unwrap();
    assert!(!back.groups()[0].expanded);
    assert_eq!(favorites(&back).len(), 2);
    assert!(favorites(&back)[1].is_separator());
    assert!(back.groups()[3].entries.is_empty());
}

#[test]
fn the_drives_keep_the_names_the_user_gave() {
    let mut p = Places::default();
    p.set_drives(vec![(path("/mnt/x"), "place.usb")]);
    let id = p.groups()[3].entries[0].id;
    p.rename(id, "Backup");
    p.set_drives(vec![
        (path("/mnt/y"), "place.drive"),
        (path("/mnt/x"), "place.usb"),
    ]);
    let second = &p.groups()[3].entries[1];
    assert_eq!((second.id, second.label.as_deref()), (id, Some("Backup")));
}

#[test]
fn a_file_with_a_missing_group_is_repaired_and_a_newer_one_is_refused() {
    let p = Places::from_json(r#"{ "version": 1, "groups": [] }"#).unwrap();
    assert_eq!(p.groups().len(), 4);
    let p = Places::from_json(
        r#"{ "version": 1, "groups": [ { "kind": "places", "expanded": true, "entries": [ { "target": { "kind": "home" } } ] } ] }"#,
    )
    .unwrap();
    assert!(
        p.groups()[0].entries.len() > 1,
        "the other places come back"
    );
    assert_eq!(
        Places::from_json(r#"{ "version": 99, "groups": [] }"#),
        Err(LoadError::TooNew)
    );
    assert_eq!(Places::from_json("{ nope"), Err(LoadError::Damaged));
}

#[test]
fn the_store_keeps_a_damaged_file_and_never_saves_over_a_newer_one() {
    let d = dir("store");
    let store = PlacesStore::new(&d);
    assert_eq!(store.load().0, Places::default());

    let mut p = Places::default();
    p.add_folder(Kind::Favorites, PathBuf::from("/data/a"), None);
    store.write(&p.to_json()).unwrap();
    let (back, may_save) = store.load();
    assert!(may_save);
    assert_eq!(favorites(&back).len(), 1);

    std::fs::write(store.path(), "{ broken").unwrap();
    let (back, may_save) = store.load();
    assert!(may_save);
    assert_eq!(back, Places::default());
    assert!(std::fs::read_dir(&d).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .contains("places.json.")
    }));

    std::fs::write(store.path(), r#"{ "version": 9, "groups": [] }"#).unwrap();
    assert!(!store.load().1);
}

#[test]
fn what_the_user_set_for_a_drive_survives_a_restart_and_an_unplugged_drive() {
    let mut p = Places::default();
    p.set_drives(vec![
        (path("/mnt/x"), "place.usb"),
        (path("/mnt/y"), "place.drive"),
    ]);
    let x = p.groups()[3].entries[0].id;
    p.rename(x, "Backup");
    p.set_hidden(p.groups()[3].entries[1].id, true);

    // Unplugged: the entry is kept, out of sight.
    p.set_drives(vec![(path("/mnt/y"), "place.drive")]);
    let drives = &p.groups()[3].entries;
    assert_eq!(drives.len(), 2);
    assert!(
        drives
            .iter()
            .any(|e| e.absent && e.label.as_deref() == Some("Backup"))
    );

    // After a restart nothing is there until the drives are listed.
    let mut back = Places::from_json(&p.to_json()).unwrap();
    assert_eq!(back.groups()[3].entries.len(), 2);
    assert!(back.groups()[3].entries.iter().all(|e| e.absent));
    back.set_drives(vec![
        (path("/mnt/x"), "place.usb"),
        (path("/mnt/z"), "place.drive"),
    ]);
    let drives = &back.groups()[3].entries;
    assert_eq!(drives[0].label.as_deref(), Some("Backup"));
    assert!(!drives[0].absent);
    assert_eq!(drives[0].icon_name(), "place.usb");
    assert_eq!(drives[1].label, None);
    assert!(
        drives[2].absent && drives[2].hidden,
        "the hidden one waits out of sight"
    );
}

#[test]
fn the_icon_of_a_heading_is_saved_only_when_the_user_chose_one() {
    let mut places = Places::default();
    let plain = places.to_json();
    places.set_group_icon(Kind::Drives, Some("place.home"));
    let back = Places::from_json(&places.to_json()).unwrap();
    let drives = back.groups().iter().find(|g| g.kind == Kind::Drives);
    assert_eq!(drives.map(Group::icon_name), Some("place.home"));
    places.set_group_icon(Kind::Drives, None);
    assert_eq!(places.to_json(), plain);
}

#[test]
fn a_color_is_saved_only_when_the_user_chose_one() {
    let mut places = Places::default();
    let plain = places.to_json();
    let home = places.groups()[0].entries[0].id;
    places.set_color(home, Some("#3b8eea"));
    places.set_group_color(Kind::Drives, Some("#e5534b"));
    let back = Places::from_json(&places.to_json()).unwrap();
    assert_eq!(
        back.groups()[0].entries[0].color.as_deref(),
        Some("#3b8eea")
    );
    let drives = back.groups().iter().find(|g| g.kind == Kind::Drives);
    assert_eq!(drives.and_then(|g| g.color.as_deref()), Some("#e5534b"));
    places.set_color(home, None);
    places.set_group_color(Kind::Drives, None);
    assert_eq!(places.to_json(), plain);
}

#[test]
fn a_sidebar_from_before_the_remote_group_gets_it_in_front_of_the_drives() {
    let old = r#"{ "version": 1, "groups": [
        { "kind": "places", "expanded": true, "entries": [] },
        { "kind": "favorites", "expanded": true, "entries": [] },
        { "kind": "drives", "expanded": true, "entries": [] } ] }"#;
    let places = Places::from_json(old).unwrap();
    let kinds: Vec<Kind> = places.groups().iter().map(|g| g.kind).collect();
    assert_eq!(
        kinds,
        [Kind::Places, Kind::Favorites, Kind::Remote, Kind::Drives]
    );
}

#[test]
fn the_remote_group_takes_folders_like_the_favorites() {
    let mut places = Places::default();
    assert!(places.add_folder(Kind::Favorites, PathBuf::from("/data/a"), None));
    assert!(places.add_folder(Kind::Remote, PathBuf::from("/data/b"), None));
    assert!(
        !places.add_folder(Kind::Remote, PathBuf::from("/data/a"), None),
        "a folder is in the sidebar once"
    );
    assert!(!places.add_folder(Kind::Drives, PathBuf::from("/data/c"), None));
    let favorite = favorites(&places)[0].id;
    let home = places.groups()[0].entries[0].id;
    assert!(places.move_entry(favorite, Kind::Remote, 0));
    assert!(!places.move_entry(home, Kind::Remote, 0));
    assert!(favorites(&places).is_empty());
    assert_eq!(places.groups()[2].entries.len(), 2);
}
