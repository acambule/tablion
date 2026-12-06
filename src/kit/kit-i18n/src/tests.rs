use super::*;

#[test]
fn the_built_in_catalogs_are_in_step() {
    let problems = check_parity(
        include_str!("../catalogs/en.json"),
        include_str!("../catalogs/de.json"),
    );
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn a_key_is_translated_and_falls_back_to_english_then_to_the_key() {
    assert_eq!(t_in(Language::De, "common.cancel"), "Abbrechen");
    assert_eq!(t_in(Language::En, "common.cancel"), "Cancel");
    register(Language::En, r#"{ "test.only_english": "Only English" }"#).unwrap();
    assert_eq!(t_in(Language::De, "test.only_english"), "Only English");
    assert_eq!(t_in(Language::De, "test.unknown"), "test.unknown");
}

#[test]
fn placeholders_are_filled_in_and_unknown_ones_stay() {
    assert_eq!(
        tf_in(
            Language::De,
            "common.unsaved_changes",
            &[("name", "Hero.png")]
        ),
        "Hero.png hat ungespeicherte Änderungen."
    );
    assert_eq!(fill("{a} and {b}", &[("a", "1")]), "1 and {b}");
}

#[test]
fn registering_replaces_and_extends() {
    assert_eq!(register(Language::En, r#"{ "test.reg": "one" }"#), Ok(1));
    register(Language::En, "{ // comment\n \"test.reg\": \"two\", }").unwrap();
    assert_eq!(lookup(Language::En, "test.reg"), Some("two"));
    assert!(register(Language::En, r#"{ "k": 1 }"#).is_err());
    assert!(register(Language::En, "[]").is_err());
}

#[test]
fn parity_finds_missing_keys_empty_texts_and_different_placeholders() {
    let problems = check_parity(
        r#"{ "a": "x {n}", "b": "y", "c": "" }"#,
        r#"{ "a": "x", "c": "z", "d": "w" }"#,
    );
    assert_eq!(
        problems,
        vec![
            "\"a\" has different placeholders",
            "\"b\" is missing in the second catalog",
            "\"c\" is empty",
            "\"d\" is missing in the first catalog",
        ]
    );
    assert!(check_parity("{", "{}")[0].starts_with("unreadable catalog"));
}

#[test]
fn languages_are_found_by_code_setting_and_locale() {
    assert_eq!(Language::from_code(" DE "), Some(Language::De));
    assert_eq!(Language::from_code("fr"), None);
    assert_eq!(Language::from_setting("de"), Language::De);
    assert_eq!(Language::from_setting("klingon"), Language::En);
    assert_eq!(Language::from_locale("de_DE.UTF-8"), Language::De);
    assert_eq!(Language::from_locale("en_US.UTF-8"), Language::En);
    assert_eq!(Language::from_locale("C"), Language::En);
    assert_eq!(Language::from_locale(""), Language::En);
}

#[test]
fn the_current_language_switches_at_run_time() {
    // The only test that touches the global language.
    set_language(Language::De);
    assert_eq!(language(), Language::De);
    assert_eq!(t("common.close"), "Schließen");
    set_language(Language::En);
    assert_eq!(t("common.close"), "Close");
}
