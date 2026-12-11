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
    assert_eq!(tools.registry().providers().len(), 1);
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
