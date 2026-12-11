use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use kit_tools::Config;

use crate::tools::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tablion-tools-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn archives_are_told_by_their_ending() {
    for name in ["a.zip", "A.TAR.GZ", "x.tgz", "y.7z", "z.tar.xz", "q.rar"] {
        assert!(is_archive_name(name), "{name}");
    }
    for name in ["zip", ".zip", "a.txt", "tar.gz.txt", "notes", "gz"] {
        assert!(!is_archive_name(name), "{name}");
    }
}

#[test]
fn ark_serves_every_function_and_each_command_takes_the_files() {
    let tools = Tools::with_path(&Config::default(), "".into());
    assert!(!tools.registry().providers().is_empty());
    for capability in ARCHIVE {
        assert_eq!(tools.registry().offering(capability).count(), 1);
        let provider = &tools.registry().providers()[0].provider;
        let template = &provider.commands[capability];
        assert_eq!(template.first().map(String::as_str), Some("ark"));
        assert_eq!(template.last().map(String::as_str), Some("{files}"));
    }
    // Without Ark nothing is available, and running says why.
    assert!(tools.available().is_empty());
    assert!(matches!(
        tools.run(
            EXTRACT_HERE,
            &[("files", Value::Paths(vec!["/a.zip".into()]))]
        ),
        Err(ToolError::NoProvider)
    ));
}

#[test]
fn a_provider_of_the_user_runs_with_the_files_and_its_exit_code_is_reported() {
    let d = dir("fake");
    // A stand-in for Ark: it records its arguments and fails.
    let fake = d.join("ark");
    let log = d.join("args.txt");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\necho oops >&2\nexit 2\n",
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let tools = Tools::with_path(&Config::default(), d.clone().into_os_string());
    assert_eq!(tools.available().len(), 5);
    let done = tools
        .run(
            EXTRACT_HERE,
            &[(
                "files",
                Value::Paths(vec!["/x/one two.zip".into(), "/x/b.tar.gz".into()]),
            )],
        )
        .unwrap();
    assert_eq!(done.provider, "Ark");
    assert_eq!(done.finished.code, Some(2));
    assert_eq!(done.finished.stderr, "oops");
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "--batch\n--autodestination\n--autosubfolder\n/x/one two.zip\n/x/b.tar.gz\n"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_file_dialog_gives_back_the_chosen_path_and_none_when_the_user_gives_up() {
    let d = dir("dialog");
    let log = d.join("args.txt");
    let script = |body: &str| {
        let fake = d.join("kdialog");
        std::fs::write(&fake, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let tools = Tools::with_path(&Config::default(), d.clone().into_os_string());
    // Nothing installed here but a stand-in: the dialog is served by it.
    script(&format!(
        "printf '%s\\n' \"$@\" > '{}'\necho '/home/me/my session.json'",
        log.display()
    ));
    assert!(tools.can_choose_file());
    let chosen = tools
        .choose_file(DIALOG_SAVE, "/home/me/s.json".as_ref(), "Export")
        .unwrap();
    assert_eq!(chosen, Some("/home/me/my session.json".into()));
    let args = std::fs::read_to_string(&log).unwrap();
    assert!(
        args.contains("--getsavefilename\n/home/me/s.json\n"),
        "{args}"
    );
    assert!(args.starts_with("--title\nExport\n"), "{args}");
    // Giving up (exit 1, nothing printed) is no error.
    script("exit 1");
    assert_eq!(
        tools.choose_file(DIALOG_OPEN, "/".as_ref(), "x").unwrap(),
        None
    );
    // Without any dialog program there is nothing to ask.
    let empty = Tools::with_path(&Config::default(), "".into());
    assert!(!empty.can_choose_file());
    assert!(matches!(
        empty.choose_file(DIALOG_OPEN, "/".as_ref(), "x"),
        Err(ToolError::NoProvider)
    ));
    let _ = std::fs::remove_dir_all(&d);
}

mod setup {
    use kit_tools::Config;

    use crate::tools::{COMPRESS, EXTRACT_HERE, builtin_providers};
    use crate::tools_setup::*;

    fn words(text: &str) -> Vec<String> {
        parse_command(text).unwrap()
    }

    #[test]
    fn a_command_reads_back_to_the_same_words_after_being_written_as_one_line() {
        let original = vec![
            "kdialog".to_owned(),
            "*.json|JSON (*.json)".to_owned(),
            "say \"hi\" $HOME".to_owned(),
            String::new(),
            "{files}".to_owned(),
        ];
        assert_eq!(parse_command(&join_command(&original)), Some(original));
    }

    #[test]
    fn only_the_placeholders_that_a_function_gives_pass_the_check() {
        assert!(check(&words("ark --add {files}")).is_ok());
        assert!(check(&words("zenity --title={title} --filename={start}")).is_ok());
        assert!(check(&words("tool {nothing}")).is_err());
        assert!(check(&words("tool --in={files}")).is_err());
        assert!(check(&words("tool {")).is_err());
    }

    #[test]
    fn a_changed_command_is_a_difference_and_the_original_command_leaves_no_trace() {
        let builtin = builtin_providers();
        let mut config = Config::default();
        set_command(
            &mut config,
            &builtin,
            "ark",
            COMPRESS,
            Some(words("ark -x {files}")),
        );
        assert_eq!(config.providers.len(), 1);
        assert_eq!(config.providers[0].commands.len(), 1);
        assert!(config.providers[0].name.is_empty() && config.providers[0].program.is_empty());
        // Back to the command Tablion brings: the entry disappears.
        let original = builtin[0].commands[COMPRESS].clone();
        set_command(&mut config, &builtin, "ark", COMPRESS, Some(original));
        assert!(config.providers.is_empty());
        // Taking the command away from a built-in provider is the same.
        set_command(
            &mut config,
            &builtin,
            "ark",
            COMPRESS,
            Some(words("x {files}")),
        );
        set_command(&mut config, &builtin, "ark", COMPRESS, None);
        assert!(config.providers.is_empty());
    }

    #[test]
    fn the_program_of_a_built_in_provider_can_be_changed_and_given_back() {
        let builtin = builtin_providers();
        let mut config = Config::default();
        set_program(&mut config, &builtin, "ark", "/opt/ark/bin/ark");
        assert_eq!(config.providers[0].program, "/opt/ark/bin/ark");
        set_program(&mut config, &builtin, "ark", "");
        assert!(config.providers.is_empty());
    }

    #[test]
    fn a_provider_of_the_user_gets_a_unique_id_and_goes_with_its_choices() {
        let builtin = builtin_providers();
        let mut config = Config::default();
        assert_eq!(
            add_provider(&mut config, &builtin, " ", "x"),
            Err(AddError::Empty)
        );
        let first = add_provider(&mut config, &builtin, "Ark", "my-ark").unwrap();
        let second = add_provider(&mut config, &builtin, "Ark", "other").unwrap();
        assert_eq!((first.as_str(), second.as_str()), ("ark-2", "ark-3"));
        set_command(
            &mut config,
            &builtin,
            &first,
            EXTRACT_HERE,
            Some(words("my-ark {files}")),
        );
        set_choice(&mut config, EXTRACT_HERE, Some(&first));
        let tools = crate::tools::Tools::with_path(&config, "".into());
        assert_eq!(tools.registry().offering(EXTRACT_HERE).count(), 2);
        reset_provider(&mut config, &first);
        assert_eq!(config.providers.len(), 1);
        assert!(config.choices.is_empty());
    }
}
