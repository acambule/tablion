use serde_json::json;

use crate::*;

fn parse(text: &str) -> (Layer, Vec<Problem>) {
    Layer::parse(text, "test.json")
}

fn tmp(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("kit-settings-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Registers definitions that only tests use, covering every kind of setting.
fn register_test_settings() {
    register_settings(vec![
        SettingDef {
            key: "test.size",
            kind: Kind::Int { min: 1, max: 16 },
            default: json!(4),
            description: "A test integer.",
            title: "Test size",
            category: "Test",
        },
        SettingDef {
            key: "test.scale",
            kind: Kind::Float {
                min: 6.0,
                max: 72.0,
            },
            default: json!(14.0),
            description: "A test float.",
            title: "Test scale",
            category: "Test",
        },
        SettingDef {
            key: "test.folder",
            kind: Kind::Path,
            default: json!(""),
            description: "A test path.",
            title: "Test folder",
            category: "Test",
        },
    ]);
}

#[test]
fn schema_is_consistent() {
    register_test_settings();
    let mut keys = std::collections::HashSet::new();
    for d in schema() {
        assert!(keys.insert(d.key), "duplicate key {}", d.key);
        assert!(!d.description.is_empty());
        assert!(!d.title.is_empty() && !d.category.is_empty());
        // the default passes its own validation
        assert_eq!(d.validate(&d.default), Ok(()), "{}", d.key);
    }
}

#[test]
fn core_schema_has_exactly_the_generic_shell_settings() {
    let core = [
        "workbench.colorTheme",
        "keybindings.layout",
        "window.titleBarStyle",
        "window.menuBar",
        "window.burgerMenu",
        "window.statusBar",
        "window.activityBarPosition",
        "window.navigation",
        "window.language",
    ];
    for key in core {
        assert!(definition(key).is_some(), "{key}");
        assert_ne!(title(key), key, "{key} has no title");
        assert_ne!(category(key), "Other", "{key}");
    }
    assert_eq!(
        resolve_value(&[], "workbench.colorTheme"),
        json!("Default Dark")
    );
    assert_eq!(resolve_value(&[], "keybindings.layout"), json!("default"));
    assert_eq!(resolve_value(&[], "window.navigation"), json!("menu"));
    assert_eq!(resolve_value(&[], "window.language"), json!("auto"));
    assert!(definition("editor.tabSize").is_none());
}

#[test]
fn values_comments_and_trailing_commas_are_read() {
    let (layer, problems) = parse(
        r#"{
          // Navigation
          "window.navigation": "ribbon",
          "window.statusBar": false, /* hidden */
          "window.language": "de",
        }"#,
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(layer.get("window.navigation"), Some(&json!("ribbon")));
    assert_eq!(layer.get("window.statusBar"), Some(&json!(false)));
    assert_eq!(layer.get("window.language"), Some(&json!("de")));
    assert!(layer.get("window.menuBar").is_none());
}

#[test]
fn invalid_entries_are_reported_and_dropped_the_rest_stays() {
    let (layer, problems) = parse(
        r#"{
          "window.navigation": "tabs",
          "window.statusBar": "yes",
          "window.doesNotExist": 1,
          "workbench.colorTheme": "",
          "window.menuBar": false
        }"#,
    );
    assert_eq!(
        layer.get("window.menuBar"),
        Some(&json!(false)),
        "valid entries stay"
    );
    for k in [
        "window.navigation",
        "window.statusBar",
        "workbench.colorTheme",
    ] {
        assert!(layer.get(k).is_none(), "{k}");
    }
    let text: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert_eq!(problems.len(), 4, "{text:?}");
    assert!(text.iter().any(|t| t.contains("window.navigation")
        && t.contains("one of")
        && t.contains("\"menu\", \"ribbon\"")));
    assert!(
        text.iter()
            .any(|t| t.contains("window.statusBar") && t.contains("true or false"))
    );
    assert!(
        text.iter()
            .any(|t| t.contains("window.doesNotExist") && t.contains("unknown"))
    );
    assert!(
        text.iter()
            .any(|t| t.contains("workbench.colorTheme") && t.contains("non-empty"))
    );
    assert!(text.iter().all(|t| t.starts_with("test.json: ")));
}

#[test]
fn integers_floats_and_paths_are_validated_by_their_kind() {
    register_test_settings();
    let (layer, problems) = parse(r#"{ "test.size": 4.5, "test.scale": 14, "test.folder": 3 }"#);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems.iter().any(|p| p.message.contains("integer")));
    assert!(problems.iter().any(|p| p.message.contains("expected text")));
    assert!(layer.get("test.size").is_none());
    assert_eq!(
        layer.get("test.scale"),
        Some(&json!(14)),
        "an integer is also a number"
    );
    // 4.0 counts as an integer
    assert!(parse(r#"{ "test.size": 4.0 }"#).1.is_empty());
    // out of range, with the range in the message
    let (_, problems) = parse(r#"{ "test.size": 99, "test.scale": 1 }"#);
    assert_eq!(problems.len(), 2);
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("99") && p.message.contains("1 to 16"))
    );
    // an empty path is allowed (not set)
    assert!(parse(r#"{ "test.folder": "" }"#).1.is_empty());
}

#[test]
fn broken_files_and_wrong_shapes() {
    let (layer, problems) = parse("{ \"window.menuBar\": ");
    assert!(layer.is_empty() && problems.len() == 1 && problems[0].message.contains("unreadable"));
    // line and column of the original file; comments shift nothing
    let (_, problems) = parse("{\n  // Comment with an umlaut: \u{dc}\n  \"window.menuBar\": ,\n}");
    // serde notices the missing value at the closing brace: line 4, column 1 of the original
    assert!(
        problems[0].message.contains("line 4 column 1"),
        "{problems:?}"
    );
    assert!(parse("[1, 2]").1[0].message.contains("object"));
    assert!(parse("").1.is_empty() && parse("   \n").1.is_empty());
    assert!(parse("{}").0.is_empty());
}

#[test]
fn layers_are_merged_in_order_and_the_later_one_wins() {
    let defaults_override = Layer::from_values([
        ("window.navigation", json!("ribbon")),
        ("window.menuBar", json!(true)),
    ]);
    let (user, _) = parse(r#"{ "window.language": "de", "window.statusBar": false }"#);
    let (project, _) = parse(r#"{ "window.menuBar": false, "window.language": "en" }"#);
    let layers = [&defaults_override, &user, &project];

    let r = resolve(&layers);
    assert_eq!(r.navigation, "ribbon", "first layer");
    assert!(!r.status_bar, "user layer");
    assert!(!r.menu_bar, "project beats the first layer");
    assert_eq!(r.language, "en", "project beats user");
    // without any layer the defaults apply
    let d = resolve(&[]);
    assert_eq!(
        d,
        Resolved {
            color_theme: "Default Dark".into(),
            keybindings_layout: "default".into(),
            title_bar_style: "custom".into(),
            menu_bar: true,
            burger_menu: false,
            status_bar: true,
            activity_bar_position: "left".into(),
            navigation: "menu".into(),
            language: "auto".into(),
        }
    );
    // a layer that says nothing about a key does not hide the layer below
    assert_eq!(resolve(&[&user, &Layer::default()]).language, "de");
}

#[test]
fn resolve_value_follows_the_layers() {
    register_test_settings();
    let user = parse(r#"{ "test.size": 2 }"#).0;
    let project = parse(r#"{ "test.size": 3 }"#).0;
    let get = |layers: &[&Layer]| resolve_value(layers, "test.size");
    assert_eq!(get(&[]), json!(4), "default");
    assert_eq!(get(&[&user]), json!(2));
    assert_eq!(get(&[&user, &project]), json!(3));
    assert_eq!(get(&[&project, &user]), json!(2), "order decides");
    assert_eq!(
        resolve_value(&[], "does.not.exist"),
        serde_json::Value::Null
    );
}

#[test]
fn template_is_valid_empty_and_documents_every_setting() {
    register_test_settings();
    let text = template("User settings");
    let (layer, problems) = Layer::parse(&text, "template");
    assert!(problems.is_empty(), "{problems:?}");
    assert!(layer.is_empty(), "everything is commented out");
    for d in schema() {
        assert!(
            text.contains(d.key) && text.contains(d.description),
            "{}",
            d.key
        );
    }
    assert!(text.contains("\"test.size\": 4,") && text.contains("range 1 to 16"));
    assert!(text.contains("\"menu\", \"ribbon\""));
    assert!(text.contains("User settings"));
    // Removing the comment markers gives a valid file with the defaults
    let uncommented: String = text
        .lines()
        .map(|l| l.replacen("// \"", "\"", 1))
        .filter(|l| {
            !l.trim_start().starts_with("//") && !l.trim().is_empty()
                || l.trim() == "{"
                || l.trim() == "}"
        })
        .collect::<Vec<_>>()
        .join("\n");
    let (layer, problems) = Layer::parse(&uncommented, "uncommented");
    assert!(problems.is_empty(), "{problems:?}\n{uncommented}");
    assert_eq!(
        resolve(&[&layer]),
        resolve(&[]),
        "the defaults change nothing"
    );
}

#[test]
fn files_and_project_root_discovery() {
    let dir = tmp("files");
    let file = dir.join("settings.json");
    // missing file: empty, no problem
    let (layer, problems) = Layer::load(&file, "User");
    assert!(layer.is_empty() && problems.is_empty());
    std::fs::write(&file, r#"{ "window.navigation": "ribbon" } // done"#).unwrap();
    let (layer, problems) = Layer::load(&file, "User");
    assert!(problems.is_empty());
    assert_eq!(layer.get("window.navigation"), Some(&json!("ribbon")));
    // A folder instead of a file is a problem, not a crash
    let (layer, problems) = Layer::load(&dir, "User");
    assert!(layer.is_empty() && problems.len() == 1);

    assert_eq!(user_settings_path(&dir), dir.join("settings.json"));
    assert_eq!(
        project_settings_path(&dir),
        dir.join(".app").join("settings.json")
    );

    // Project root: a folder with .<app> or a registered marker, found from a file further
    // down
    register_root_markers(&["*.amproj"]);
    let root = dir.join("project");
    let deep = root.join("data").join("sprites");
    std::fs::create_dir_all(&deep).unwrap();
    assert_eq!(
        find_project_root(&deep.join("hero.png")),
        None,
        "not a project yet"
    );
    std::fs::write(root.join("Demo.amproj"), "").unwrap();
    assert_eq!(
        find_project_root(&deep.join("hero.png")),
        Some(root.clone())
    );
    assert_eq!(find_project_root(&deep), Some(root.clone()));
    assert_eq!(find_project_root(&root), Some(root.clone()));
    // The nearest one wins: an .<app> folder further down
    std::fs::create_dir_all(root.join("data").join(project_dir_name())).unwrap();
    assert_eq!(
        find_project_root(&deep.join("hero.png")),
        Some(root.join("data"))
    );
    // the marker extension is matched case-insensitively
    let other = dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("A.AMPROJ"), "").unwrap();
    assert_eq!(find_project_root(&other.join("x.png")), Some(other));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_project_root_is_known_by_a_registered_marker_file_name_or_extension() {
    let base = std::env::temp_dir().join(format!("kit-set-marker-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let deep = base.join("a/b");
    std::fs::create_dir_all(&deep).unwrap();
    // An exact file name and an extension.
    register_root_markers(&["Toy.project", "*.toyproj"]);
    register_root_markers(&["Toy.project"]); // twice: counts once
    assert_eq!(find_project_root(&deep.join("x.toy")), None);
    std::fs::write(base.join("a/Toy.project"), "").unwrap();
    assert_eq!(find_project_root(&deep.join("x.toy")), Some(base.join("a")));
    std::fs::remove_file(base.join("a/Toy.project")).unwrap();
    std::fs::write(base.join("My.TOYPROJ"), "").unwrap();
    assert_eq!(find_project_root(&deep.join("x.toy")), Some(base.clone()));
    // A name that is merely similar does not count.
    std::fs::remove_file(base.join("My.TOYPROJ")).unwrap();
    std::fs::write(base.join("a/NotToy.project"), "").unwrap();
    assert_eq!(find_project_root(&deep.join("x.toy")), None);
    let _ = std::fs::remove_dir_all(&base);
}

mod edit_tests {
    use crate::*;
    use serde_json::json;

    fn parsed(text: &str) -> Layer {
        let (layer, problems) = Layer::parse(text, "test");
        assert!(problems.is_empty(), "{problems:?}\n{text}");
        layer
    }

    #[test]
    fn setting_a_value_in_the_template_keeps_the_comments_and_reads_back() {
        let text = template("Test");
        let out = set_setting(&text, "window.navigation", &json!("ribbon")).unwrap();
        assert_eq!(
            parsed(&out).get("window.navigation"),
            Some(&json!("ribbon"))
        );
        // all comments of the template are still there
        assert_eq!(out.matches("//").count(), text.matches("//").count());
        // setting again replaces instead of appending
        let out2 = set_setting(&out, "window.navigation", &json!("menu")).unwrap();
        assert_eq!(parsed(&out2).get("window.navigation"), Some(&json!("menu")));
        assert_eq!(
            out2.matches("\"window.navigation\": ").count()
                - text.matches("\"window.navigation\": ").count(),
            1
        );
    }

    #[test]
    fn invalid_values_and_unknown_keys_are_refused() {
        let text = template("Test");
        assert!(set_setting(&text, "window.navigation", &json!("tabs")).is_err());
        assert!(set_setting(&text, "window.navigation", &json!(3)).is_err());
        assert!(set_setting(&text, "window.doesNotExist", &json!(1)).is_err());
        assert!(remove_setting(&text, "window.doesNotExist").is_err());
        assert!(set_setting("not json", "window.menuBar", &json!(true)).is_err());
        assert!(set_setting(&text, "workbench.colorTheme", &json!("")).is_err());
        let err = set_setting(&text, "window.language", &json!("fr")).unwrap_err();
        assert!(
            err.contains("window.language") && err.contains("\"auto\""),
            "{err}"
        );
    }

    #[test]
    fn removing_a_setting_restores_the_layer_below_and_a_missing_one_changes_nothing() {
        let text = template("Test");
        assert_eq!(remove_setting(&text, "window.menuBar").unwrap(), text);
        let out = set_setting(&text, "window.menuBar", &json!(false)).unwrap();
        let out = remove_setting(&out, "window.menuBar").unwrap();
        assert!(parsed(&out).is_empty());
        assert!(resolve(&[&parsed(&out)]).menu_bar);
    }

    #[test]
    fn every_setting_has_a_title_and_a_category_and_values_roundtrip_through_the_file() {
        // Fetch once: another test may register settings in the meantime.
        let defs = schema();
        let mut text = template("Test");
        for def in &defs {
            assert_ne!(title(def.key), def.key, "{} has no title", def.key);
            assert_ne!(category(def.key), "Other", "{}", def.key);
            text = set_setting(&text, def.key, &def.default).unwrap();
        }
        let layer = parsed(&text);
        for def in &defs {
            assert_eq!(layer.get(def.key), Some(&def.default), "{}", def.key);
        }
    }
}

#[test]
fn another_crate_registers_its_own_settings_with_title_and_group() {
    let key = "toy.enabled";
    assert!(definition(key).is_none(), "unknown without registration");
    assert_eq!(category(key), "Other");
    assert_eq!(title(key), key);
    let def = || SettingDef {
        key,
        kind: Kind::Bool,
        default: json!(true),
        description: "A toy.",
        title: "Enable toy",
        category: "Toy",
    };
    // A file with the key is invalid before registration and valid afterwards.
    let text = r#"{ "toy.enabled": false }"#;
    assert!(!Layer::parse(text, "t").1.is_empty());
    register_settings(vec![def()]);
    register_settings(vec![def()]); // twice: stays once
    let (layer, problems) = Layer::parse(text, "t");
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(layer.get(key), Some(&json!(false)));
    assert_eq!(title(key), "Enable toy");
    assert_eq!(category(key), "Toy");
    assert_eq!(schema().iter().filter(|d| d.key == key).count(), 1);
    // The registered default applies when no file sets it.
    assert_eq!(resolve_value(&[], key), json!(true));
    // Core keys cannot be overridden.
    register_settings(vec![SettingDef {
        key: "window.navigation",
        title: "Different",
        ..def()
    }]);
    assert_eq!(title("window.navigation"), "Navigation style");
}
