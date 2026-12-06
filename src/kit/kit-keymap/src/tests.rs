use egui::{Key, Modifiers};

use crate::*;

/// One test registers bindings in the global registry (`Keymap::register_defaults`): tests that
/// compare against the built-in mapping read under this lock, the registering test writes.
static REGISTRY: std::sync::RwLock<()> = std::sync::RwLock::new(());

fn chord(s: &str) -> Chord {
    Chord::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
}

#[test]
fn chords_parse_and_print() {
    assert_eq!(
        chord("ctrl+shift+k"),
        Chord {
            key: Key::K,
            ctrl: true,
            shift: true,
            alt: false
        }
    );
    assert_eq!(
        chord("Ctrl+Shift+K"),
        chord("ctrl+shift+k"),
        "case does not matter"
    );
    assert_eq!(
        chord("strg+umschalt+k"),
        chord("ctrl+shift+k"),
        "German names"
    );
    assert_eq!(chord("shift+alt+up").storage(), "shift+alt+up");
    assert_eq!(
        chord("alt+shift+up").storage(),
        "shift+alt+up",
        "fixed order when storing"
    );
    assert_eq!(chord("ctrl++"), chord("ctrl+plus"), "Ctrl and plus");
    assert_eq!(chord("+"), Chord::new(Key::Plus));
    assert_eq!(chord("ctrl+shift++"), chord("ctrl+shift+plus"));
    assert_eq!(chord("ctrl+/").key, Key::Slash);
    assert_eq!(chord("ctrl+-").key, Key::Minus);
    assert_eq!(chord("ctrl+shift+backslash").key, Key::Backslash);
    assert_eq!(chord("ctrl+shift+\\").key, Key::Backslash);
    assert_eq!(chord("ctrl+shift+[").key, Key::OpenBracket);
    assert_eq!(chord("esc").key, Key::Escape);
    // German key names
    for (name, key) in [
        ("Rücktaste", Key::Backspace),
        ("Entf", Key::Delete),
        ("Pos1", Key::Home),
        ("Ende", Key::End),
        ("Leertaste", Key::Space),
        ("Einfg", Key::Insert),
        ("BildAuf", Key::PageUp),
        ("BildAb", Key::PageDown),
    ] {
        assert_eq!(
            chord(&format!("strg+{name}")),
            Chord {
                key,
                ctrl: true,
                shift: false,
                alt: false
            },
            "{name}"
        );
    }
    assert_eq!(chord("pageup").key, Key::PageUp);
    assert_eq!(chord("f1").key, Key::F1);
    assert_eq!(chord("ctrl+0").key, Key::Num0);
    // Display
    assert_eq!(chord("ctrl+shift+k").text(), "Ctrl+Shift+K");
    assert_eq!(chord("alt+up").caps(), ["Alt", "Up"]);
    assert_eq!(chord("backspace").text(), "Backspace");
    assert_eq!(chord("ctrl+minus").text(), "Ctrl+−");
    assert_eq!(chord("ctrl+plus").caps(), ["Ctrl", "+"]);
    assert_eq!(chord("home").text(), "Home");
    assert_eq!(chord("ctrl+7").text(), "Ctrl+7");
    assert_eq!(chord("f1").text(), "F1");
}

#[test]
fn chord_errors_are_helpful() {
    for bad in ["ctrl+", "ctrl+shift+xyz", "hyper+a", "", "ctrl+shift+"] {
        let err = Chord::parse(bad);
        assert!(err.is_err(), "{bad:?} should fail");
    }
    let e = Chord::parse("hyper+a").unwrap_err().to_string();
    assert!(e.contains("hyper") && e.contains("modifier"), "{e}");
    assert!(
        Chord::parse("ctrl+")
            .unwrap_err()
            .to_string()
            .contains("key is missing")
    );
    let e = Chord::parse("ctrl+blub").unwrap_err().to_string();
    assert!(e.contains("blub") && e.contains("key"), "{e}");
}

#[test]
fn every_key_survives_a_round_trip_through_its_name() {
    // Every key egui knows can be written and read back; names are unambiguous.
    let mut names = std::collections::HashSet::new();
    for &key in Key::ALL {
        let c = Chord {
            key,
            ctrl: true,
            shift: true,
            alt: true,
        };
        let s = c.storage();
        assert_eq!(Chord::parse(&s), Ok(c), "{key:?} → {s}");
        assert!(names.insert(s.clone()), "duplicate name {s}");
    }
}

#[test]
fn events_become_chords() {
    let m = Modifiers {
        shift: true,
        ..Modifiers::COMMAND
    };
    assert_eq!(Chord::from_event(Key::K, m), chord("ctrl+shift+k"));
    assert_eq!(
        Chord::from_event(Key::ArrowUp, Modifiers::ALT),
        chord("alt+up")
    );
    assert_eq!(Chord::from_event(Key::A, Modifiers::NONE), chord("a"));
    assert_eq!(chord("ctrl+shift+left").without_shift(), chord("ctrl+left"));
}

