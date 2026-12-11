use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use crate::*;

fn argv(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn paths(items: &[&str]) -> Value {
    Value::Paths(items.iter().map(PathBuf::from).collect())
}

fn os(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kit-tools-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_list_becomes_one_argument_per_path_and_nothing_is_split() {
    let template = argv(&["ark", "--batch", "--destination", "{dest}", "{files}"]);
    let out = expand(
        &template,
        &[
            ("dest", Value::Path("/tmp/a b".into())),
            ("files", paths(&["/x/one two.zip", "/x/it's \"q\".zip"])),
        ],
    )
    .unwrap();
    assert_eq!(
        out,
        os(&[
            "ark",
            "--batch",
            "--destination",
            "/tmp/a b",
            "/x/one two.zip",
            "/x/it's \"q\".zip"
        ])
    );
}

#[test]
fn placeholders_work_inside_an_argument_and_bytes_survive() {
    use std::os::unix::ffi::OsStringExt;
    let odd = PathBuf::from(OsString::from_vec(b"/x/\xff.txt".to_vec()));
    let out = expand(
        &argv(&["tool", "--out={dest}/{name}.zip", "{one}"]),
        &[
            ("dest", Value::Path("/d".into())),
            ("name", Value::Text("arch".into())),
            ("one", Value::Path(odd.clone())),
        ],
    )
    .unwrap();
    assert_eq!(out.get(1).unwrap(), &OsString::from("--out=/d/arch.zip"));
    assert_eq!(out.get(2).unwrap(), odd.as_os_str());
}

#[test]
fn bad_commands_and_option_like_paths_are_refused() {
    assert_eq!(expand(&[], &[]), Err(TemplateError::Empty));
    assert_eq!(
        expand(&argv(&["a", "{x}"]), &[]),
        Err(TemplateError::Missing("x".into()))
    );
    assert!(matches!(
        expand(&argv(&["a", "{x"]), &[]),
        Err(TemplateError::Malformed(_))
    ));
    assert!(matches!(
        expand(&argv(&["a", "{}"]), &[]),
        Err(TemplateError::Malformed(_))
    ));
    assert_eq!(
        expand(&argv(&["a", "in={f}"]), &[("f", paths(&["/a"]))]),
        Err(TemplateError::ListInside("f".into()))
    );
    assert!(matches!(
        expand(&argv(&["a", "{f}"]), &[("f", paths(&["-rf"]))]),
        Err(TemplateError::OptionLike(_))
    ));
    assert_eq!(
        placeholders(&argv(&["a", "{x}", "b={y}"])).unwrap(),
        ["x", "y"]
    );
}

fn ark() -> Provider {
    Provider {
        id: "ark".into(),
        name: "Ark".into(),
        program: "ark".into(),
        commands: [("archive.extractHere".to_owned(), argv(&["ark", "{files}"]))].into(),
    }
}

fn other() -> Provider {
    Provider {
        id: "roller".into(),
        name: "Roller".into(),
        program: "roller".into(),
        commands: [(
            "archive.extractHere".to_owned(),
            argv(&["roller", "{files}"]),
        )]
        .into(),
    }
}

#[test]
fn the_first_installed_provider_serves_unless_the_user_chose() {
    let none = Config::default();
    let registry = Registry::new(vec![ark(), other()], &none);
    let with = |programs: &'static [&'static str]| move |p: &str| programs.contains(&p);
    let name = |r: Resolution| match r {
        Resolution::Ready(c) => c.provider,
        other => format!("{other:?}"),
    };
    assert_eq!(
        name(registry.resolve("archive.extractHere", &with(&["ark", "roller"]))),
        "ark"
    );
    assert_eq!(
        name(registry.resolve("archive.extractHere", &with(&["roller"]))),
        "roller"
    );
    assert_eq!(
        registry.resolve("archive.extractHere", &with(&[])),
        Resolution::NoProvider
    );
    assert_eq!(
        registry.resolve("archive.unknown", &with(&["ark"])),
        Resolution::NoProvider
    );
    let mut config = Config::default();
    config
        .choices
        .insert("archive.extractHere".into(), "roller".into());
    let chosen = Registry::new(vec![ark(), other()], &config);
    assert_eq!(
        name(chosen.resolve("archive.extractHere", &with(&["ark", "roller"]))),
        "roller"
    );
    // A chosen provider that is missing is said so, not replaced behind the user's back.
    assert_eq!(
        chosen.resolve("archive.extractHere", &with(&["ark"])),
        Resolution::NotInstalled {
            provider: "roller".into(),
            program: "roller".into()
        }
    );
}

#[test]
fn the_user_changes_a_builtin_provider_or_adds_their_own() {
    let config = Config {
        providers: vec![
            Provider {
                id: "ark".into(),
                commands: [(
                    "archive.extractHere".to_owned(),
                    argv(&["ark", "-b", "{files}"]),
                )]
                .into(),
                ..Provider::default()
            },
            Provider {
                id: "mine".into(),
                name: "Mine".into(),
                program: "/opt/mine".into(),
                commands: [(
                    "archive.compress".to_owned(),
                    argv(&["/opt/mine", "{files}"]),
                )]
                .into(),
            },
        ],
        ..Config::default()
    };
    let registry = Registry::new(vec![ark()], &config);
    let infos = registry.providers();
    assert_eq!(infos.len(), 2);
    assert_eq!(infos[0].origin, Origin::Changed);
    assert_eq!(infos[0].provider.name, "Ark");
    assert_eq!(
        infos[0].provider.commands["archive.extractHere"],
        argv(&["ark", "-b", "{files}"])
    );
    assert_eq!(infos[1].origin, Origin::Custom);
    assert_eq!(registry.offering("archive.compress").count(), 1);
}

#[test]
fn the_config_file_survives_a_round_trip_and_is_never_overwritten_when_unusable() {
    let d = dir("config");
    let store = ConfigStore::new(d.join("tools.json"));
    assert_eq!(store.load(), (Config::default(), true));
    let mut config = Config::default();
    config.choices.insert("a.b".into(), "ark".into());
    config.providers.push(other());
    store.save(&config).unwrap();
    assert_eq!(store.load(), (config, true));
    // Newer than this version: defaults, and the caller must not save.
    std::fs::write(store.path(), r#"{"version": 99, "x": 1}"#).unwrap();
    assert_eq!(store.load(), (Config::default(), false));
    // Damaged: defaults, and the file is kept as a copy.
    std::fs::write(store.path(), "{ not json").unwrap();
    assert_eq!(store.load(), (Config::default(), true));
    let kept = std::fs::read_dir(&d)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains("tools.json.")
        })
        .count();
    assert!(kept >= 1);
    let _ = std::fs::remove_dir_all(&d);
}

