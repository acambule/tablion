use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::*;

/// A folder of its own for one test, removed afterwards.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("kit-explorer-{}-{n}", std::process::id()));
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

fn tree(t: &Temp, compact: bool) -> FolderTree {
    FolderTree::new(t.0.clone(), Excludes::parse(DEFAULT_EXCLUDES), compact)
}

fn labels(tree: &mut FolderTree) -> Vec<(usize, String)> {
    tree.rows()
        .into_iter()
        .map(|r| (r.depth, r.label))
        .collect()
}

fn rows(list: &[(usize, &str)]) -> Vec<(usize, String)> {
    list.iter().map(|(d, l)| (*d, (*l).to_owned())).collect()
}

#[test]
fn folders_come_first_hidden_names_are_left_out_and_folders_expand() {
    let t = Temp::new();
    t.file("b10.txt");
    t.file("b9.txt");
    t.file("src/main.txt");
    t.file("src/other.txt");
    t.file("target/out.txt");
    let mut tree = tree(&t, false);
    assert_eq!(
        labels(&mut tree),
        rows(&[(0, "src"), (0, "b9.txt"), (0, "b10.txt")])
    );
    tree.toggle(&t.0.join("src"));
    assert_eq!(
        labels(&mut tree),
        rows(&[
            (0, "src"),
            (1, "main.txt"),
            (1, "other.txt"),
            (0, "b9.txt"),
            (0, "b10.txt")
        ])
    );
    tree.collapse_all();
    assert_eq!(tree.rows().len(), 3);
}

#[test]
fn compact_folders_are_joined() {
    let t = Temp::new();
    t.file("a/b/c/x.txt");
    let mut tree = tree(&t, true);
    assert_eq!(labels(&mut tree), rows(&[(0, "a/b/c")]));
    assert_eq!(tree.rows()[0].path, t.0.join("a/b/c"));
}

#[test]
fn reveal_expands_down_to_the_file_and_refresh_follows_the_disk() {
    let t = Temp::new();
    let deep = t.file("a/b/x.txt");
    t.file("a/y.txt");
    let mut tree = tree(&t, false);
    assert!(tree.reveal(&deep));
    assert_eq!(tree.selected(), Some(deep.as_path()));
    assert!(tree.rows().iter().any(|r| r.path == deep));
    assert!(!tree.reveal(Path::new("/elsewhere/file")));
    assert!(!tree.refresh());
    std::fs::remove_dir_all(t.0.join("a/b")).unwrap();
    assert!(tree.refresh());
    assert_eq!(tree.selected(), None);
    assert!(!tree.rows().iter().any(|r| r.path == deep));
    let saved = tree.expanded_paths();
    let mut other = self::tree(&t, false);
    other.restore_expanded(saved);
    assert!(other.is_expanded(&t.0.join("a")));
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
