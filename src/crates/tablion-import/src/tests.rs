use serde_json::json;
use tablion_core::fresh;

use super::*;

fn tab(path: &str, pinned: bool) -> Value {
    json!({
        "title": path, "path": path, "pinned": pinned, "view_mode": "details",
        "icon_zoom_percent": 150, "scroll_value": 300, "selected_paths": [format!("{path}/x")],
        "history": [{"kind":"local","path":"/a","remote_id":null},{"kind":"remote","path":"/r","remote_id":"x"}],
        "location": {"kind":"local","path":path,"remote_id":null}
    })
}

fn session() -> String {
    json!({
        "version": 1, "active_group_index": 2,
        "group0": { "pane": {"active_tab_index": 0, "tabs": [tab("/home/u", false)]}, "split_mode": "single" },
        "groups": [
            { "title": "WORK", "icon": "", "split_mode": "2-split",
              "pane": {"active_tab_index": 1, "tabs": [tab("/w", false), tab("/w/b", true)]},
              "secondary_pane": {"active_tab_index": 0, "tabs": [tab("/w/c", false)]} },
            { "title": " ", "icon": "", "split_mode": "single",
              "pane": {"active_tab_index": 0, "tabs": [tab("/p", false), {
                  "path": "/remote", "location": {"kind":"remote","path":"/remote","remote_id":"r"} }]} }
        ]
    })
    .to_string()
}

#[test]
fn a_session_is_read_with_its_groups_panes_and_tabs() {
    let i = read(&session()).unwrap();
    assert_eq!(i.groups.len(), 3);
    assert_eq!(i.active, Some(2));
    assert_eq!(i.skipped, 1);
    assert!(
        !i.groups[0].default_selected,
        "the placeholder is not chosen by default"
    );
    assert!(i.groups[1].default_selected);
    let work = &i.groups[1];
    assert_eq!(
        (work.name.as_deref(), work.split),
        (Some("WORK"), Split::Two)
    );
    assert_eq!(work.panes[0].tabs.len(), 2);
    assert_eq!(work.panes[0].active, 1);
    assert_eq!(work.panes[1].tabs[0].state.folder, PathBuf::from("/w/c"));
    assert!(work.panes[0].tabs[1].pinned);
    let t = &work.panes[0].tabs[0].state;
    assert_eq!(
        t.back,
        [PathBuf::from("/a")],
        "remote places are left out of the history"
    );
    assert_eq!((t.zoom, t.scroll), (1.5, 0.0));
    assert_eq!(t.selected, [PathBuf::from("/w/x")]);
    assert_eq!(i.groups[2].name, None, "a blank name is no name");
    assert_eq!(i.groups[2].tab_count(), 1);
}

#[test]
fn what_is_not_a_session_is_refused() {
    assert!(matches!(read("{"), Err(ImportError::NotJson(_))));
    assert_eq!(read(r#"{"version": 2}"#), Err(ImportError::NotASession));
    assert_eq!(read("[]"), Err(ImportError::NotASession));
}

fn names(g: &Groups) -> Vec<String> {
    g.groups().iter().map(|g| g.name.clone()).collect()
}

#[test]
fn appending_keeps_what_is_there_and_shows_the_group_that_was_shown() {
    let i = read(&session()).unwrap();
    let mut g = fresh("Mine", PathBuf::from("/m"));
    let (groups, tabs) = apply(&mut g, &i, &[false, true, true], Mode::Append, |n| {
        format!("Group {n}")
    });
    assert_eq!((groups, tabs), (2, 4));
    assert_eq!(names(&g), ["Mine", "WORK", "Group 2"]);
    let work = &g.groups()[1];
    assert_eq!(work.split, Split::Two);
    let pane = &work.panes[0];
    assert!(
        pane.tabs[0].pinned && pane.tabs.len() == 2,
        "pinned tabs come first"
    );
    assert_eq!(
        pane.active_tab().unwrap().data.folder,
        PathBuf::from("/w/b"),
        "the shown tab is found again after pinning"
    );
    assert_eq!(
        g.active_id(),
        g.groups()[2].id,
        "the group that was shown is shown again"
    );
    assert_eq!(g.groups()[0].panes[0].tabs.len(), 1);
    assert!(Groups::from_json(&g.to_json()).is_ok());
}

#[test]
fn replacing_starts_from_the_imported_groups_only() {
    let i = read(&session()).unwrap();
    let mut g = fresh("Mine", PathBuf::from("/m"));
    apply(&mut g, &i, &[false, true, true], Mode::Replace, |n| {
        format!("Group {n}")
    });
    assert_eq!(names(&g), ["WORK", "Group 2"]);
    assert_eq!(g.tab_count(), 4);
    // Nothing chosen: nothing changes.
    let mut h = fresh("Mine", PathBuf::from("/m"));
    let before = h.clone();
    assert_eq!(
        apply(&mut h, &i, &[false; 3], Mode::Replace, |_| String::new()),
        (0, 0)
    );
    assert_eq!(h, before);
}

#[test]
fn a_group_without_tabs_is_not_imported() {
    let json =
        json!({"version":1,"groups":[{"title":"E","pane":{"tabs":[]},"split_mode":"single"}]})
            .to_string();
    let i = read(&json).unwrap();
    let mut g = fresh("Mine", PathBuf::from("/m"));
    assert_eq!(
        apply(&mut g, &i, &[true], Mode::Append, |_| String::new()),
        (0, 0)
    );
}

#[test]
fn a_bundle_of_this_version_is_read_as_the_groups_it_holds() {
    let mut groups = fresh("Main", "/home/u".into());
    let other = groups.add_group("Work", "");
    let _ = groups.open_tab(
        Place {
            group: other,
            slot: Slot(0),
            index: 0,
        },
        TabState::new("/w".into()),
    );
    let text = tablion_core::bundle::write(&groups, 0);
    let i = read(&text).unwrap();
    assert_eq!(i.groups.len(), 2);
    assert_eq!(i.groups[1].name.as_deref(), Some("Work"));
    assert_eq!(
        i.groups[1].panes[0].tabs[0].state.folder,
        std::path::PathBuf::from("/w")
    );
    assert!(i.groups.iter().all(|g| g.default_selected));
    assert_eq!(i.active, Some(1), "the group that was shown");
    // A newer bundle is refused with a reason, not taken for a session of the old version.
    let newer = text.replace("\"bundle_version\": 1", "\"bundle_version\": 7");
    assert!(matches!(read(&newer), Err(ImportError::Bundle(_))));
}

#[test]
fn an_exported_bundle_of_the_old_version_is_read_like_its_session() {
    let bundle = json!({
        "format": "tablion-session-bundle", "bundle_version": 1,
        "created_at": "2026-01-01T00:00:00",
        "session": serde_json::from_str::<Value>(&session()).unwrap(),
        "navigator": null
    })
    .to_string();
    assert_eq!(read(&bundle).unwrap(), read(&session()).unwrap());
    let empty = json!({"format": "tablion-session-bundle", "session": null}).to_string();
    assert_eq!(read(&empty), Err(ImportError::NotASession));
}
