use std::fs;
use std::path::{Path, PathBuf};

use crate::mime::{Database, mime_type};
use crate::{App, Catalog, Dirs, command};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kit-xdg-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn dirs_with(data: &Path) -> Dirs {
    Dirs {
        data: vec![data.to_owned()],
        config: vec![],
        languages: vec!["de".into()],
    }
}

fn app(id: &str, exec: &str, mime: &[&str]) -> App {
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Name {id}\nName[de]=Name DE {id}\nExec={exec}\nMimeType={}\n",
        mime.join(";")
    );
    App::parse(id, Path::new("/x.desktop"), &text, &["de".to_owned()]).unwrap()
}

#[test]
fn a_desktop_entry_gives_name_in_the_language_and_skips_other_kinds() {
    let a = app("a.desktop", "a %f", &["text/plain"]);
    assert_eq!(a.name, "Name DE a.desktop");
    assert_eq!(a.mime, ["text/plain"]);
    let link = "[Desktop Entry]\nType=Link\nName=x\nExec=x\n";
    assert!(App::parse("l", Path::new("l"), link, &[]).is_none());
    let hidden = "[Desktop Entry]\nType=Application\nName=x\nExec=x\nHidden=true\n";
    assert!(App::parse("h", Path::new("h"), hidden, &[]).is_none());
    let other = "[Other]\nType=Application\n[Desktop Entry]\nType=Application\nName=y\nExec=y\n";
    assert_eq!(
        App::parse("o", Path::new("o"), other, &[]).unwrap().name,
        "y"
    );
}

#[test]
fn the_exec_line_is_split_and_the_field_codes_are_filled() {
    let files = [PathBuf::from("/a b/x.txt"), PathBuf::from("/c.txt")];
    let one = app("o.desktop", r#"ed --name="My \\"Ed\\"" %f"#, &[]);
    let lines = command(&one, &files);
    assert_eq!(lines.len(), 2, "one start per file");
    assert_eq!(lines[0][1], "--name=My \"Ed\"");
    assert_eq!(lines[0][2], "/a b/x.txt");
    let list = app("l.desktop", "ed %U", &[]);
    let lines = command(&list, &files);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0][1], "file:///a%20b/x.txt");
    assert_eq!(lines[0][2], "file:///c.txt");
    let plain = app("p.desktop", "ed 100%% %F", &[]);
    assert_eq!(command(&plain, &files)[0][1], "100%");
}

#[test]
fn types_come_from_the_name_the_content_and_the_folder() {
    let data = scratch("mime");
    fs::create_dir_all(data.join("mime")).unwrap();
    fs::write(
        data.join("mime/globs2"),
        "50:text/x-rust:*.rs\n50:text/plain:*.txt\n80:image/png:*.png\n50:text/x-makefile:Makefile\n",
    )
    .unwrap();
    fs::write(data.join("mime/subclasses"), "text/x-rust text/plain\n").unwrap();
    let db = Database::load(&dirs_with(&data));
    let work = scratch("mime-files");
    for (name, body, want) in [
        ("a.RS", &b"fn"[..], "text/x-rust"),
        ("Makefile", b"all:", "text/x-makefile"),
        ("note", b"hello", "text/plain"),
        ("blob", &[0u8, 1, 2][..], "application/octet-stream"),
        ("empty", b"", "application/x-zerosize"),
    ] {
        fs::write(work.join(name), body).unwrap();
        assert_eq!(mime_type(&db, &work.join(name)), want, "{name}");
    }
    assert_eq!(mime_type(&db, &work), "inode/directory");
    assert_eq!(
        db.lineage("text/x-rust"),
        ["text/x-rust", "text/plain", "application/octet-stream"]
    );
}

#[test]
fn programs_are_listed_with_the_choice_of_the_user_first() {
    let apps = vec![
        app("a.desktop", "a %f", &["text/plain"]),
        app("b.desktop", "b %f", &["text/plain"]),
        app("c.desktop", "c %f", &["text/x-rust"]),
        app("d.desktop", "d %f", &["text/plain"]),
    ];
    let lists = "[Default Applications]\ntext/plain=b.desktop;\n[Removed Associations]\ntext/plain=d.desktop;\n";
    let data = scratch("catalog");
    fs::create_dir_all(data.join("mime")).unwrap();
    fs::write(data.join("mime/subclasses"), "text/x-rust text/plain\n").unwrap();
    let catalog = Catalog::from_parts(apps, lists, Database::load(&dirs_with(&data)));
    let ids = |mime: &str| -> Vec<String> {
        catalog
            .apps_for(mime)
            .iter()
            .map(|a| a.id.clone())
            .collect()
    };
    assert_eq!(ids("text/plain"), ["b.desktop", "a.desktop"]);
    // The own type first, then what the parent offers.
    assert_eq!(ids("text/x-rust"), ["c.desktop", "b.desktop", "a.desktop"]);
    assert!(ids("image/png").is_empty());
}

