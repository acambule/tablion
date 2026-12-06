use super::*;

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kit-themes-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn builtin_themes_are_valid_without_problems() {
    let reg = ThemeRegistry::builtin();
    assert_eq!(reg.names(), ["Default Dark", "Default Light"]);
    assert_eq!(reg.default_for(ThemeKind::Dark).kind, ThemeKind::Dark);
    assert_eq!(reg.default_for(ThemeKind::Light).kind, ThemeKind::Light);
    assert!(reg.get(DEFAULT_THEME).is_some());
    for (id, text) in BUILTIN {
        let (_, problems) = Theme::parse(id, text, &mut |_| None).unwrap();
        assert!(problems.is_empty(), "{id}: {problems:?}");
    }
}

#[test]
fn themes_are_found_by_name_or_file_name_ignoring_case() {
    let reg = ThemeRegistry::builtin();
    assert!(reg.get("default dark").is_some());
    assert!(reg.get("DEFAULT-LIGHT").is_some());
    assert!(reg.get("does not exist").is_none());
    assert_eq!(
        reg.get_or_default("does not exist", ThemeKind::Light).name,
        "Default Light"
    );
}

#[test]
fn themes_dir_is_below_the_config_dir() {
    assert_eq!(
        themes_dir(Path::new("/cfg/demo")),
        PathBuf::from("/cfg/demo/themes")
    );
}

#[test]
fn user_themes_are_read_from_the_folder_and_problems_carry_the_file_name() {
    let dir = temp("load");
    std::fs::write(
        dir.join("solarized.json"),
        r##"{ "name": "Solarized", "type": "dark", "colors": { "panel.background": "#002b36" } }"##,
    )
    .unwrap();
    std::fs::write(dir.join("broken.json"), "{ not valid").unwrap();
    std::fs::write(
        dir.join("almost.jsonc"),
        r##"// ok
        { "name": "Almost", "colors": { "panel.background": "no-hex" } }"##,
    )
    .unwrap();
    std::fs::write(dir.join("note.txt"), "ignored").unwrap();
    let (reg, problems) = ThemeRegistry::with_user_dir(&dir);
    assert_eq!(
        reg.names(),
        ["Default Dark", "Default Light", "Almost", "Solarized"]
    );
    assert!(
        problems.iter().any(|p| p.starts_with("broken.json:")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.starts_with("almost.jsonc:") && p.contains("panel.background"))
    );
    assert_eq!(problems.len(), 2);
    assert_eq!(
        reg.get("solarized").unwrap().color("panel.background"),
        Some(egui::Color32::from_rgb(0x00, 0x2b, 0x36))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_user_theme_with_a_builtin_name_replaces_it_and_includes_resolve_next_to_the_file() {
    let dir = temp("replace");
    std::fs::write(
        dir.join("base.json"),
        r##"{ "type": "dark", "colors": { "foreground": "#abcdef" } }"##,
    )
    .unwrap();
    std::fs::write(
        dir.join("mine.json"),
        r##"{ "include": "./base.json", "name": "default dark" }"##,
    )
    .unwrap();
    let (reg, problems) = ThemeRegistry::with_user_dir(&dir);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(
        reg.themes()
            .iter()
            .filter(|t| t.name.eq_ignore_ascii_case("default dark"))
            .count(),
        1
    );
    assert_eq!(
        reg.get("default dark").unwrap().foreground(),
        egui::Color32::from_rgb(0xab, 0xcd, 0xef),
        "replaced, and the base was read"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_missing_folder_is_not_an_error_and_the_stamp_changes_with_the_files() {
    let (reg, problems) = ThemeRegistry::load(Some(Path::new("/does/not/exist")));
    assert_eq!(reg.themes().len(), 2);
    assert!(problems.is_empty());
    let dir = temp("stamp");
    let empty = dir_stamp(&dir);
    std::fs::write(dir.join("a.json"), "{}").unwrap();
    assert_ne!(dir_stamp(&dir), empty);
    let _ = std::fs::remove_dir_all(dir);
}
