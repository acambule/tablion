use std::path::PathBuf;

use super::*;

fn vars(pairs: &[(&str, &str)]) -> Vars {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kit-templates-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn simple(id: &str, files: &[(&str, &str)]) -> Template {
    Template::builtin(id, "G", id, "", "", files)
}

#[test]
fn placeholders_are_replaced_and_unknown_ones_are_errors() {
    let v = vars(&[("name", "Hero"), ("date", "2026-01-02")]);
    assert_eq!(
        render("# {{name}} ({{ date }})", &v).unwrap(),
        "# Hero (2026-01-02)"
    );
    assert_eq!(
        render("{{missing}}", &v),
        Err(TemplateError::UnknownPlaceholder("missing".into()))
    );
    assert_eq!(render("{{name", &v), Err(TemplateError::UnclosedTag));
    // Case matters.
    assert!(render("{{Name}}", &v).is_err());
}

#[test]
fn conditions_choose_text_nest_and_leave_no_blank_lines() {
    let v = vars(&[("A", "true"), ("B", ""), ("C", "false")]);
    let text = "x\n{{#if A}}\na\n{{else}}\nnot a\n{{/if}}\n{{#if B}}\nb\n{{/if}}\n{{#if !C}}\nnot c\n{{/if}}\ny";
    assert_eq!(render(text, &v).unwrap(), "x\na\nnot c\ny");
    let nested = "{{#if A}}1{{#if B}}2{{else}}3{{/if}}4{{else}}5{{/if}}";
    assert_eq!(render(nested, &v).unwrap(), "134");
    assert_eq!(render("{{#if A}}x", &v), Err(TemplateError::IfWithoutEndIf));
    assert_eq!(render("x{{/if}}", &v), Err(TemplateError::EndIfWithoutIf));
    assert_eq!(render("{{else}}", &v), Err(TemplateError::ElseWithoutIf));
    assert_eq!(
        render("{{#foo}}", &v),
        Err(TemplateError::UnknownDirective("#foo".into()))
    );
    // Unknown names in an inactive branch are fine; in the active one they are errors.
    assert_eq!(render("{{#if B}}{{Nope}}{{/if}}ok", &v).unwrap(), "ok");
    assert!(render("{{#if A}}{{Nope}}{{/if}}", &v).is_err());
    // An unknown name in a condition is false.
    assert_eq!(render("{{#if Zed}}a{{else}}b{{/if}}", &v).unwrap(), "b");
}

#[test]
fn name_validation_edge_cases() {
    assert!(validate_name("Hero").is_ok());
    assert!(validate_name("my file.md").is_ok());
    assert!(validate_name(".hidden").is_ok());
    assert!(validate_name("a..b").is_ok());
    assert!(validate_name("Größe_日本語").is_ok());
    assert_eq!(validate_name(""), Err(NameError::Empty));
    assert_eq!(validate_name(".."), Err(NameError::DotComponent));
    assert_eq!(validate_name("."), Err(NameError::DotComponent));
    assert_eq!(validate_name("a/b"), Err(NameError::PathSeparator));
    assert_eq!(validate_name("a\\b"), Err(NameError::PathSeparator));
    assert_eq!(validate_name("../x"), Err(NameError::PathSeparator));
    assert_eq!(validate_name("a:b"), Err(NameError::IllegalChar(':')));
    assert_eq!(validate_name("a?"), Err(NameError::IllegalChar('?')));
    assert_eq!(validate_name("a\nb"), Err(NameError::IllegalChar('\n')));
    assert_eq!(validate_name("a\0b"), Err(NameError::IllegalChar('\0')));
    assert_eq!(validate_name("a."), Err(NameError::TrailingDotOrSpace));
    assert_eq!(validate_name("a "), Err(NameError::TrailingDotOrSpace));
    for n in ["CON", "con", "Nul.txt", "COM1", "lpt9.md", "aux.tar.gz"] {
        assert!(
            matches!(validate_name(n), Err(NameError::Reserved(_))),
            "{n}"
        );
    }
    assert!(validate_name("CONSOLE").is_ok());
    assert!(validate_name("COM10").is_ok());
    assert!(validate_name(&"a".repeat(255)).is_ok());
    assert_eq!(
        validate_name(&"a".repeat(256)),
        Err(NameError::TooLong { max: 255 })
    );
    // The limit counts bytes: 128 two-byte characters are too long.
    assert!(validate_name(&"ä".repeat(128)).is_err());
    assert!(validate_name(&"ä".repeat(127)).is_ok());
}

#[test]
fn planning_checks_names_folder_and_existing_files_then_creating_writes_all() {
    let d = tmp("plan");
    let v = vars(&[("project", "Game")]);
    let t = simple(
        "t",
        &[
            ("{{name}}.txt", "{{name}} in {{project}}\n"),
            ("{{name}}.md", "# {{name}}\n"),
        ],
    );
    assert!(matches!(
        plan(&t, &d, "  ", &v),
        Err(TemplateError::InvalidName {
            reason: NameError::Empty,
            ..
        })
    ));
    assert!(plan(&t, &d, "a/b", &v).is_err());
    assert!(matches!(
        plan(&t, &d.join("missing"), "Hero", &v),
        Err(TemplateError::NotADirectory(_))
    ));
    let planned = plan(&t, &d, " Hero ", &v).unwrap();
    assert_eq!(planned.len(), 2);
    assert_eq!(planned[0].path, d.join("Hero.txt"));
    assert_eq!(planned[0].content, "Hero in Game\n");
    create(&planned).unwrap();
    assert_eq!(
        std::fs::read_to_string(d.join("Hero.md")).unwrap(),
        "# Hero\n"
    );
    // The second round finds the files.
    assert!(matches!(
        plan(&t, &d, "Hero", &v),
        Err(TemplateError::AlreadyExists(n)) if n == "Hero.txt"
    ));
    // A missing placeholder value is an error from the plan.
    assert!(matches!(
        plan(&t, &d, "Other", &Vars::new()),
        Err(TemplateError::UnknownPlaceholder(p)) if p == "project"
    ));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn existing_files_are_never_overwritten_and_partial_results_are_removed() {
    let d = tmp("nooverwrite");
    std::fs::write(d.join("New.md"), "mine").unwrap();
    let planned = vec![
        Planned {
            path: d.join("New.txt"),
            content: "x".into(),
        },
        Planned {
            path: d.join("New.md"),
            content: "y".into(),
        },
    ];
    assert!(matches!(
        create(&planned),
        Err(TemplateError::AlreadyExists(_))
    ));
    assert!(!d.join("New.txt").exists());
    assert_eq!(std::fs::read_to_string(d.join("New.md")).unwrap(), "mine");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn name_value_cannot_inject_paths_and_user_name_is_always_available() {
    let d = tmp("inject");
    let t = simple("t", &[("{{name}}.txt", "{{name}}")]);
    assert!(plan(&t, &d, "..", &Vars::new()).is_err());
    assert!(plan(&t, &d, "a\\b", &Vars::new()).is_err());
    // A caller value called "name" is overridden by the entered name.
    let p = plan(&t, &d, "real", &vars(&[("name", "fake")])).unwrap();
    assert_eq!(p[0].path, d.join("real.txt"));
    // A caller value that produces an illegal component in a file name is caught.
    let t2 = simple("t2", &[("{{x}}", "")]);
    assert!(plan(&t2, &d, "a", &vars(&[("x", "ok.txt")])).is_ok());
    for bad in ["..", "a/../..", ""] {
        assert!(
            matches!(
                plan(&t2, &d, "a", &vars(&[("x", bad)])),
                Err(TemplateError::InvalidFileName { .. })
            ),
            "{bad:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_file_name_may_name_folders_but_not_leave_the_folder() {
    let d = tmp("sep");
    let none = Vars::new();
    for bad in [
        "../{{name}}.txt",
        "/etc/{{name}}",
        "a/../{{name}}",
        "a//{{name}}",
        "C:/{{name}}",
    ] {
        let t = simple("x", &[(bad, "")]);
        assert!(plan(&t, &d, "a", &none).is_err(), "{bad}");
    }
    let sub = simple(
        "s",
        &[
            ("prompts/deep/{{name}}.md", "1"),
            ("{{name}}.md", "2"),
            ("a\\{{name}}.md", "3"),
        ],
    );
    let planned = plan(&sub, &d, "a", &none).unwrap();
    assert_eq!(planned[0].path, d.join("prompts").join("deep").join("a.md"));
    assert_eq!(planned[2].path, d.join("a").join("a.md"));
    create(&planned).unwrap();
    assert_eq!(
        std::fs::read_to_string(d.join("prompts/deep/a.md")).unwrap(),
        "1"
    );
    assert_eq!(std::fs::read_to_string(d.join("a/a.md")).unwrap(), "3");
    // Two files with the same resulting path are rejected.
    let dup = simple("d", &[("{{name}}.md", ""), ("{{name}}.md", "")]);
    assert!(matches!(
        plan(&dup, &d, "z", &none),
        Err(TemplateError::DuplicatePath(_))
    ));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn failure_removes_new_folders_but_keeps_existing_ones() {
    let e = tmp("undo");
    std::fs::create_dir_all(e.join("Views")).unwrap();
    let t = simple(
        "s",
        &[("Views/New/Deep/{{name}}.txt", "1"), ("{{name}}.md", "2")],
    );
    let again = plan(&t, &e, "c", &Vars::new()).unwrap();
    std::fs::write(e.join("c.md"), "there").unwrap();
    assert!(create(&again).is_err());
    assert!(!e.join("Views/New").exists() && e.join("Views").is_dir());
    assert_eq!(std::fs::read_to_string(e.join("c.md")).unwrap(), "there");
    let _ = std::fs::remove_dir_all(&e);
}

#[test]
fn folders_become_templates_and_bad_ones_are_reported_without_stopping_others() {
    let d = tmp("load");
    let good = d.join("sheet");
    std::fs::create_dir_all(&good).unwrap();
    std::fs::write(
        good.join("template.json"),
        r#"{
            // comments are allowed
            "name": "My Sheet", "group": "Own",
            "files": [{"name":"{{name}}.txt","from":"a.tpl"}, {"name":"b.txt","content":"inline"}, {"name":"c.txt"}],
        }"#,
    )
    .unwrap();
    std::fs::write(good.join("a.tpl"), "Hello {{name}}").unwrap();
    for (n, text) in [
        ("broken", "{"),
        ("empty", r#"{"name":"x","files":[]}"#),
        (
            "outside",
            r#"{"name":"x","files":[{"name":"a","from":"../x"}]}"#,
        ),
        (
            "absolute",
            r#"{"name":"x","files":[{"name":"a","from":"/etc/passwd"}]}"#,
        ),
        ("open", r#"{"name":"x","open":3,"files":[{"name":"a"}]}"#),
        (
            "nofile",
            r#"{"name":"x","files":[{"name":"a","from":"gone.tpl"}]}"#,
        ),
    ] {
        std::fs::create_dir_all(d.join(n)).unwrap();
        std::fs::write(d.join(n).join("template.json"), text).unwrap();
    }
    std::fs::create_dir_all(d.join("without")).unwrap();
    let (templates, problems) = load_dir(&d, Source::User);
    assert_eq!(templates.len(), 1, "{problems:?}");
    let t = &templates[0];
    assert_eq!(
        (t.id.as_str(), t.name.as_str(), t.group.as_str()),
        ("sheet", "My Sheet", "Own")
    );
    assert_eq!(t.files[0].content, "Hello {{name}}");
    assert_eq!(t.files[1].content, "inline");
    assert_eq!(t.files[2].content, "");
    assert_eq!(t.source, Source::User);
    assert_eq!(problems.len(), 6, "{problems:?}");
    assert!(problems.iter().any(|p| p.error == TemplateError::NoFiles));
    assert!(
        problems
            .iter()
            .any(|p| p.error == TemplateError::OpenOutOfRange)
    );
    assert!(problems.iter().all(|p| !p.to_string().is_empty()));
    assert!(
        load_dir(&d.join("does-not-exist"), Source::User)
            .0
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn from_json_without_folder_rejects_from_and_default_group_is_set() {
    let json = r#"{"name":"N","files":[{"name":"a","from":"x"}]}"#;
    assert!(matches!(
        Template::from_json("i", json, Source::Project, None),
        Err(TemplateError::FromOutsideFolder(_))
    ));
    let t = Template::from_json(
        "i",
        r#"{"name":"N","files":[{"name":"a","content":"c"}]}"#,
        Source::Project,
        None,
    )
    .unwrap();
    assert_eq!(t.group, "Custom");
    assert!(matches!(
        Template::from_json("i", "[]", Source::Project, None),
        Err(TemplateError::Manifest(_))
    ));
}

#[test]
fn sources_override_in_order_builtin_user_project() {
    let root = tmp("order");
    let (user, project) = (root.join("user"), root.join("project"));
    let write = |dir: &std::path::Path, id: &str, name: &str| {
        let f = dir.join(id);
        std::fs::create_dir_all(&f).unwrap();
        std::fs::write(
            f.join("template.json"),
            format!(r#"{{"name":"{name}","files":[{{"name":"f"}}]}}"#),
        )
        .unwrap();
    };
    write(&user, "a", "A user");
    write(&user, "b", "B user");
    write(&project, "b", "B project");
    write(&project, "c", "C project");
    let mut set = TemplateSet::builtin(vec![simple("a", &[("f", "")]), simple("z", &[("f", "")])]);
    let problems = set.load(Some(&user), Some(&project));
    assert!(problems.is_empty());
    let ids: Vec<_> = set.all().iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["a", "z", "b", "c"]);
    assert_eq!(set.get("a").unwrap().name, "A user");
    assert_eq!(set.get("a").unwrap().source, Source::User);
    assert_eq!(set.get("b").unwrap().name, "B project");
    assert_eq!(set.get("b").unwrap().source, Source::Project);
    assert_eq!(set.get("z").unwrap().source, Source::Builtin);
    assert!(set.get("nope").is_none());
    // Missing folders are skipped.
    assert!(set.load(None, Some(&root.join("nothing"))).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn register_builtin_replaces_in_place_and_search_and_groups_work() {
    let mut a = Template::builtin("a", "G1", "A", "", "", &[("a", "1")]);
    a.source = Source::Project; // forced back to Builtin
    let b = Template::builtin("b", "G2", "B", "Some text", "", &[("b", "1")]);
    let mut set = TemplateSet::builtin(vec![a.clone(), b]);
    assert_eq!(set.all()[0].source, Source::Builtin);
    let mut a2 = a;
    a2.name = "A new".to_owned();
    set.register_builtin(vec![a2]);
    assert_eq!(set.all().len(), 2);
    assert_eq!(set.all()[0].name, "A new");
    assert_eq!(set.groups(), ["G1", "G2"]);
    assert_eq!(set.search("new").count(), 1);
    assert_eq!(set.search("g2").count(), 1);
    assert_eq!(set.search("").count(), 2);
    assert_eq!(set.search("zzz").count(), 0);
    assert_eq!(Source::Project.label(), "project");
}
