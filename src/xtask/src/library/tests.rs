use std::path::{Path, PathBuf};

use super::*;
use crate::{Names, create};

fn template() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

/// A library (a copy of the template that may be changed) and a project made from it.
struct Setup {
    base: PathBuf,
    library: PathBuf,
    project: PathBuf,
}

impl Setup {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("xtask-lib-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (library, project) = (base.join("library"), base.join("project"));
        copy(template(), &library).unwrap();
        let names = Names {
            id: "a".into(),
            name: "A".into(),
        };
        create(&library, &project, &names).unwrap();
        Self {
            base,
            library,
            project,
        }
    }

    fn state(&self, name: &str) -> State {
        let rows = compare(
            &scan(&self.project).unwrap(),
            &scan(&self.library).unwrap(),
            &read_lock(&self.project),
        );
        rows.iter().find(|r| r.name == name).unwrap().state
    }

    fn run(&self, args: &[&str]) -> Result<String, String> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        run(&self.project, &args)
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn change(root: &Path, name: &str, file: &str, text: &str) {
    let path = root.join("kit").join(name).join(file);
    let mut content = read(&path).unwrap_or_default();
    content.push_str(text);
    write(&path, &content).unwrap();
}

fn set_version(root: &Path, name: &str, version: &str) {
    let path = root.join("kit").join(name).join("Cargo.toml");
    let old = scan(root).unwrap()[name].version.clone();
    let text = read(&path).unwrap().replacen(
        &format!("version = \"{old}\""),
        &format!("version = \"{version}\""),
        1,
    );
    write(&path, &text).unwrap();
}

#[test]
fn every_crate_of_the_template_has_a_version_of_its_own() {
    let crates = scan(template()).unwrap();
    assert!(crates.len() > 10);
    assert!(crates["kit-fileview"].needs.contains(&"kit-fs".to_owned()));
}

#[test]
fn a_new_project_notes_what_was_copied_and_where_it_came_from() {
    let s = Setup::new("new");
    assert_eq!(read_lock(&s.project).len(), scan(&s.library).unwrap().len());
    let status = s.run(&["status"]).unwrap();
    assert!(
        status.contains(&s.library.display().to_string()),
        "{status}"
    );
    assert_eq!(s.state("kit-app"), State::Same);
}

#[test]
fn a_newer_version_is_shown_and_taken_over() {
    let s = Setup::new("newer");
    change(&s.library, "kit-i18n", "src/extra.rs", "// new\n");
    assert_eq!(s.state("kit-i18n"), State::ChangedWithoutVersion);
    set_version(&s.library, "kit-i18n", "0.10.0");
    assert_eq!(s.state("kit-i18n"), State::Newer);
    s.run(&["update"]).unwrap();
    assert_eq!(s.state("kit-i18n"), State::Same);
    assert!(s.project.join("kit/kit-i18n/src/extra.rs").is_file());
    assert_eq!(read_lock(&s.project)["kit-i18n"].0, "0.10.0");
}

#[test]
fn changes_made_in_the_project_are_not_overwritten_without_force() {
    let s = Setup::new("mine");
    change(&s.project, "kit-i18n", "src/mine.rs", "// mine\n");
    assert_eq!(s.state("kit-i18n"), State::ChangedHere);
    set_version(&s.library, "kit-i18n", "0.2.0");
    let out = s.run(&["update"]).unwrap();
    assert!(out.contains("skipped kit-i18n"), "{out}");
    assert!(s.run(&["update", "kit-i18n"]).is_err());
    // Also not on the way, as a need of another crate.
    assert!(s.run(&["update", "kit-app"]).is_err());
    assert!(s.project.join("kit/kit-i18n/src/mine.rs").is_file());
    s.run(&["update", "kit-i18n", "--force"]).unwrap();
    assert!(!s.project.join("kit/kit-i18n/src/mine.rs").exists());
    assert_eq!(s.state("kit-i18n"), State::Same);
}

#[test]
fn a_new_crate_of_the_library_is_added_with_what_it_needs() {
    let s = Setup::new("add");
    for (name, needs) in [("kit-base", ""), ("kit-extra", "kit-base")] {
        let mut manifest = format!("[package]\nname = \"{name}\"\nversion = \"1.2.0\"\n");
        if !needs.is_empty() {
            manifest.push_str(&format!(
                "[dependencies]\n{needs} = {{ path = \"../{needs}\" }}\n"
            ));
        }
        std::fs::create_dir_all(s.library.join("kit").join(name)).unwrap();
        change(&s.library, name, "Cargo.toml", &manifest);
    }
    assert_eq!(s.state("kit-extra"), State::Available);
    s.run(&["add", "kit-extra"]).unwrap();
    assert_eq!(s.state("kit-base"), State::Same);
    assert_eq!(read_lock(&s.project)["kit-extra"].0, "1.2.0");
    assert!(s.run(&["add", "kit-nothing"]).is_err());
    assert!(s.run(&["add", "../x"]).is_err());
}

#[test]
fn the_library_does_not_update_itself() {
    let s = Setup::new("self");
    let library = s.library.display().to_string();
    let args: Vec<String> = ["status", "--library", &library].map(String::from).to_vec();
    assert!(run(&s.library, &args).is_err());
    assert!(!s.library.join(PLACE).exists());
}

#[test]
fn an_obsolete_crate_can_be_removed_but_only_when_nothing_needs_it() {
    let s = Setup::new("remove");
    // Something else needs it, and the application uses it.
    let err = s.run(&["remove", "kit-fs"]).unwrap_err();
    assert!(err.contains("kit-fileview needs it"), "{err}");
    let err = s.run(&["remove", "kit-fileview"]).unwrap_err();
    assert!(err.contains("app/Cargo.toml uses it"), "{err}");
    assert!(s.project.join("kit/kit-fs").is_dir());
    // An unknown name or a path is no crate.
    assert!(s.run(&["remove", "kit-nothing"]).is_err());
    assert!(s.run(&["remove", "../app"]).is_err());
    assert!(s.run(&["remove"]).is_err());

    // A crate of its own that the library does not have (as after a rename in the library).
    let old = s.project.join("kit/kit-old");
    std::fs::create_dir_all(&old).unwrap();
    write(
        &old.join("Cargo.toml"),
        "[package]\nname = \"kit-old\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    // Not noted in kit.lock: nobody knows if it was changed, so it needs --force.
    assert_eq!(s.state("kit-old"), State::OnlyHere);
    assert!(s.run(&["remove", "kit-old"]).is_err());
    assert!(old.is_dir());
    let out = s.run(&["remove", "kit-old", "--force"]).unwrap();
    assert!(out.contains("removed kit-old"), "{out}");
    assert!(!old.exists());
    assert!(!read_lock(&s.project).contains_key("kit-old"));
}

#[test]
fn a_copied_crate_goes_without_force_and_a_changed_one_does_not() {
    let s = Setup::new("remove-copied");
    // Both at once: the pair is not needed by anyone outside of it. The application's manifest
    // is taken out of the way so that only the crates matter.
    write(
        &s.project.join("app/Cargo.toml"),
        "[package]\nname = \"app\"\n",
    )
    .unwrap();
    change(&s.project, "kit-fileview", "src/mine.rs", "// mine\n");
    assert!(
        s.run(&[
            "remove",
            "kit-fileview",
            "kit-fileops",
            "kit-fs",
            "kit-pathbar"
        ])
        .is_err()
    );
    assert!(s.project.join("kit/kit-fs").is_dir());
    s.run(&[
        "remove",
        "kit-fileview",
        "kit-fileops",
        "kit-fs",
        "kit-pathbar",
        "--force",
    ])
    .unwrap();
    assert!(!s.project.join("kit/kit-fs").exists());
    assert!(!read_lock(&s.project).contains_key("kit-fs"));
    // An unchanged copy goes by itself.
    s.run(&["remove", "kit-terminal-view"]).unwrap();
    assert!(!s.project.join("kit/kit-terminal-view").exists());
}