#[test]
fn builtin_keymap_is_valid_and_free_of_conflicts() {
    let map = Keymap::builtin();
    assert!(map.bindings().len() > 15);
    assert!(map.bindings().iter().all(|b| b.source == Source::Default));
    // `parse_defaults` rejects shortcuts bound twice; the built-in file passes.
    assert!(Keymap::parse_defaults(Keymap::builtin_json()).is_ok());
    let dup = r#"[{"key":"ctrl+z","command":"a"},{"key":"Ctrl+Z","command":"b"}]"#;
    let err = Keymap::parse_defaults(dup).unwrap_err();
    assert!(err.contains("entry 2") && err.contains("Ctrl+Z"), "{err}");
    assert!(Keymap::parse_defaults("not json").is_err());
    assert!(Keymap::parse_defaults(r#"[{"key":"ctrl+blub","command":"a"}]"#).is_err());
}

#[test]
fn lookup_and_bindings_for() {
    let map = Keymap::builtin();
    assert_eq!(
        map.lookup(&chord("ctrl+s")).map(|b| b.command.as_str()),
        Some("app.save")
    );
    assert_eq!(
        map.lookup(&chord("ctrl+shift+s"))
            .map(|b| b.command.as_str()),
        Some("app.saveAs")
    );
    assert_eq!(
        map.lookup(&chord("ctrl+alt+s")).map(|b| b.command.as_str()),
        Some("app.saveAll")
    );
    // Ctrl+K only starts the sequence Ctrl+K Ctrl+S, so it triggers nothing by itself
    assert!(map.lookup(&chord("ctrl+k")).is_none());
    assert_eq!(
        map.lookup_pair(&chord("ctrl+k"), &chord("ctrl+s"), &Context::new())
            .map(|b| b.command.as_str()),
        Some("app.showShortcuts")
    );
    let redo: Vec<String> = map
        .bindings_for("app.redo")
        .map(|b| b.chord.text())
        .collect();
    assert_eq!(redo, ["Ctrl+Y", "Ctrl+Shift+Z"]);
    assert!(map.bindings_for("does.not.exist").next().is_none());
    assert!(map.commands().contains("app.undo"));
}

#[test]
fn user_bindings_replace_add_and_remove() {
    let mut map = Keymap::builtin().clone();
    let errors = map.apply_user(
        r#"[
          { "key": "ctrl+s", "command": "app.saveAll" },
          { "key": "ctrl+shift+s", "command": "app.save" },
          { "key": "ctrl+z", "command": "-app.undo" },
          { "key": "ctrl+blub", "command": "x" },
          { "key": "ctrl+y", "command": "-does.not.exist" }
        ]"#,
    );
    // the faulty entry is reported, the others apply
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("entry 4"));
    // replaced: Ctrl+S now belongs to another command, and it is a user binding
    let b = map.lookup(&chord("ctrl+s")).unwrap();
    assert_eq!(
        (b.command.as_str(), b.source),
        ("app.saveAll", Source::User)
    );
    assert_eq!(
        map.bindings_for("app.save")
            .map(|b| b.chord.text())
            .collect::<Vec<_>>(),
        ["Ctrl+Shift+S"]
    );
    // removed: Ctrl+Z is free
    assert!(map.lookup(&chord("ctrl+z")).is_none());
    assert_eq!(map.bindings_for("app.undo").count(), 0);
    // `-` only removes what matches both shortcut and command
    assert!(map.lookup(&chord("ctrl+y")).is_some());
    // only the user bindings can be written out and read back
    let json = map.to_json(Some(Source::User));
    assert!(
        json.contains("ctrl+s") && json.contains("ctrl+shift+s") && !json.contains("ctrl+a"),
        "{json}"
    );
    let mut again = Keymap::builtin().clone();
    assert!(again.apply_user(&json).is_empty());
    assert_eq!(
        again.lookup(&chord("ctrl+s")).map(|b| b.command.as_str()),
        Some("app.saveAll")
    );
    // broken file
    assert!(
        map.clone()
            .apply_user("[ broken")
            .first()
            .is_some_and(|e| e.contains("not readable"))
    );
    // fields like `when` do not interfere
    assert!(
        map.clone()
            .apply_user(r#"[{"key":"f2","command":"x","when":"documentFocus"}]"#)
            .is_empty()
    );
}

#[test]
fn unknown_commands_are_dropped_with_a_message() {
    let mut map = Keymap::builtin().clone();
    map.apply_user(r#"[{"key":"f5","command":"does.not.exist"}]"#);
    let before = map.bindings().len();
    let msgs = map.retain_known(&|id| id != "does.not.exist");
    assert_eq!(msgs.len(), 1);
    assert!(msgs[0].contains("F5") && msgs[0].contains("does.not.exist"));
    assert_eq!(map.bindings().len(), before - 1);
    assert!(map.lookup(&chord("f5")).is_none());
}

#[test]
fn keybinding_files_may_contain_comments_and_trailing_commas() {
    let json = r#"[
      // this is what a comment looks like
      { "key": "ctrl+d", "command": "app.new" },   /* here too */
      { "key": "ctrl+n", "command": "-app.new" },
    ]"#;
    let mut map = Keymap::builtin().clone();
    assert!(map.apply_user(json).is_empty());
    assert_eq!(
        map.lookup(&chord("ctrl+d")).map(|b| b.command.as_str()),
        Some("app.new")
    );
    assert!(map.lookup(&chord("ctrl+n")).is_none());
    // The built-in file also has comments in its header and is read fine.
    assert!(Keymap::builtin_json().starts_with("//"));
    assert!(Keymap::parse_defaults(Keymap::builtin_json()).is_ok());
    // Errors point to the right line of the original file (comments shift nothing)
    let bad = "[\n  // comment with an Ümlaut\n  { \"key\": ctrl }\n]";
    let errors = map.apply_user(bad);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("line 3"), "{errors:?}");
}

// ---- Editing the file with custom bindings --------------------------------------

mod userfile_tests {
    use super::chord;
    use crate::userfile::{self, Displaced};
    use crate::*;
    use std::collections::HashMap;

    /// This is what the application's template looks like: comments and an empty array.
    const TEMPLATE: &str =
        "// Custom key bindings.\n// Example: { \"key\": \"ctrl+d\", \"command\": \"x\" }\n[\n]\n";

    fn bound(text: &str, key: &str) -> Option<String> {
        userfile::effective(text)
            .lookup(&chord(key))
            .map(|b| b.command.clone())
    }

