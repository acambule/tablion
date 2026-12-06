use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::*;

/// A folder of its own for one test, removed afterwards.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("kit-fileops-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, path: &str) -> PathBuf {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, path).unwrap();
        p
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn creating_checks_the_name_and_never_overwrites() {
    let t = Temp::new();
    let made = create(&t.0, "sub/new.txt", false).unwrap();
    assert!(made.path.is_file() && !made.is_dir);
    assert!(create(&t.0, "folder/", false).unwrap().is_dir);
    assert_eq!(
        create(&t.0, "sub/new.txt", false),
        Err(FsError::Exists("sub/new.txt".to_owned()))
    );
    assert_eq!(create(&t.0, "  ", false), Err(FsError::EmptyName));
    assert_eq!(
        create(&t.0, "../out", false),
        Err(FsError::ReservedName("..".to_owned()))
    );
    assert_eq!(validate_name("a/b"), Err(FsError::Separator));
    assert_eq!(validate_name(" a"), Err(FsError::OuterSpace));
    assert_eq!(validate_name(&"x".repeat(256)), Err(FsError::TooLong));
}

#[test]
fn renaming_and_moving_never_overwrite() {
    let t = Temp::new();
    let a = t.file("a.txt");
    t.file("b.txt");
    t.file("dir/c.txt");
    assert_eq!(
        rename(&a, "b.txt"),
        Err(FsError::Exists("b.txt".to_owned()))
    );
    assert_eq!(rename(&a, "a.txt"), Ok(None));
    let new = rename(&a, "z.txt").unwrap().unwrap();
    move_entry(&new, &t.0.join("dir/z.txt")).unwrap();
    assert!(t.0.join("dir/z.txt").is_file());
    let dir = t.0.join("dir");
    assert_eq!(
        move_entry(&dir, &dir.join("inner")),
        Err(FsError::IntoItself)
    );
    assert_eq!(
        move_entry(&new, &t.0.join("gone")),
        Err(FsError::Missing(new.clone()))
    );
}

#[test]
fn copies_get_free_names() {
    let t = Temp::new();
    let a = t.file("a.txt");
    let first = duplicate(&a, "Copy").unwrap();
    let second = duplicate(&a, "Copy").unwrap();
    assert_eq!(first, t.0.join("a - Copy.txt"));
    assert_eq!(second, t.0.join("a - Copy (2).txt"));
    t.file("dir/x");
    let copy = duplicate(&t.0.join("dir"), "Copy").unwrap();
    assert!(copy.join("x").is_file());
    let hidden = t.file(".env");
    assert_eq!(copy_name(&hidden, "Copy"), t.0.join(".env - Copy"));
}

#[cfg(unix)]
#[test]
fn links_are_copied_and_removed_as_links() {
    let t = Temp::new();
    t.file("real/keep.txt");
    std::fs::create_dir(t.0.join("dir")).unwrap();
    std::os::unix::fs::symlink(t.0.join("real"), t.0.join("dir/link")).unwrap();
    let copy = duplicate(&t.0.join("dir"), "Copy").unwrap();
    assert!(copy.join("link").is_symlink());
    remove(&copy).unwrap();
    remove(&t.0.join("dir/link")).unwrap();
    assert!(t.0.join("real/keep.txt").is_file());
}

#[test]
fn relative_paths() {
    assert_eq!(relative_to(Path::new("/a/b/c"), Path::new("/a")), "b/c");
    assert_eq!(relative_to(Path::new("/x"), Path::new("/a")), "/x");
}
