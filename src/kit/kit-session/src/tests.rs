use std::path::{Path, PathBuf};

use kit_layout::{Container, DockLayout, PanelId, PanelKind};

use crate::*;

fn store(name: &str) -> (SessionStore, PathBuf) {
    let dir = std::env::temp_dir().join(format!("kit-session-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    (SessionStore::new(dir.clone()), dir)
}

#[test]
fn global_session_round_trips_and_missing_files_are_not_a_problem() {
    let (store, dir) = store("global");
    let loaded = store.load_global();
    assert_eq!(loaded.value, GlobalSession::default());
    assert_eq!(loaded.warning, None);
    let session = GlobalSession {
        version: VERSION,
        window: Some(WindowGeometry {
            width: 1100.0,
            height: 700.5,
            x: Some(10.0),
            y: None,
            maximized: false,
        }),
        ui: UiSession::default(),
        last_workspace: Some(PathBuf::from("/projects/demo")),
        theme: Some("Default Light".to_owned()),
        language: Some("de".to_owned()),
        folder: Some(PathBuf::from("/projects/demo/src")),
        recent: vec![
            PathBuf::from("/projects/demo"),
            PathBuf::from("/projects/old"),
        ],
        recent_files: vec![PathBuf::from("/projects/demo/a.png")],
    };
    store.save_global(&session).unwrap();
    let loaded = store.load_global();
    assert_eq!(loaded.value, session);
    assert_eq!(loaded.warning, None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn workspace_session_round_trips_with_layout_and_open_items() {
    let (store, dir) = store("workspace");
    let root = Path::new("/projects/demo");
    assert_eq!(store.load_workspace(root).value, None, "no session yet");
    let mut layout = DockLayout::new();
    for name in ["prompt:1", "prompt:2"] {
        layout
            .add_panel(
                PanelId::new(name),
                PanelKind::Document,
                Container::Center,
                None,
            )
            .unwrap();
    }
    let mut session = WorkspaceSession::new(root.to_owned());
    session.layout = Some(layout.clone());
    session.status_bar = Some(false);
    session.sidebar_visible = Some(false);
    session.sidebar_width = Some(312.5);
    session.bottom = Some(BottomSession {
        visible: true,
        height: 180.0,
        panels: vec!["log".to_owned()],
        active: Some("log".to_owned()),
    });
    session.open_items = vec![
        OpenItem {
            id: "prompt:1".to_owned(),
            kind: "prompt".to_owned(),
            state: serde_json::json!({ "text": "a sword", "scroll": 12.5 }),
        },
        OpenItem {
            id: "prompt:2".to_owned(),
            kind: "prompt".to_owned(),
            state: serde_json::Value::Null,
        },
    ];
    session.active = Some("prompt:2".to_owned());
    store.save_workspace(&session).unwrap();
    let loaded = store.load_workspace(root);
    assert_eq!(loaded.warning, None);
    let back = loaded.value.expect("session present");
    assert_eq!(back, session);
    assert_eq!(
        back.layout.unwrap(),
        layout,
        "the dock layout stays the same"
    );
    // Another workspace has its own session
    assert_eq!(
        store.load_workspace(Path::new("/projects/other")).value,
        None
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn keys_are_stable_readable_and_distinct() {
    let a = workspace_key(Path::new("/projekte/demo"));
    assert_eq!(a, workspace_key(Path::new("/projekte/demo")), "stable");
    assert!(
        a.starts_with("demo-") && a.len() == "demo-".len() + 16,
        "{a}"
    );
    assert_ne!(
        a,
        workspace_key(Path::new("/other/demo")),
        "same name, different location"
    );
    // dangerous characters in the name do not end up in the file name
    let k = workspace_key(Path::new("/x/a b:c*d.sln"));
    assert!(
        k.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "{k}"
    );
    // very long names are shortened
    assert!(workspace_key(Path::new(&format!("/x/{}", "n".repeat(200)))).len() <= 32 + 1 + 16);
    // The value is fixed so that sessions are found again after an update
    // (computed independently with FNV-1a; if the scheme changes, users lose their sessions)
    assert_eq!(a, "demo-de0de7a26cf45660");
}

#[test]
fn damaged_newer_or_partial_files_start_fresh_with_a_warning() {
    let (store, dir) = store("damaged");
    let root = Path::new("/projects/demo");
    std::fs::create_dir_all(dir.join("workspaces")).unwrap();
    // broken
    std::fs::write(store.global_path(), "{ broken").unwrap();
    let l = store.load_global();
    assert_eq!(l.value, GlobalSession::default());
    assert!(l.warning.as_deref().unwrap().contains("not readable"));
    std::fs::write(store.workspace_path(root), "[1,2").unwrap();
    let l = store.load_workspace(root);
    assert_eq!(l.value, None);
    assert!(l.warning.is_some());
    // newer version
    std::fs::write(
        store.global_path(),
        r#"{ "version": 99, "language": "de" }"#,
    )
    .unwrap();
    let l = store.load_global();
    assert_eq!(l.value.language, None, "is ignored");
    assert!(l.warning.unwrap().contains("newer version"));
    // incomplete file (older format): missing fields get default values
    std::fs::write(store.global_path(), r#"{ "version": 1, "language": "en" }"#).unwrap();
    let l = store.load_global();
    assert_eq!(l.warning, None);
    assert_eq!(
        (l.value.language, l.value.window, l.value.last_workspace),
        (Some("en".to_owned()), None, None)
    );
    // unknown fields (from a future version) do no harm
    std::fs::write(
        store.global_path(),
        r#"{ "version": 1, "language": "de", "new": { "a": 1 } }"#,
    )
    .unwrap();
    assert_eq!(store.load_global().value.language.as_deref(), Some("de"));
    // open items with missing fields are tolerated
    std::fs::write(
        store.workspace_path(root),
        r#"{ "version": 1, "open_items": [ { "id": "x" } ] }"#,
    )
    .unwrap();
    let l = store.load_workspace(root);
    assert_eq!(l.warning, None);
    let items = l.value.unwrap().open_items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "x");
    assert_eq!(items[0].kind, "");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saving_is_atomic_and_leaves_no_temporary_file() {
    let (store, dir) = store("atomic");
    let mut s = GlobalSession::new();
    for theme in ["a", "b", "c"] {
        s.theme = Some(theme.to_owned());
        store.save_global(&s).unwrap();
        assert_eq!(store.load_global().value.theme.as_deref(), Some(theme));
    }
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    // location that cannot be written: error instead of a crash
    let bad = SessionStore::new(dir.join("session.json").join("below-a-file"));
    assert!(bad.save_global(&s).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn remembering_puts_the_newest_first_without_duplicates() {
    let p = |s: &str| PathBuf::from(s);
    let mut list = Vec::new();
    remember_recent(&mut list, &p("/a"), 3);
    remember_recent(&mut list, &p("/b"), 3);
    remember_recent(&mut list, &p("/a"), 3);
    assert_eq!(list, [p("/a"), p("/b")]);
}

#[test]
fn remembering_cuts_the_list_and_zero_empties_it() {
    let p = |s: &str| PathBuf::from(s);
    let mut list = vec![p("/a"), p("/b"), p("/c")];
    remember_recent(&mut list, &p("/d"), 3);
    assert_eq!(list, [p("/d"), p("/a"), p("/b")]);
    remember_recent(&mut list, &p("/e"), 0);
    assert!(list.is_empty());
}

#[test]
fn the_recent_list_is_stored_and_old_files_without_it_still_load() {
    let (store, _dir) = store("recent");
    let mut g = GlobalSession::new();
    g.recent = vec![PathBuf::from("/x"), PathBuf::from("/y")];
    store.save_global(&g).unwrap();
    assert_eq!(store.load_global().value.recent, g.recent);
    std::fs::write(store.global_path(), r#"{ "version": 1, "language": "de" }"#).unwrap();
    let l = store.load_global();
    assert!(l.value.recent.is_empty());
    assert_eq!(l.value.language.as_deref(), Some("de"));
}

#[test]
fn the_window_arrangement_round_trips_and_older_files_without_it_still_load() {
    let (store, dir) = store("ui");
    let mut layout = DockLayout::new();
    layout
        .add_panel(
            PanelId::new("a"),
            PanelKind::Document,
            Container::Center,
            None,
        )
        .unwrap();
    let mut session = GlobalSession::new();
    session.ui = UiSession {
        modules: [("explorer".to_owned(), serde_json::json!({"open": 1}))].into(),
        layout: Some(layout),
        bar_visible: Some(false),
        sidebar_visible: Some(true),
        sidebar_width: Some(311.0),
        sidebar_view: Some("prompts".into()),
        status_bar: Some(false),
        settings_size: Some((820.0, 540.0)),
    };
    store.save_global(&session).unwrap();
    assert_eq!(store.load_global().value, session);

    // A file from before the arrangement existed loads with an empty one.
    std::fs::write(store.global_path(), r#"{ "version": 1, "recent": [] }"#).unwrap();
    let loaded = store.load_global();
    assert_eq!(loaded.warning, None);
    assert_eq!(loaded.value.ui, UiSession::default());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_unreadable_session_is_kept_before_it_is_overwritten() {
    let (store, dir) = store("unusable");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(store.global_path(), "{ not json").unwrap();
    let loaded = store.load_global();
    assert_eq!(loaded.value, GlobalSession::default());
    let warning = loaded.warning.unwrap();
    assert!(warning.contains("kept as"), "{warning}");
    store.save_global(&GlobalSession::default()).unwrap();
    let kept: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".unusable-"))
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        std::fs::read_to_string(kept[0].path()).unwrap(),
        "{ not json"
    );
}

#[test]
fn a_session_of_a_newer_version_is_kept_too_and_few_copies_stay() {
    let (store, dir) = store("newer");
    std::fs::create_dir_all(&dir).unwrap();
    for _ in 0..8 {
        std::fs::write(store.global_path(), r#"{ "version": 999 }"#).unwrap();
        let loaded = store.load_global();
        assert!(loaded.warning.unwrap().contains("newer version"));
    }
    let kept = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains(".unusable-"))
        .count();
    assert_eq!(kept, 5);
}

#[test]
fn write_text_keeps_generations() {
    let (_, dir) = store("generations");
    let path = dir.join("state.json");
    for n in 1..=5 {
        write_text(&path, &format!("v{n}"), 3).unwrap();
    }
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    assert_eq!(read("state.json"), "v5");
    assert_eq!(read("state.json.bak1"), "v4");
    assert_eq!(read("state.json.bak2"), "v3");
    assert_eq!(read("state.json.bak3"), "v2");
    assert!(!dir.join("state.json.bak4").exists());
    assert!(!dir.join("state.json.tmp").exists());
}