    #[test]
    fn assigning_into_the_template_adds_an_entry_and_keeps_the_comments() {
        let out = userfile::assign(TEMPLATE, chord("ctrl+shift+o"), None, "app.open").unwrap();
        assert!(out.starts_with("// Custom key bindings.\n// Example:"));
        assert!(
            out.contains(r#"{ "key": "ctrl+shift+o", "command": "app.open" },"#),
            "{out}"
        );
        assert_eq!(bound(&out, "ctrl+shift+o").as_deref(), Some("app.open"));
        // the file stays readable and the default is untouched
        assert!(Keymap::builtin().lookup(&chord("ctrl+shift+o")).is_none());
        // a second entry goes behind it
        let out = userfile::assign(&out, chord("ctrl+shift+u"), None, "app.save").unwrap();
        assert_eq!(bound(&out, "ctrl+shift+o").as_deref(), Some("app.open"));
        assert_eq!(bound(&out, "ctrl+shift+u").as_deref(), Some("app.save"));
        assert!(out.find("ctrl+shift+o").unwrap() < out.find("ctrl+shift+u").unwrap());
    }

    #[test]
    fn assigning_a_used_chord_replaces_the_other_command_and_unassigning_frees_it() {
        // Ctrl+S belongs to app.save by default
        assert_eq!(bound(TEMPLATE, "ctrl+s").as_deref(), Some("app.save"));
        let out = userfile::assign(TEMPLATE, chord("ctrl+s"), None, "app.open").unwrap();
        assert_eq!(bound(&out, "ctrl+s").as_deref(), Some("app.open"));
        // Detach again: the shortcut is free (app.save does not silently get it back)
        let out = userfile::unassign(&out, chord("ctrl+s"), None, "app.open").unwrap();
        assert_eq!(bound(&out, "ctrl+s"), None);
    }

    #[test]
    fn assigning_the_default_chord_again_only_removes_the_entry_that_had_removed_it() {
        // Remove the default binding: an entry with "-"
        let off = userfile::unassign(TEMPLATE, chord("ctrl+s"), None, "app.save").unwrap();
        assert!(off.contains(r#""command": "-app.save""#), "{off}");
        assert_eq!(bound(&off, "ctrl+s"), None);
        // bind again: the entry disappears, no new one is added
        let on = userfile::assign(&off, chord("ctrl+s"), None, "app.save").unwrap();
        assert!(!on.contains("app.save"), "{on}");
        assert_eq!(bound(&on, "ctrl+s").as_deref(), Some("app.save"));
        assert_eq!(on, TEMPLATE, "exactly the initial state");
        // already the default binding without change: nothing to do
        assert_eq!(
            userfile::assign(TEMPLATE, chord("ctrl+s"), None, "app.save").unwrap(),
            TEMPLATE
        );
    }

    #[test]
    fn a_command_can_have_several_chords_and_each_can_be_removed() {
        let mut t = TEMPLATE.to_owned();
        t = userfile::assign(&t, chord("ctrl+alt+1"), None, "app.open").unwrap();
        t = userfile::assign(&t, chord("ctrl+alt+2"), None, "app.open").unwrap();
        let eff = userfile::effective(&t);
        let chords: Vec<String> = eff
            .bindings_for("app.open")
            .map(|b| b.chord.storage())
            .collect();
        assert!(
            chords.contains(&"ctrl+alt+1".to_owned()) && chords.contains(&"ctrl+alt+2".to_owned())
        );
        t = userfile::unassign(&t, chord("ctrl+alt+1"), None, "app.open").unwrap();
        assert_eq!(bound(&t, "ctrl+alt+1"), None);
        assert_eq!(bound(&t, "ctrl+alt+2").as_deref(), Some("app.open"));
    }

    #[test]
    fn resetting_a_command_deletes_its_entries_and_restores_its_default_chords() {
        // Ctrl+S was given to app.open (taking it from app.save) and app.save was moved to Ctrl+Alt+Y
        let mut t = userfile::assign(TEMPLATE, chord("ctrl+s"), None, "app.open").unwrap();
        t = userfile::assign(&t, chord("ctrl+alt+y"), None, "app.save").unwrap();
        assert_eq!(bound(&t, "ctrl+s").as_deref(), Some("app.open"));
        let (reset, displaced) = userfile::reset_command(&t, "app.save").unwrap();
        assert_eq!(
            bound(&reset, "ctrl+s").as_deref(),
            Some("app.save"),
            "default is back"
        );
        assert_eq!(
            bound(&reset, "ctrl+alt+y"),
            None,
            "the custom binding is gone"
        );
        assert_eq!(
            displaced,
            [Displaced {
                keys: Keys::single(chord("ctrl+s")),
                when: None,
                command: "app.open".into()
            }],
            "app.open lost Ctrl+S in the process"
        );
        assert!(!userfile::is_customized(&reset, "app.save"));
        // an untouched command stays untouched
        let (same, none) = userfile::reset_command(TEMPLATE, "app.save").unwrap();
        assert_eq!(same, TEMPLATE);
        assert!(none.is_empty());
    }

    #[test]
    fn resetting_everything_deletes_all_entries_but_not_the_comments() {
        let _registry = crate::tests::REGISTRY
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let mut t = userfile::assign(TEMPLATE, chord("ctrl+alt+1"), None, "app.open").unwrap();
        t = userfile::unassign(&t, chord("ctrl+s"), None, "app.save").unwrap();
        let out = userfile::reset_all(&t).unwrap();
        assert!(out.contains("// Example:"), "comments stay");
        assert_eq!(userfile::effective(&out), Keymap::builtin().clone());
        assert!(out.contains('['));
    }

    #[test]
    fn comments_and_neighbouring_entries_survive_edits() {
        let file = "// Head\n[\n  // my bindings\n  { \"key\": \"ctrl+alt+1\", \"command\": \"app.open\" }, // one\n  { \"key\": \"ctrl+alt+2\", \"command\": \"app.save\" }, // two\n  /* Block */ { \"key\": \"ctrl+alt+3\", \"command\": \"app.quit\" },\n]\n// End\n";
        // delete the middle entry: its line with its comment disappears, the rest stays
        let out = userfile::unassign(file, chord("ctrl+alt+2"), None, "app.save").unwrap();
        assert!(!out.contains("two"), "{out}");
        for keep in [
            "// Head",
            "// my bindings",
            "// one",
            "/* Block */",
            "// End",
            "ctrl+alt+1",
            "ctrl+alt+3",
        ] {
            assert!(out.contains(keep), "{keep} is missing in:\n{out}");
        }
        assert_eq!(bound(&out, "ctrl+alt+1").as_deref(), Some("app.open"));
        assert_eq!(bound(&out, "ctrl+alt+3").as_deref(), Some("app.quit"));
        // new entry: behind the last one, comments stay in place
        let out = userfile::assign(file, chord("ctrl+alt+4"), None, "app.new").unwrap();
        assert!(out.ends_with("]\n// End\n"));
        assert_eq!(bound(&out, "ctrl+alt+4").as_deref(), Some("app.new"));
        assert!(out.find("ctrl+alt+3").unwrap() < out.find("ctrl+alt+4").unwrap());
        for keep in ["// one", "// two", "/* Block */"] {
            assert!(out.contains(keep), "{keep} is missing");
        }
    }

    #[test]
    fn arrays_without_trailing_commas_or_on_one_line_are_edited_correctly() {
        let file = "[\n  { \"key\": \"ctrl+alt+1\", \"command\": \"app.open\" }\n]\n";
        let out = userfile::assign(file, chord("ctrl+alt+2"), None, "app.save").unwrap();
        assert_eq!(bound(&out, "ctrl+alt+1").as_deref(), Some("app.open"));
        assert_eq!(bound(&out, "ctrl+alt+2").as_deref(), Some("app.save"));
        let one = "[ { \"key\": \"ctrl+alt+1\", \"command\": \"app.open\" } ]";
        let out = userfile::assign(one, chord("ctrl+alt+2"), None, "app.save").unwrap();
        assert!(!out.contains('\n'), "stays on one line: {out}");
        assert_eq!(bound(&out, "ctrl+alt+1").as_deref(), Some("app.open"));
        assert_eq!(bound(&out, "ctrl+alt+2").as_deref(), Some("app.save"));
        let out = userfile::unassign(&out, chord("ctrl+alt+1"), None, "app.open").unwrap();
        assert_eq!(bound(&out, "ctrl+alt+1"), None);
        assert_eq!(bound(&out, "ctrl+alt+2").as_deref(), Some("app.save"));
        // empty array on one line
        let out = userfile::assign("[]", chord("ctrl+alt+1"), None, "app.open").unwrap();
        assert_eq!(bound(&out, "ctrl+alt+1").as_deref(), Some("app.open"));
        let out = userfile::assign("[ ]\n", chord("ctrl+alt+1"), None, "app.open").unwrap();
        assert_eq!(bound(&out, "ctrl+alt+1").as_deref(), Some("app.open"));
    }

    #[test]
    fn unreadable_entries_are_left_alone_and_broken_files_are_errors() {
        let file = "[\n  { \"key\": \"ctrl+blub\", \"command\": \"x\" },\n  { \"only\": \"nonsense\" },\n  { \"key\": \"ctrl+alt+1\", \"command\": \"app.open\" }\n]\n";
        let out = userfile::unassign(file, chord("ctrl+alt+1"), None, "app.open").unwrap();
        assert!(
            out.contains("ctrl+blub") && out.contains("nonsense"),
            "{out}"
        );
        assert_eq!(bound(&out, "ctrl+alt+1"), None);
        for bad in ["", "{}", "[ { \"key\": ", "not json"] {
            assert!(
                userfile::assign(bad, chord("ctrl+alt+1"), None, "x").is_err(),
                "{bad:?}"
            );
            assert!(userfile::unassign(bad, chord("ctrl+alt+1"), None, "x").is_err());
            assert!(userfile::reset_command(bad, "x").is_err());
            assert!(userfile::reset_all(bad).is_err());
        }
        assert!(!userfile::is_customized("broken", "app.open"));
    }

    #[test]
    fn conflicts_name_the_other_command_but_not_the_command_itself() {
        let map = Keymap::builtin();
        assert_eq!(
            userfile::conflict(map, chord("ctrl+s"), None, "app.open"),
            Some("app.save")
        );
        assert_eq!(
            userfile::conflict(map, chord("ctrl+s"), None, "app.save"),
            None
        );
        assert_eq!(
            userfile::conflict(map, chord("ctrl+alt+9"), None, "app.open"),
            None
        );
    }

    #[test]
    fn reserved_chords_are_refused_with_a_reason() {
        for key in ["a", "z", "1", "/", "space", "shift+a", "shift+1", ","] {
            assert!(
                chord(key).reserved_reason().is_some(),
                "{key} triggers while typing"
            );
        }
        for key in ["ctrl+c", "ctrl+x", "ctrl+v", "escape"] {
            assert!(chord(key).reserved_reason().is_some(), "{key} is reserved");
        }
        for key in [
            "ctrl+a",
            "alt+a",
            "ctrl+shift+c",
            "f1",
            "f12",
            "enter",
            "tab",
            "up",
            "home",
            "delete",
            "shift+f3",
            "ctrl+alt+1",
            "alt+z",
            "shift+enter",
            "backspace",
            "ctrl+/",
            "ctrl+space",
        ] {
            assert!(chord(key).reserved_reason().is_none(), "{key} is allowed");
        }
        // Default bindings do not violate the rule
        for b in Keymap::builtin().bindings() {
            // Esc may be bound by default, it just cannot be assigned anew
            if b.chord.key == egui::Key::Escape {
                continue;
            }
            assert!(b.chord.reserved_reason().is_none(), "{}", b.chord.text());
        }
    }

    /// Arbitrary sequences of assigning and detaching always lead to the mapping that a simple
    /// model predicts; the file stays readable.
    #[test]
    fn random_sequences_of_edits_match_a_simple_model() {
        let chords: Vec<Chord> = [
            "ctrl+s",
            "ctrl+n",
            "ctrl+q",
            "ctrl+alt+1",
            "ctrl+alt+2",
            "ctrl+alt+3",
            "f1",
            "ctrl+d",
        ]
        .iter()
        .map(|s| chord(s))
        .collect();
        let commands = ["app.save", "app.open", "app.quit", "app.new", "doc.undo"];
        let mut model: HashMap<Chord, String> = chords
            .iter()
            .filter_map(|c| Keymap::builtin().lookup(c).map(|b| (*c, b.command.clone())))
            .collect();
        let mut text = TEMPLATE.to_owned();
        let mut seed = 12345u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % n
        };
        for step in 0..400 {
            let c = chords[next(chords.len())];
            let cmd = commands[next(commands.len())];
            match next(3) {
                0 | 1 => {
                    text = userfile::assign(&text, c, None, cmd).unwrap();
                    model.insert(c, cmd.to_owned());
                }
                _ => {
                    if model.get(&c).map(String::as_str) == Some(cmd) {
                        text = userfile::unassign(&text, c, None, cmd).unwrap();
                        model.remove(&c);
                    }
                }
            }
            let eff = userfile::effective(&text);
            for ch in &chords {
                assert_eq!(
                    eff.lookup(ch).map(|b| b.command.clone()),
                    model.get(ch).cloned(),
                    "step {step}, {} in:\n{text}",
                    ch.text()
                );
            }
        }
        // finally: reset everything
        let _registry = crate::tests::REGISTRY
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let text = userfile::reset_all(&text).unwrap();
        assert_eq!(userfile::effective(&text), Keymap::builtin().clone());
    }
}

mod when_tests {
    use crate::*;

    fn chord(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    fn w(s: &str) -> When {
        When::parse(s).unwrap()
    }

    fn ctx(names: &[&str]) -> Context {
        names.iter().fold(Context::new(), |c, n| c.with(n))
    }

    #[test]
    fn conditions_are_parsed_and_evaluated() {
        assert!(w("sidebarFocus").eval(&ctx(&["sidebarFocus"])));
        assert!(!w("sidebarFocus").eval(&ctx(&[])));
        assert!(w("!panelFocus").eval(&ctx(&[])));
        assert!(w("a && !b").eval(&ctx(&["a"])));
        assert!(!w("a && !b").eval(&ctx(&["a", "b"])));
        assert!(
            w("a || b && c").eval(&ctx(&["a"])),
            "&& binds stronger than ||"
        );
        assert!(!w("(a || b) && c").eval(&ctx(&["a"])));
        assert!(w("  documentFocus  ").eval(&ctx(&["documentFocus"])));
        assert_eq!(w("  a &&  b ").text(), "a &&  b");
    }

    #[test]
    fn bad_conditions_are_refused_with_a_reason() {
        for bad in ["", "&&", "a &&", "(a", "a b", "a & b", "!", "a)"] {
            assert!(When::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn different_focus_areas_never_overlap_but_open_ones_do() {
        let e = w("sidebarFocus");
        let d = w("documentFocus");
        assert!(!overlap(Some(&e), Some(&d)));
        assert!(overlap(Some(&e), Some(&e)));
        assert!(overlap(Some(&e), None));
        assert!(overlap(None, None));
        assert!(overlap(Some(&w("!documentFocus")), Some(&e)));
        assert!(!overlap(Some(&w("!documentFocus")), Some(&d)));
        assert!(
            overlap(Some(&w("x")), Some(&e)),
            "free names can hold at the same time"
        );
        assert!(!overlap(Some(&w("x && !x")), None));
    }

    const FILE: &str = r#"[
  { "key": "ctrl+n", "command": "app.new" },
  { "key": "ctrl+n", "command": "sidebar.newFile", "when": "sidebarFocus" },
  { "key": "delete", "command": "doc.deleteRight" },
  { "key": "delete", "command": "sidebar.delete", "when": "sidebarFocus" }
]"#;

    #[test]
    fn the_matching_binding_wins_by_context() {
        let map = Keymap::parse_defaults(FILE).unwrap();
        let name = |c: &str, names: &[&str]| {
            map.lookup_in(&chord(c), &ctx(names))
                .map(|b| b.command.as_str())
        };
        assert_eq!(name("ctrl+n", &[]), Some("app.new"));
        assert_eq!(name("ctrl+n", &["documentFocus"]), Some("app.new"));
        assert_eq!(name("ctrl+n", &["sidebarFocus"]), Some("sidebar.newFile"));
        assert_eq!(name("delete", &["sidebarFocus"]), Some("sidebar.delete"));
        assert_eq!(name("delete", &["documentFocus"]), Some("doc.deleteRight"));
        assert_eq!(map.lookup(&chord("ctrl+n")).unwrap().command, "app.new");
    }

    #[test]
    fn the_same_key_with_the_same_condition_is_a_mistake_in_the_defaults() {
        let dup = r#"[{"key":"a","command":"x","when":"p"},{"key":"a","command":"y","when":"p"}]"#;
        assert!(Keymap::parse_defaults(dup).is_err());
        assert!(Keymap::parse_defaults(r#"[{"key":"a","command":"x","when":"p &&"}]"#).is_err());
    }

    #[test]
    fn user_entries_replace_only_the_same_condition() {
        let mut map = Keymap::parse_defaults(FILE).unwrap();
        let errors = map.apply_user(r#"[{ "key": "ctrl+n", "command": "app.open" }]"#);
        assert!(errors.is_empty());
        let in_sidebar = map
            .lookup_in(&chord("ctrl+n"), &ctx(&["sidebarFocus"]))
            .unwrap();
        assert_eq!(
            in_sidebar.command, "app.open",
            "the later one without a condition wins"
        );
        map.apply_user(
            r#"[{ "key": "ctrl+n", "command": "sidebar.newFile", "when": "sidebarFocus" }]"#,
        );
        assert_eq!(
            map.lookup_in(&chord("ctrl+n"), &ctx(&["sidebarFocus"]))
                .unwrap()
                .command,
            "sidebar.newFile"
        );
        assert_eq!(map.lookup(&chord("ctrl+n")).unwrap().command, "app.open");
    }

    #[test]
    fn a_removal_without_condition_removes_the_key_everywhere_with_one_only_there() {
        let mut map = Keymap::parse_defaults(FILE).unwrap();
        map.apply_user(
            r#"[{ "key": "ctrl+n", "command": "-sidebar.newFile", "when": "documentFocus" }]"#,
        );
        assert!(
            map.bindings_for("sidebar.newFile").next().is_some(),
            "different condition: stays"
        );
        map.apply_user(r#"[{ "key": "ctrl+n", "command": "-sidebar.newFile" }]"#);
        assert!(map.bindings_for("sidebar.newFile").next().is_none());
        assert!(map.bindings_for("app.new").next().is_some());
    }

    #[test]
    fn writing_and_reading_a_conditional_entry_round_trips() {
        let text = "[\n  // custom\n]";
        let when = w("sidebarFocus");
        let out = userfile::assign(
            text,
            chord("ctrl+shift+d"),
            Some(&when),
            "sidebar.duplicate",
        )
        .unwrap();
        assert!(
            out.contains("// custom") && out.contains(r#""when": "sidebarFocus""#),
            "{out}"
        );
        let map = userfile::effective(&out);
        assert_eq!(
            map.lookup_in(&chord("ctrl+shift+d"), &ctx(&["sidebarFocus"]))
                .unwrap()
                .command,
            "sidebar.duplicate"
        );
        assert!(
            map.lookup(&chord("ctrl+shift+d"))
                .is_none_or(|b| b.command != "sidebar.duplicate")
        );
        let json = map.to_json(Some(Source::User));
        assert!(json.contains("sidebarFocus"));
        let back = userfile::unassign(
            &out,
            chord("ctrl+shift+d"),
            Some(&when),
            "sidebar.duplicate",
        )
        .unwrap();
        assert!(!back.contains("sidebar.duplicate"));
    }

    #[test]
    fn conflicts_only_count_where_the_contexts_overlap() {
        let map = Keymap::parse_defaults(FILE).unwrap();
        let e = w("sidebarFocus");
        let d = w("documentFocus");
        assert_eq!(
            userfile::conflict(&map, chord("ctrl+n"), Some(&d), "app.x"),
            Some("app.new")
        );
        assert_eq!(
            userfile::conflict(&map, chord("delete"), Some(&d), "app.x"),
            Some("doc.deleteRight")
        );
        assert_eq!(
            userfile::conflict(&map, chord("ctrl+n"), Some(&e), "sidebar.newFile"),
            Some("app.new")
        );
        let only = Keymap::parse_defaults(
            r#"[{"key":"f2","command":"sidebar.rename","when":"sidebarFocus"}]"#,
        )
        .unwrap();
        assert_eq!(
            userfile::conflict(&only, chord("f2"), Some(&d), "doc.x"),
            None
        );
        assert_eq!(
            userfile::conflict(&only, chord("f2"), Some(&e), "sidebar.rename"),
            None
        );
    }
}

#[test]
fn an_edition_registers_default_bindings_behind_the_core_ones() {
    let _registry = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
    let core = Keymap::builtin().bindings().len();
    Keymap::register_defaults(r#"[ { "key": "ctrl+alt+shift+8", "command": "toy.run" } ]"#);
    Keymap::register_defaults(r#"[ { "key": "ctrl+alt+shift+8", "command": "toy.run" } ]"#);
    let map = Keymap::builtin();
    assert_eq!(
        map.bindings().len(),
        core + 1,
        "registered twice counts once"
    );
    let b = map.bindings().last().unwrap();
    assert_eq!(b.command, "toy.run");
    assert_eq!(b.source, Source::Default);
}

mod layout_tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::*;

    static N: AtomicUsize = AtomicUsize::new(0);

    fn dir(name: &str) -> PathBuf {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!("kit-layouts-{}-{n}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, text: &str) {
        std::fs::write(path, text).unwrap();
    }

    fn chord(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    fn layout(id: &str, json: &str) -> Layout {
        Layout::parse(id, json, LayoutSource::Builtin).unwrap_or_else(|e| panic!("{id}: {e}"))
    }

    fn base() -> Keymap {
        Keymap::parse_defaults(
            r#"[
                { "key": "ctrl+s", "command": "app.save" },
                { "key": "f5", "command": "app.refresh" },
                { "key": "ctrl+n", "command": "app.new" },
                { "key": "ctrl+n", "command": "sidebar.newFile", "when": "sidebarFocus" }
            ]"#,
        )
        .unwrap()
    }

    fn command_of(map: &Keymap, key: &str) -> Option<String> {
        map.lookup(&chord(key)).map(|b| b.command.clone())
    }

    #[test]
    fn a_layout_has_a_name_a_description_and_entries() {
        let l = layout(
            "compact",
            r#"{ // comments are allowed
                "name": "Compact", "description": "Shortcuts for small keyboards",
                "keybindings": [ { "key": "f9", "command": "app.run" } ] }"#,
        );
        assert_eq!((l.id.as_str(), l.name.as_str()), ("compact", "Compact"));
        assert_eq!(l.description, "Shortcuts for small keyboards");
        assert_eq!(
            (l.extends.as_deref(), l.entry_count(), l.is_user()),
            (None, 1, false)
        );
        // Without a name, the identifier is used.
        assert_eq!(layout("mix", r#"{ "keybindings": [] }"#).name, "mix");
    }

    #[test]
    fn a_layout_that_cannot_be_read_says_what_is_wrong() {
        let parse =
            |id: &str, json: &str| Layout::parse(id, json, LayoutSource::Builtin).unwrap_err();
        assert!(parse("a", "broken").contains("not readable"));
        assert!(
            parse("a", "[]").contains("object"),
            "a list alone is not a layout file"
        );
        assert!(parse("a", r#"{ "name": "A" }"#).contains("keybindings"));
        assert!(
            parse(
                "a",
                r#"{ "keybindings": [ { "key": "strg+x+y", "command": "c" } ] }"#
            )
            .contains("entry 1")
        );
        assert!(
            parse(
                "a",
                r#"{ "keybindings": [ { "key": "f1", "command": "-" } ] }"#
            )
            .contains("no command")
        );
        assert!(
            parse(
                "a",
                r#"{ "keybindings": [ { "key": "f1", "command": "c", "when": "(" } ] }"#
            )
            .contains("entry 1")
        );
        assert!(parse("Upper", r#"{ "keybindings": [] }"#).contains("identifier"));
        assert!(parse("a", r#"{ "extends": "a", "keybindings": [] }"#).contains("itself"));
        assert!(parse("a", r#"{ "name": 3, "keybindings": [] }"#).contains("string"));
    }

    #[test]
    fn a_layout_replaces_adds_and_removes_on_top_of_the_base() {
        let l = layout(
            "x",
            r#"{ "keybindings": [
                { "key": "f9", "command": "app.save" },
                { "key": "f5", "command": "-app.refresh" },
                { "key": "ctrl+n", "command": "app.open" }
            ] }"#,
        );
        let (map, problems) = Keymap::with_layout(&base(), &[l], "x").unwrap();
        assert!(problems.is_empty());
        assert_eq!(command_of(&map, "f9").as_deref(), Some("app.save"));
        assert_eq!(command_of(&map, "f5"), None, "removed");
        assert_eq!(
            command_of(&map, "ctrl+n").as_deref(),
            Some("app.open"),
            "replaced"
        );
        assert_eq!(
            command_of(&map, "ctrl+s").as_deref(),
            Some("app.save"),
            "the base stays"
        );
        // As in the user's file, of several matching bindings the last one entered wins: a binding
        // without a condition from the layout also beats the one for the sidebar. A layout that
        // replaces a shortcut everywhere therefore has to enter the sidebar binding again itself.
        let sidebar = Context::new().with("sidebarFocus");
        assert_eq!(
            map.lookup_in(&chord("ctrl+n"), &sidebar).unwrap().command,
            "app.open"
        );
    }

    #[test]
    fn layout_bindings_count_as_defaults_not_as_the_users_own() {
        let l = layout(
            "x",
            r#"{ "keybindings": [ { "key": "f9", "command": "app.run" } ] }"#,
        );
        let (mut map, _) = Keymap::with_layout(&base(), &[l], "x").unwrap();
        assert_eq!(map.lookup(&chord("f9")).unwrap().source, Source::Default);
        // The user's file on top is `User` and wins.
        map.apply_user(r#"[ { "key": "f9", "command": "app.debug" } ]"#);
        let b = map.lookup(&chord("f9")).unwrap();
        assert_eq!((b.command.as_str(), b.source), ("app.debug", Source::User));
    }

    #[test]
    fn extends_applies_the_parent_first_and_the_child_wins() {
        let parent = layout(
            "parent",
            r#"{ "keybindings": [ { "key": "f9", "command": "app.run" }, { "key": "f8", "command": "app.stepOver" } ] }"#,
        );
        let child = layout(
            "child",
            r#"{ "extends": "parent", "keybindings": [ { "key": "f9", "command": "app.debug" } ] }"#,
        );
        let (map, _) = Keymap::with_layout(&base(), &[child, parent], "child").unwrap();
        assert_eq!(
            command_of(&map, "f9").as_deref(),
            Some("app.debug"),
            "the child wins"
        );
        assert_eq!(
            command_of(&map, "f8").as_deref(),
            Some("app.stepOver"),
            "from the parent layout"
        );
    }

    #[test]
    fn unknown_or_circular_layouts_are_errors_with_a_reason() {
        let a = layout("a", r#"{ "extends": "b", "keybindings": [] }"#);
        let b = layout("b", r#"{ "extends": "a", "keybindings": [] }"#);
        let err = Keymap::with_layout(&base(), &[a.clone(), b], "a").unwrap_err();
        assert!(err.contains("a -> b -> a"), "{err}");
        let err = Keymap::with_layout(&base(), std::slice::from_ref(&a), "a").unwrap_err();
        assert!(err.contains("extends \"b\", which does not exist"), "{err}");
        let err = Keymap::with_layout(&base(), &[a], "nix").unwrap_err();
        assert!(err.contains("\"nix\" does not exist"), "{err}");
    }

    #[test]
    fn commands_that_do_not_exist_yet_are_skipped_quietly() {
        let l = layout(
            "x",
            r#"{ "keybindings": [
                { "key": "f9", "command": "app.run" },
                { "key": "f8", "command": "debug.stepOver" }
            ] }"#,
        );
        let (mut map, problems) = Keymap::with_layout(&base(), &[l], "x").unwrap();
        assert!(
            problems.is_empty(),
            "the layout knows commands of later stages"
        );
        let skipped = map.retain_known_quiet(&|c| c != "debug.stepOver");
        assert_eq!(skipped, 1);
        assert_eq!(command_of(&map, "f8"), None);
        assert_eq!(command_of(&map, "f9").as_deref(), Some("app.run"));
    }

    #[test]
    fn own_layouts_are_read_from_a_folder_and_bad_ones_are_reported() {
        let d = dir("own");
        write(
            &d.join("mine.json"),
            r#"{ "name": "My Layout", "extends": "default", "keybindings": [ { "key": "f9", "command": "app.run" } ] }"#,
        );
        write(&d.join("broken.json"), "{ not json");
        write(&d.join("compact.json"), r#"{ "keybindings": [] }"#);
        write(&d.join("Upper.json"), r#"{ "keybindings": [] }"#);
        write(&d.join("note.txt"), "does not belong");
        let (layouts, problems) = load_user_layouts(&d, &["default", "compact"]);
        assert_eq!(layouts.len(), 1);
        let l = &layouts[0];
        assert_eq!(
            (l.id.as_str(), l.name.as_str(), l.extends.as_deref()),
            ("mine", "My Layout", Some("default"))
        );
        assert!(l.is_user());
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems.iter().any(|p| p.starts_with("broken.json")));
        assert!(
            problems
                .iter()
                .any(|p| p.contains("compact.json") && p.contains("already exists"))
        );
        assert!(
            problems
                .iter()
                .any(|p| p.starts_with("Upper.json") && p.contains("identifier"))
        );
        // A folder that does not exist is not an error.
        let (none, problems) = load_user_layouts(&d.join("missing"), &[]);
        assert!(none.is_empty() && problems.is_empty());
    }

    #[test]
    fn the_file_text_of_a_layout_reads_back_the_same() {
        let text = Layout::to_file_text(
            "My Layout",
            "For trying out",
            Some("compact"),
            r#"[{"key":"f9","command":"app.run"},{"key":"f5","command":"-app.refresh","when":"documentFocus"}]"#,
        );
        let l = Layout::parse("mine", &text, LayoutSource::Builtin).unwrap();
        assert_eq!(
            (l.name.as_str(), l.description.as_str()),
            ("My Layout", "For trying out")
        );
        assert_eq!(
            (l.extends.as_deref(), l.entry_count()),
            (Some("compact"), 2)
        );
        let bare = Layout::to_file_text("A", "", None, "[]");
        assert!(!bare.contains("description") && !bare.contains("extends"));
        assert!(text.ends_with('\n'));
    }
}

mod layout_base_tests {
    use crate::*;

    fn chord(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    /// A base as a layout provides it: F9 runs, F5 does not.
    fn layout_base() -> Keymap {
        Keymap::parse_defaults(
            r#"[ { "key": "f9", "command": "app.run" }, { "key": "ctrl+s", "command": "app.save" } ]"#,
        )
        .unwrap()
    }

    #[test]
    fn the_builtin_layouts_are_valid_and_kit_is_the_unchanged_base() {
        let layouts = builtin_layouts();
        assert_eq!(layouts.len(), 1, "exactly one built-in layout");
        let base = layouts.iter().find(|l| l.id == "default").unwrap();
        assert_eq!(
            (
                base.name.as_str(),
                base.entry_count(),
                base.extends.as_deref()
            ),
            ("Default", 0, None)
        );
        let (map, problems) = Keymap::with_layout(Keymap::builtin(), &layouts, "default").unwrap();
        assert!(problems.is_empty());
        assert_eq!(&map, Keymap::builtin(), "default does not change the base");
        for l in &layouts {
            assert!(valid_id(&l.id));
            Keymap::with_layout(Keymap::builtin(), &layouts, &l.id)
                .unwrap_or_else(|e| panic!("{}: {e}", l.id));
        }
    }

    #[test]
    fn user_entries_work_on_the_base_of_the_layout() {
        let base = layout_base();
        // In the layout F9 belongs to running: it is already bound, so there is no entry.
        let text = userfile::assign_on(&base, "[]", chord("f9"), None, "app.run").unwrap();
        assert!(!text.contains("f9"), "{text}");
        // A shortcut that the layout binds differently gets an entry.
        let text = userfile::assign_on(&base, "[]", chord("f9"), None, "app.debug").unwrap();
        assert!(text.contains("app.debug"));
        assert_eq!(
            userfile::effective_on(&base, &text)
                .lookup(&chord("f9"))
                .unwrap()
                .command,
            "app.debug"
        );
        // Detaching: the layout's shortcut gets an entry with "-".
        let text = userfile::unassign_on(&base, "[]", chord("f9"), None, "app.run").unwrap();
        assert!(text.contains("-app.run"));
        assert!(
            userfile::effective_on(&base, &text)
                .lookup(&chord("f9"))
                .is_none()
        );
    }

    #[test]
    fn reset_goes_back_to_the_layout_not_to_the_core_default() {
        let base = layout_base();
        // The user moved F9 elsewhere and entered F10 for app.run.
        let text = r#"[
            { "key": "f9", "command": "app.debug" },
            { "key": "f10", "command": "app.run" }
        ]"#;
        let (reset, displaced) = userfile::reset_command_on(&base, text, "app.run").unwrap();
        assert!(!reset.contains("f10"), "the entry for app.run disappears");
        assert!(
            !reset.contains("app.debug"),
            "F9 belongs to app.run again per the layout: {reset}"
        );
        assert_eq!(displaced.len(), 1);
        assert_eq!(displaced[0].command, "app.debug");
        let map = userfile::effective_on(&base, &reset);
        assert_eq!(map.lookup(&chord("f9")).unwrap().command, "app.run");
        // Without the base (the core default) this shortcut would not exist.
        assert!(Keymap::builtin().lookup(&chord("f9")).is_none());
    }
}

mod sequence_tests {
    use crate::*;

    fn chord(s: &str) -> Chord {
        Chord::parse(s).unwrap()
    }

    fn keys(s: &str) -> Keys {
        Keys::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    fn map() -> Keymap {
        Keymap::parse_defaults(
            r#"[
                { "key": "ctrl+s", "command": "app.save" },
                { "key": "ctrl+k ctrl+c", "command": "doc.comment" },
                { "key": "ctrl+k ctrl+u", "command": "doc.uncomment" },
                { "key": "ctrl+k s", "command": "app.saveAll", "when": "documentFocus" },
                { "key": "ctrl+m ctrl+m", "command": "doc.fold" }
            ]"#,
        )
        .unwrap()
    }

    #[test]
    fn keys_are_one_or_two_strokes_written_with_spaces() {
        let k = keys("ctrl+k ctrl+c");
        assert_eq!(
            (k.first, k.second),
            (chord("ctrl+k"), Some(chord("ctrl+c")))
        );
        assert!(k.is_sequence());
        assert_eq!(
            (k.storage().as_str(), k.text().as_str()),
            ("ctrl+k ctrl+c", "Ctrl+K Ctrl+C")
        );
        assert_eq!(
            keys("  ctrl+k   s ").storage(),
            "ctrl+k s",
            "whitespace does not matter"
        );
        assert_eq!(k.cap_groups(), vec![vec!["Ctrl", "K"], vec!["Ctrl", "C"]]);
        assert_eq!(k.caps(), ["Ctrl", "K", "Ctrl", "C"]);
        let single = keys("f12");
        assert!(!single.is_sequence());
        assert_eq!(single, Keys::single(chord("f12")));
        assert_eq!(Keys::from(&chord("f12")), single);
        // There are at most two strokes.
        assert!(
            Keys::parse("ctrl+k ctrl+c ctrl+d")
                .unwrap_err()
                .0
                .contains("more than two")
        );
        assert!(Keys::parse("   ").is_err());
        assert!(
            Keys::parse("ctrl+k nix+x").is_err(),
            "every stroke is checked"
        );
    }

    #[test]
    fn the_rules_for_what_can_be_assigned_differ_for_the_two_strokes() {
        assert!(
            keys("ctrl+k s").reserved_reason().is_none(),
            "a letter as the second stroke is allowed"
        );
        assert!(
            keys("ctrl+k ctrl+c").reserved_reason().is_none(),
            "Ctrl+K Ctrl+C is the comment sequence; as the second stroke Ctrl+C belongs to the sequence"
        );
        assert!(
            keys("ctrl+k escape").reserved_reason().is_some(),
            "Esc cancels the sequence"
        );
        assert!(
            keys("ctrl+c ctrl+k").reserved_reason().is_some(),
            "as the first stroke Ctrl+C belongs to the clipboard"
        );
        assert!(
            keys("k ctrl+x").reserved_reason().is_some(),
            "the first stroke alone would trigger while typing"
        );
        assert!(keys("ctrl+k ctrl+u").reserved_reason().is_none());
    }

    #[test]
    fn a_single_stroke_lookup_ignores_sequences_and_pairs_are_found_in_their_context() {
        let m = map();
        assert!(
            m.lookup(&chord("ctrl+k")).is_none(),
            "Ctrl+K alone triggers nothing"
        );
        assert_eq!(m.lookup(&chord("ctrl+s")).unwrap().command, "app.save");
        let ctx = Context::new().with("documentFocus");
        let none = Context::new();
        assert!(m.starts_sequence(&chord("ctrl+k"), &none));
        assert!(!m.starts_sequence(&chord("ctrl+s"), &none));
        assert_eq!(
            m.lookup_pair(&chord("ctrl+k"), &chord("ctrl+c"), &none)
                .unwrap()
                .command,
            "doc.comment"
        );
        assert!(
            m.lookup_pair(&chord("ctrl+k"), &chord("s"), &none)
                .is_none(),
            "only applies in the canvas"
        );
        assert_eq!(
            m.lookup_pair(&chord("ctrl+k"), &chord("s"), &ctx)
                .unwrap()
                .command,
            "app.saveAll"
        );
        assert!(m.lookup_pair(&chord("ctrl+k"), &chord("x"), &ctx).is_none());
        let next: Vec<_> = m
            .continuations(&chord("ctrl+k"), &ctx)
            .into_iter()
            .map(|(c, id)| (c.storage(), id.to_owned()))
            .collect();
        assert_eq!(
            next,
            [
                ("ctrl+c".to_owned(), "doc.comment".to_owned()),
                ("ctrl+u".to_owned(), "doc.uncomment".to_owned()),
                ("s".to_owned(), "app.saveAll".to_owned())
            ]
        );
        assert_eq!(
            m.continuations(&chord("ctrl+k"), &none).len(),
            2,
            "two without a condition"
        );
    }

    #[test]
    fn the_sequence_goes_before_a_single_stroke_on_the_same_first_key() {
        let mut m = map();
        m.apply_user(r#"[ { "key": "ctrl+k", "command": "app.showShortcuts" } ]"#);
        let none = Context::new();
        assert!(
            m.starts_sequence(&chord("ctrl+k"), &none),
            "the sequence takes precedence"
        );
        assert_eq!(
            m.lookup(&chord("ctrl+k")).unwrap().command,
            "app.showShortcuts",
            "bound alone, but without effect"
        );
        // The check of the binding reports this as a conflict, in both directions.
        assert_eq!(
            m.clash_keys(&keys("ctrl+k"), None, "x").unwrap().command,
            "app.showShortcuts",
            "the same stroke"
        );
        assert!(
            m.clash_keys(&keys("ctrl+k"), None, "app.showShortcuts")
                .is_some(),
            "otherwise the sequences that begin with Ctrl+K"
        );
        assert!(
            m.clash_keys(&keys("ctrl+k ctrl+z"), None, "x").is_some(),
            "Ctrl+K is bound alone"
        );
        assert!(m.clash_keys(&keys("ctrl+j ctrl+z"), None, "x").is_none());
        assert!(
            m.clash_keys(&keys("ctrl+k ctrl+c"), None, "x").is_some(),
            "the same sequence"
        );
        let plain = map();
        assert!(
            plain
                .clash_keys(&keys("ctrl+k ctrl+c"), None, "doc.comment")
                .is_none(),
            "the command itself is no conflict"
        );
        // A sequence with a condition does not disturb a single stroke under another condition.
        let m = Keymap::parse_defaults(
            r#"[ { "key": "ctrl+k s", "command": "a", "when": "sidebarFocus" } ]"#,
        )
        .unwrap();
        assert!(
            m.clash_keys(
                &keys("ctrl+k"),
                Some(&When::parse("documentFocus").unwrap()),
                "b"
            )
            .is_none()
        );
    }

    #[test]
    fn user_entries_set_replace_and_remove_sequences() {
        let mut m = map();
        let errors = m.apply_user(
            r#"[
                { "key": "ctrl+k ctrl+c", "command": "doc.other" },
                { "key": "ctrl+k ctrl+u", "command": "-doc.uncomment" },
                { "key": "ctrl+k ctrl+x ctrl+y", "command": "bad" },
                { "key": "ctrl+m ctrl+m", "command": "-doc.fold" }
            ]"#,
        );
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("entry 3"));
        let none = Context::new();
        assert_eq!(
            m.lookup_pair(&chord("ctrl+k"), &chord("ctrl+c"), &none)
                .unwrap()
                .command,
            "doc.other"
        );
        assert_eq!(
            m.lookup_pair(&chord("ctrl+k"), &chord("ctrl+c"), &none)
                .unwrap()
                .source,
            Source::User
        );
        assert!(
            m.lookup_pair(&chord("ctrl+k"), &chord("ctrl+u"), &none)
                .is_none(),
            "entfernt"
        );
        assert!(
            m.lookup_pair(&chord("ctrl+m"), &chord("ctrl+m"), &none)
                .is_none()
        );
    }

    #[test]
    fn the_file_text_of_a_map_round_trips_with_sequences() {
        let m = map();
        let again = Keymap::parse_defaults(&m.to_json(None)).unwrap();
        assert_eq!(m.bindings().len(), again.bindings().len());
        for (a, b) in m.bindings().iter().zip(again.bindings()) {
            assert_eq!(
                (a.keys(), &a.command, &a.when),
                (b.keys(), &b.command, &b.when)
            );
        }
        assert!(m.to_json(None).contains("ctrl+k ctrl+c"));
        assert_eq!(
            m.bindings_for("doc.comment").next().unwrap().keys().text(),
            "Ctrl+K Ctrl+C"
        );
        // A duplicate in the default file is an error, for sequences too.
        let err = Keymap::parse_defaults(
            r#"[ { "key": "ctrl+k ctrl+c", "command": "a" }, { "key": "ctrl+k ctrl+c", "command": "b" } ]"#,
        )
        .unwrap_err();
        assert!(err.contains("already bound to a"), "{err}");
    }

    #[test]
    fn the_user_file_functions_work_with_sequences() {
        let base = map();
        let text = "[]";
        // Bind anew.
        let t = userfile::assign_on(&base, text, keys("ctrl+k ctrl+z"), None, "doc.x").unwrap();
        assert!(
            t.contains("\"ctrl+k ctrl+z\"") && t.contains("doc.x"),
            "{t}"
        );
        assert_eq!(
            userfile::effective_on(&base, &t)
                .lookup_pair(&chord("ctrl+k"), &chord("ctrl+z"), &Context::new())
                .unwrap()
                .command,
            "doc.x"
        );
        // The same sequence again for the same command: nothing new.
        let same =
            userfile::assign_on(&base, "[]", keys("ctrl+k ctrl+c"), None, "doc.comment").unwrap();
        assert!(!same.contains("ctrl+k"), "{same}");
        // Detach: the sequence of the base gets an entry with "-".
        let t =
            userfile::unassign_on(&base, "[]", keys("ctrl+k ctrl+c"), None, "doc.comment").unwrap();
        assert!(t.contains("-doc.comment"), "{t}");
        assert!(
            userfile::effective_on(&base, &t)
                .lookup_pair(&chord("ctrl+k"), &chord("ctrl+c"), &Context::new())
                .is_none()
        );
        // Resetting brings it back.
        let (reset, displaced) = userfile::reset_command_on(&base, &t, "doc.comment").unwrap();
        assert!(!reset.contains("doc.comment") && displaced.is_empty());
        // Conflict with a prefix.
        assert!(
            userfile::conflict(&base, chord("ctrl+k"), None, "x").is_some(),
            "Ctrl+K begins sequences"
        );
        assert!(userfile::conflict(&base, keys("ctrl+j ctrl+j"), None, "x").is_none());
        assert_eq!(
            userfile::entry_count(
                &userfile::assign_on(&base, "[]", keys("ctrl+k ctrl+z"), None, "doc.x").unwrap()
            ),
            1
        );
    }
}
