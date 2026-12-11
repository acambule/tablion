use std::path::PathBuf;

use crate::search::{Hit, Matcher, Query, run};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("tablion-search-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn touch(root: &std::path::Path, rel: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b"x").unwrap();
}

fn find(root: &std::path::Path, text: &str, hidden: bool) -> (Vec<Hit>, crate::search::Summary) {
    let query = Query {
        root: root.to_owned(),
        text: text.to_owned(),
        hidden,
    };
    let mut hits = Vec::new();
    let summary = run(&query, &|| false, &mut |batch| hits.extend(batch)).unwrap();
    (hits, summary)
}

fn names(hits: &[Hit], root: &std::path::Path) -> Vec<String> {
    hits.iter()
        .map(|h| {
            h.path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn a_part_of_the_name_fits_in_any_case_and_folders_are_found_too() {
    let root = dir("part");
    touch(&root, "a/Report.TXT");
    touch(&root, "a/b/old-report.md");
    touch(&root, "c/other.txt");
    std::fs::create_dir_all(root.join("reports")).unwrap();
    let (hits, summary) = find(&root, "REPORT", false);
    assert_eq!(
        names(&hits, &root),
        ["reports", "a/Report.TXT", "a/b/old-report.md"]
    );
    assert!(hits.iter().any(|h| h.is_dir));
    assert_eq!(summary.unreadable_count, 0);
    assert!(!summary.limited);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn patterns_have_to_fit_the_whole_name() {
    let m = |p: &str| Matcher::new(p).unwrap();
    assert!(m("*.txt").is_match("Notes.TXT"));
    assert!(!m("*.txt").is_match("notes.txt.bak"));
    assert!(m("a?c").is_match("abc"));
    assert!(!m("a?c").is_match("ac"));
    assert!(m("a*b*c").is_match("a--b--c"));
    assert!(m("*").is_match("anything"));
    assert!(Matcher::new("   ").is_none());
}

#[test]
fn hidden_entries_and_folders_are_left_out_unless_asked_for() {
    let root = dir("hidden");
    touch(&root, ".git/config-notes.txt");
    touch(&root, ".notes.txt");
    touch(&root, "notes.txt");
    let (hits, _) = find(&root, "notes", false);
    assert_eq!(names(&hits, &root), ["notes.txt"]);
    let (hits, _) = find(&root, "notes", true);
    assert_eq!(hits.len(), 3);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_link_to_a_parent_is_a_hit_but_is_not_followed() {
    let root = dir("loop");
    touch(&root, "sub/file-loop.txt");
    std::os::unix::fs::symlink(&root, root.join("sub/loop")).unwrap();
    let (hits, summary) = find(&root, "loop", false);
    assert_eq!(names(&hits, &root), ["sub/file-loop.txt", "sub/loop"]);
    // Only the entries of the two real folders were looked at.
    assert_eq!(summary.visited, 3);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_cancelled_search_ends_and_a_missing_folder_is_reported() {
    let root = dir("cancel");
    touch(&root, "a/x.txt");
    let query = Query {
        root: root.clone(),
        text: "x".into(),
        hidden: false,
    };
    assert!(run(&query, &|| true, &mut |_| {}).is_err());
    let missing = Query {
        root: root.join("nope"),
        ..query
    };
    let summary = run(&missing, &|| false, &mut |_| {}).unwrap();
    assert_eq!(summary.unreadable_count, 1);
    assert_eq!(summary.unreadable.len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn hits_arrive_in_batches() {
    let root = dir("batches");
    for i in 0..450 {
        touch(&root, &format!("f{i:03}.dat"));
    }
    let query = Query {
        root: root.clone(),
        text: "dat".into(),
        hidden: false,
    };
    let mut sizes = Vec::new();
    run(&query, &|| false, &mut |b| sizes.push(b.len())).unwrap();
    assert_eq!(sizes.iter().sum::<usize>(), 450);
    assert!(sizes.len() >= 3);
    let _ = std::fs::remove_dir_all(&root);
}
