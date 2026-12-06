use std::collections::HashSet;

use kit_i18n::Language;
use kit_keymap::Keymap;

use super::menu::default_menus;
use super::*;

fn setup() -> Registry {
    register_catalogs();
    Registry::core()
}

#[test]
fn the_catalogs_are_in_step() {
    let problems = kit_i18n::check_parity(EN, DE);
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn command_ids_are_unique_and_follow_the_area_name_form() {
    let mut seen = HashSet::new();
    for def in CORE {
        assert!(seen.insert(def.id), "{} twice", def.id);
        let (area, name) = def.id.split_once('.').expect(def.id);
        assert!(!area.is_empty() && !name.is_empty(), "{}", def.id);
    }
}

#[test]
fn every_command_and_category_has_a_title_in_every_language() {
    let registry = setup();
    for def in registry.all() {
        for language in Language::ALL {
            assert!(
                kit_i18n::lookup(language, &def.title_key()).is_some(),
                "{} has no {language:?} title",
                def.id
            );
            assert!(
                kit_i18n::lookup(language, &def.category_key()).is_some(),
                "category {} has no {language:?} title",
                def.category
            );
        }
    }
}

#[test]
fn every_catalog_command_is_a_known_command() {
    let registry = setup();
    for key in kit_i18n::keys(Language::En) {
        if let Some(id) = key.strip_prefix("command.") {
            assert!(registry.contains(id), "{key} has no command");
        }
    }
}

#[test]
fn every_default_key_binding_runs_a_known_command() {
    let registry = setup();
    for command in Keymap::builtin().commands() {
        assert!(registry.contains(command), "{command} is not registered");
    }
}

#[test]
fn every_command_is_in_exactly_one_menu_and_every_menu_entry_is_known() {
    let registry = setup();
    let menus = default_menus();
    let mut counts = std::collections::HashMap::new();
    for menu in &menus {
        for id in menu.commands() {
            let def = registry.get(id).unwrap_or_else(|| panic!("{id} unknown"));
            assert_eq!(def.category, menu.id, "{id} is in the wrong menu");
            *counts.entry(id).or_insert(0) += 1;
        }
    }
    for def in registry.all() {
        assert_eq!(counts.get(def.id), Some(&1), "{} not in one menu", def.id);
    }
}

#[test]
fn menus_have_titles_and_do_not_start_or_end_with_a_separator() {
    setup();
    for menu in default_menus() {
        assert_ne!(menu.title_in(Language::De), format!("category.{}", menu.id));
        assert_ne!(menu.items.first(), Some(&menu::MenuItem::Separator));
        assert_ne!(menu.items.last(), Some(&menu::MenuItem::Separator));
    }
}

#[test]
fn infos_carry_the_translated_title_and_category() {
    let registry = setup();
    let infos = registry.infos_in(Language::De);
    let save = infos.iter().find(|i| i.id == "app.save").unwrap();
    assert_eq!(
        (save.title.as_str(), save.category.as_str()),
        ("Speichern", "Datei")
    );
    let en = registry.infos_in(Language::En);
    let save = en.iter().find(|i| i.id == "app.save").unwrap();
    assert_eq!(
        (save.title.as_str(), save.category.as_str()),
        ("Save", "File")
    );
}

#[test]
fn registering_adds_and_replaces_commands() {
    let mut registry = Registry::core();
    let n = registry.all().len();
    registry.register(&[CommandDef::new("report.export", "file")]);
    assert_eq!(registry.all().len(), n + 1);
    registry.register(&[CommandDef::new("app.save", "edit").toggle()]);
    assert_eq!(registry.all().len(), n + 1);
    let save = registry.get("app.save").unwrap();
    assert_eq!((save.category, save.toggle), ("edit", true));
    assert_eq!(registry.in_category("help").count(), 3);
}

#[test]
fn the_queue_hands_out_commands_in_order_once() {
    let mut queue = CommandQueue::default();
    assert!(queue.is_empty());
    queue.push("app.save");
    queue.push(String::from("app.quit"));
    assert_eq!(queue.drain(), ["app.save", "app.quit"]);
    assert!(queue.drain().is_empty());
}

#[test]
fn the_default_state_enables_everything_and_checks_nothing() {
    struct Plain;
    impl CommandState for Plain {}
    assert!(Plain.enabled("app.save"));
    assert_eq!(Plain.checked("app.toggleSidebar"), None);
}