#[test]
fn programs_that_ask_not_to_be_shown_are_listed_only_on_request() {
    let shown = app("a.desktop", "a %f", &["text/plain"]);
    let mut quiet = app("q.desktop", "q %f", &["text/plain"]);
    quiet.hidden = true;
    let data = scratch("quiet");
    let catalog = Catalog::from_parts(vec![shown, quiet], "", Database::load(&dirs_with(&data)));
    let ids = |with: bool| -> Vec<String> {
        catalog
            .apps_for_with("text/plain", with)
            .iter()
            .map(|a| a.id.clone())
            .collect()
    };
    assert_eq!(ids(false), ["a.desktop"]);
    assert_eq!(ids(true), ["a.desktop", "q.desktop"]);
    assert_eq!(catalog.apps_for("text/plain").len(), 1);
}

#[test]
fn load_reads_entries_from_a_data_directory() {
    let data = scratch("load");
    fs::create_dir_all(data.join("applications/sub")).unwrap();
    fs::write(
        data.join("applications/e.desktop"),
        "[Desktop Entry]\nType=Application\nName=E\nExec=e %f\nMimeType=text/plain;\n",
    )
    .unwrap();
    fs::write(
        data.join("applications/sub/f.desktop"),
        "[Desktop Entry]\nType=Application\nName=F\nExec=f\nTerminal=true\nMimeType=text/plain;\n",
    )
    .unwrap();
    let catalog = Catalog::load(&dirs_with(&data));
    let ids: Vec<_> = catalog
        .apps_for("text/plain")
        .iter()
        .map(|a| a.id.clone())
        .collect();
    assert_eq!(ids, ["e.desktop"], "the one in a terminal is left out");
    assert_eq!(catalog.all().len(), 1);
}

/// Needs a desktop with programs installed: `cargo test -p kit-xdg -- --ignored --nocapture`.
#[test]
#[ignore = "reads the programs of the system"]
fn the_system_has_programs_for_text_and_folders() {
    let catalog = Catalog::load(&Dirs::from_env());
    let dir = scratch("system");
    fs::write(dir.join("a.txt"), "hello").unwrap();
    for path in [dir.join("a.txt"), dir.clone()] {
        let mime = catalog.mime_of(&path);
        let names: Vec<_> = catalog
            .apps_for(&mime)
            .iter()
            .map(|a| a.name.clone())
            .collect();
        println!("{mime}: {names:?}");
        assert!(!names.is_empty(), "{mime}");
    }
}

#[test]
fn a_default_is_put_first_and_other_lines_stay() {
    let old = "# mine\n[Added Associations]\ntext/plain=kate.desktop;\n\n[Default Applications]\ninode/directory=org.kde.dolphin.desktop;thunar.desktop;\nimage/png=gwenview.desktop;\n\n[Removed Associations]\ninode/directory=tablion.desktop;other.desktop;\n";
    let new = crate::with_default(old, "inode/directory", "tablion.desktop");
    assert_eq!(
        new,
        "# mine\n[Added Associations]\ntext/plain=kate.desktop;\n\n[Default Applications]\ninode/directory=tablion.desktop;org.kde.dolphin.desktop;thunar.desktop;\nimage/png=gwenview.desktop;\n\n[Removed Associations]\ninode/directory=other.desktop;\n"
    );
    // Again: nothing changes.
    assert_eq!(
        crate::with_default(&new, "inode/directory", "tablion.desktop"),
        new
    );
}

#[test]
fn a_default_is_added_where_there_was_none() {
    let up = crate::with_default("", "inode/directory", "t.desktop");
    assert_eq!(up, "[Default Applications]\ninode/directory=t.desktop;\n");
    let up = crate::with_default(
        "[Default Applications]\na/b=x.desktop;\n",
        "inode/directory",
        "t.desktop",
    );
    assert_eq!(
        up,
        "[Default Applications]\ninode/directory=t.desktop;\na/b=x.desktop;\n"
    );
    let up = crate::with_default(
        "[Added Associations]\na/b=x.desktop;",
        "inode/directory",
        "t.desktop",
    );
    assert_eq!(
        up,
        "[Added Associations]\na/b=x.desktop;\n\n[Default Applications]\ninode/directory=t.desktop;\n"
    );
    // A block that held only this program is gone.
    let up = crate::with_default(
        "[Removed Associations]\ninode/directory=t.desktop;\n[Default Applications]\n",
        "inode/directory",
        "t.desktop",
    );
    assert_eq!(
        up,
        "[Removed Associations]\n[Default Applications]\ninode/directory=t.desktop;\n"
    );
}

#[test]
fn the_choice_and_the_entry_are_written_for_the_user() {
    let home = scratch("choice");
    let dirs = Dirs {
        data: vec![home.join("share")],
        config: vec![home.join("config")],
        languages: vec![],
    };
    let file = crate::set_default(&dirs, "inode/directory", "t.desktop").unwrap();
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        "[Default Applications]\ninode/directory=t.desktop;\n"
    );
    assert!(crate::install_entry(&dirs, "t.desktop", "[Desktop Entry]\n").unwrap());
    assert!(!crate::install_entry(&dirs, "t.desktop", "[Desktop Entry]\n").unwrap());
    assert!(home.join("share/applications/t.desktop").exists());
    assert!(crate::set_default(&Dirs::default(), "a/b", "x.desktop").is_err());
}