/// A file that is written while another test starts a program can be "busy" when it is run
/// (the child inherits the open file). Tests that run scripts take turns.
static SCRIPTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn script(dir: &std::path::Path, name: &str, body: &str) -> PathBuf {
    let file = dir.join(name);
    std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    file
}

#[test]
fn programs_are_found_in_the_path_and_run_with_their_exit_code() {
    let _turn = SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("run");
    let tool = script(&d, "fake-tool", "echo \"bad thing: $1\" >&2\nexit 3");
    let path = std::env::join_paths([PathBuf::from("/nonexistent"), d.clone()]).unwrap();
    assert_eq!(find_program("fake-tool", &path), Some(tool.clone()));
    assert_eq!(find_program("missing-tool", &path), None);
    assert_eq!(find_program("", &path), None);
    assert_eq!(
        find_program(tool.to_str().unwrap(), &path),
        Some(tool.clone())
    );
    // A file without the executable bit is no program.
    std::fs::write(d.join("plain"), "x").unwrap();
    assert_eq!(find_program("plain", &path), None);

    let done = run(&[tool.clone().into_os_string(), "a b".into()]).unwrap();
    assert_eq!(done.code, Some(3));
    assert!(!done.success());
    assert_eq!(done.stderr, "bad thing: a b");
    let ok = script(&d, "ok-tool", "exit 0");
    assert!(run(&[ok.into_os_string()]).unwrap().success());
    assert!(matches!(run(&[]), Err(RunError::Empty)));
    assert!(matches!(
        run(&[d.join("nothing").into_os_string()]),
        Err(RunError::Start(_))
    ));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_chatty_program_does_not_hang_and_only_the_start_is_kept() {
    let _turn = SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("chatty");
    let tool = script(&d, "chatty", "head -c 200000 /dev/zero | tr '\\0' 'x' >&2");
    let done = run(&[tool.into_os_string()]).unwrap();
    assert!(done.success());
    assert!(done.stderr.len() <= 4096);
    // The same for the normal output, with both at once.
    let both = script(
        &d,
        "both",
        "head -c 200000 /dev/zero | tr '\\0' 'y'\nhead -c 200000 /dev/zero | tr '\\0' 'x' >&2",
    );
    let done = run(&[both.into_os_string()]).unwrap();
    assert!(done.success());
    assert!(done.stdout.len() <= 65536 && done.stdout.starts_with('y'));
    assert!(done.stderr.len() <= 4096);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn what_a_program_prints_is_kept_without_the_final_line_break() {
    let _turn = SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("printing");
    let tool = script(&d, "chooser", "echo \"/home/me/a b.json\"");
    let done = run(&[tool.into_os_string()]).unwrap();
    assert_eq!(done.stdout, "/home/me/a b.json");
    let _ = std::fs::remove_dir_all(&d);
}
