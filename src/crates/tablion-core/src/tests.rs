use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use kit_workspaces::{Place, Slot};

use crate::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tablion-core-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn state() -> Groups {
    fresh("Main", PathBuf::from("/home/x"))
}

#[test]
fn a_tab_state_round_trips_even_with_a_name_that_is_not_text() {
    let odd = PathBuf::from(OsString::from_vec(b"/tmp/caf\xe9".to_vec()));
    let mut tab = TabState::new(odd.clone());
    tab.back = vec![PathBuf::from("/a"), odd.clone()];
    tab.forward = vec![PathBuf::from("/b")];
    tab.selected = vec![odd.join("file")];
    tab.scroll = 120.5;
    tab.view = "icons".into();
    let json = serde_json::to_string(&tab).unwrap();
    assert!(json.contains("\"/a\"") && json.contains("bytes"));
    assert_eq!(serde_json::from_str::<TabState>(&json).unwrap(), tab);
}

#[test]
fn missing_fields_take_their_defaults() {
    let tab: TabState = serde_json::from_str(r#"{ "folder": "/x" }"#).unwrap();
    assert_eq!(tab, TabState::new(PathBuf::from("/x")));
}

#[test]
fn siblings_keep_the_look_but_not_the_history() {
    let mut tab = TabState::new(PathBuf::from("/a"));
    tab.back = vec![PathBuf::from("/")];
    tab.selected = vec![PathBuf::from("/a/f")];
    tab.zoom = 2.0;
    let s = tab.sibling();
    assert!(s.back.is_empty() && s.selected.is_empty());
    assert_eq!((s.zoom, &s.folder), (2.0, &tab.folder));
    assert_eq!(tab.at(PathBuf::from("/b")).folder, PathBuf::from("/b"));
    assert!(tab.same_place_and_look(&TabState {
        scroll: 9.0,
        ..tab.clone()
    }));
    assert!(!tab.same_place_and_look(&TabState {
        zoom: 1.0,
        ..tab.clone()
    }));
}

#[test]
fn titles_name_the_last_part() {
    assert_eq!(folder_title(std::path::Path::new("/home/x")), "x");
    assert_eq!(folder_title(std::path::Path::new("/")), "/");
}

#[test]
fn saving_and_loading_bring_the_groups_back() {
    let d = dir("roundtrip");
    let store = Store::new(&d);
    let mut groups = state();
    let g = groups.active_id();
    groups
        .open_tab(
            Place {
                group: g,
                slot: Slot(0),
                index: 1,
            },
            TabState::new("/tmp".into()),
        )
        .unwrap();
    store.write(&groups.to_json()).unwrap();
    let loaded = store.load(state);
    assert_eq!(loaded.groups, groups);
    assert!(loaded.notice.is_none() && loaded.may_save);
}

#[test]
fn a_first_start_makes_a_new_state_without_a_notice() {
    let loaded = Store::new(&dir("first")).load(state);
    assert_eq!(loaded.groups.tab_count(), 1);
    assert!(loaded.notice.is_none() && loaded.may_save);
}

#[test]
fn a_damaged_file_is_kept_and_the_previous_version_is_used() {
    let d = dir("damaged");
    let store = Store::new(&d);
    let first = state();
    store.write(&first.to_json()).unwrap();
    let mut second = first.clone();
    let g = second.active_id();
    second
        .open_tab(
            Place {
                group: g,
                slot: Slot(0),
                index: 1,
            },
            TabState::new("/tmp".into()),
        )
        .unwrap();
    store.write(&second.to_json()).unwrap();
    std::fs::write(store.path(), "{ torn").unwrap();

    let loaded = store.load(state);
    assert_eq!(loaded.notice, Some(Notice::Recovered));
    // `.bak1` holds what the file held before the last write.
    assert_eq!(loaded.groups, first);
    let kept = std::fs::read_dir(&d)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".unusable-"))
        .count();
    assert_eq!(kept, 1);
}

#[test]
fn when_nothing_is_usable_the_user_is_told() {
    let d = dir("nothing");
    let store = Store::new(&d);
    std::fs::write(store.path(), "nonsense").unwrap();
    let loaded = store.load(state);
    assert_eq!(loaded.notice, Some(Notice::Fresh));
    assert!(loaded.may_save);
}

#[test]
fn a_file_of_a_newer_version_is_never_saved_over() {
    let d = dir("newer");
    let store = Store::new(&d);
    store
        .write(&state().to_json().replace("\"schema\": 1", "\"schema\": 99"))
        .unwrap();
    let loaded = store.load(state);
    assert_eq!(loaded.notice, Some(Notice::TooNew));
    assert!(!loaded.may_save);
    assert!(
        std::fs::read_to_string(store.path())
            .unwrap()
            .contains("99")
    );
}

#[test]
fn the_clock_saves_after_quiet_or_after_a_limit() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut clock = SaveClock::default();
    assert!(!clock.due(t0) && !clock.dirty() && clock.wait(t0).is_none());
    clock.mark(t0);
    assert!(!clock.due(t0 + ms(100)));
    clock.mark(t0 + ms(700));
    assert!(!clock.due(t0 + ms(1000)), "changes keep postponing");
    assert!(clock.due(t0 + ms(1600)));
    clock.saved();
    assert!(!clock.dirty());
    // Constant change is saved all the same.
    clock.mark(t0);
    for i in 1..=100 {
        clock.mark(t0 + ms(i * 100));
    }
    assert!(clock.due(t0 + ms(8100)));
    assert!(clock.wait(t0 + ms(8100)).unwrap() <= Duration::from_secs(8));
}
