use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

use crate::properties::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tablion-props-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_file_a_folder_and_a_link_are_read_as_what_they_are() {
    let d = dir("kinds");
    std::fs::write(d.join("f.txt"), b"hello").unwrap();
    std::fs::set_permissions(d.join("f.txt"), std::fs::Permissions::from_mode(0o640)).unwrap();
    std::fs::create_dir(d.join("sub")).unwrap();
    std::fs::write(d.join("sub/a"), b"").unwrap();
    std::fs::write(d.join("sub/b"), b"").unwrap();
    symlink("f.txt", d.join("link")).unwrap();
    symlink("/nowhere", d.join("dead")).unwrap();

    let f = read(&d.join("f.txt")).unwrap();
    assert_eq!((f.kind, f.size, f.mode), (Kind::File, 5, 0o640));
    assert_eq!(f.name(), "f.txt");
    assert_eq!(f.folder(), Some(d.as_path()));
    assert!(f.modified.is_some());
    assert!(!f.owner.is_empty() && !f.group.is_empty());

    let s = read(&d.join("sub")).unwrap();
    assert_eq!((s.kind, s.entries), (Kind::Dir, Some(2)));

    // A link is read as itself: its target is only a text, a dead one is no error.
    let l = read(&d.join("link")).unwrap();
    assert_eq!(l.kind, Kind::Link);
    assert_eq!(l.link_target, Some(PathBuf::from("f.txt")));
    assert_ne!(l.ident, f.ident);
    assert_eq!(read(&d.join("dead")).unwrap().kind, Kind::Link);

    assert!(read(&d.join("missing")).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn names_come_from_the_tables_of_the_system() {
    let table = "root:x:0:0:root:/root:/bin/bash\nme:x:1000:1000::/home/me:/bin/zsh\nbad line\n";
    assert_eq!(name_in(table, 0).as_deref(), Some("root"));
    assert_eq!(name_in(table, 1000).as_deref(), Some("me"));
    assert_eq!(name_in(table, 7), None);
}
