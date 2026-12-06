use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::*;

/// A folder of its own for one test, removed afterwards.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("kit-fs-{}-{n}", std::process::id()));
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
        // A test may have taken the rights away.
        let _ = std::process::Command::new("chmod")
            .args(["-R", "u+rwx"])
            .arg(&self.0)
            .status();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fs() -> Fs {
    Fs::new(Arc::new(|| {}))
}

fn tree(t: &Temp, compact: bool) -> FolderTree {
    FolderTree::new(t.0.clone(), Excludes::parse(DEFAULT_EXCLUDES), compact)
}

/// Lets the tree read until nothing is under way and returns its rows.
fn settle(tree: &mut FolderTree, fs: &mut Fs) -> Vec<Row> {
    let start = Instant::now();
    loop {
        let rows = tree.rows(fs);
        let events = fs.poll(10_000);
        let any = !events.is_empty();
        for e in events {
            tree.apply(e);
        }
        if !any && !tree.busy() {
            return tree.rows(fs);
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "waited too long: {rows:?}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn labels(rows: &[Row]) -> Vec<(usize, String)> {
    rows.iter().map(|r| (r.depth, r.label.clone())).collect()
}

fn expect(list: &[(usize, &str)]) -> Vec<(usize, String)> {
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
    let (mut fs, mut tree) = (fs(), tree(&t, false));
    assert_eq!(
        labels(&settle(&mut tree, &mut fs)),
        expect(&[(0, "src"), (0, "b9.txt"), (0, "b10.txt")])
    );
    tree.toggle(&t.0.join("src"));
    assert_eq!(
        labels(&settle(&mut tree, &mut fs)),
        expect(&[
            (0, "src"),
            (1, "main.txt"),
            (1, "other.txt"),
            (0, "b9.txt"),
            (0, "b10.txt")
        ])
    );
    tree.collapse_all();
    assert_eq!(settle(&mut tree, &mut fs).len(), 3);
}

#[test]
fn the_first_rows_come_before_anything_is_read() {
    let t = Temp::new();
    t.file("a.txt");
    let (mut fs, mut tree) = (fs(), tree(&t, false));
    // Nothing waits for the disk: the first call returns at once, with nothing yet.
    assert!(tree.rows(&mut fs).is_empty());
    assert!(tree.busy());
    assert_eq!(tree.status(&t.0), Status::Loading);
    assert_eq!(labels(&settle(&mut tree, &mut fs)), expect(&[(0, "a.txt")]));
    assert_eq!(tree.status(&t.0), Status::Ready);
}

#[test]
fn compact_folders_are_joined() {
    let t = Temp::new();
    t.file("a/b/c/x.txt");
    let (mut fs, mut tree) = (fs(), tree(&t, true));
    let rows = settle(&mut tree, &mut fs);
    assert_eq!(labels(&rows), expect(&[(0, "a/b/c")]));
    assert_eq!(rows[0].path, t.0.join("a/b/c"));
}

#[test]
fn reveal_expands_down_to_the_file_and_refresh_follows_the_disk() {
    let t = Temp::new();
    let deep = t.file("a/b/x.txt");
    t.file("a/y.txt");
    let (mut fs, mut tree) = (fs(), tree(&t, false));
    assert!(tree.reveal(&deep));
    assert_eq!(tree.selected(), Some(deep.as_path()));
    assert!(settle(&mut tree, &mut fs).iter().any(|r| r.path == deep));
    assert!(!tree.reveal(Path::new("/elsewhere/file")));

    // An unchanged disk changes nothing, not even the identity of the entries.
    let before = settle(&mut tree, &mut fs);
    tree.refresh(&mut fs);
    assert_eq!(settle(&mut tree, &mut fs), before);

    std::fs::remove_dir_all(t.0.join("a/b")).unwrap();
    tree.refresh(&mut fs);
    let rows = settle(&mut tree, &mut fs);
    assert_eq!(tree.selected(), None);
    assert!(!rows.iter().any(|r| r.path == deep));
    assert!(!tree.is_expanded(&t.0.join("a/b")));
    let saved = tree.expanded_paths();
    let mut other = self::tree(&t, false);
    other.restore_expanded(saved);
    assert!(other.is_expanded(&t.0.join("a")));
}

#[test]
fn a_folder_that_is_gone_ends_up_collapsed_and_forgotten() {
    let t = Temp::new();
    t.file("a/x.txt");
    let (mut fs, mut tree) = (fs(), tree(&t, false));
    tree.restore_expanded([t.0.join("a"), t.0.join("missing")]);
    let rows = settle(&mut tree, &mut fs);
    assert_eq!(labels(&rows), expect(&[(0, "a"), (1, "x.txt")]));
    assert!(!tree.is_expanded(&t.0.join("missing")));
}

#[test]
fn entries_keep_their_identity_over_a_reload() {
    let t = Temp::new();
    t.file("keep.txt");
    t.file("gone.txt");
    let mut fs = fs();
    let first = {
        let (_, (entries, end)) = read_all(&mut fs, &t.0);
        assert_eq!(end, End::Complete);
        entries
    };
    let keep = first.iter().find(|e| e.label == "keep.txt").unwrap().id;
    let (mut tree, mut fs2) = (tree(&t, false), self::fs());
    let before = settle(&mut tree, &mut fs2);
    std::fs::remove_file(t.0.join("gone.txt")).unwrap();
    t.file("new.txt");
    tree.refresh(&mut fs2);
    let after = settle(&mut tree, &mut fs2);
    let id_of = |rows: &[Row], l: &str| rows.iter().find(|r| r.label == l).map(|r| r.id);
    assert_eq!(id_of(&before, "keep.txt"), id_of(&after, "keep.txt"));
    assert!(id_of(&before, "new.txt").is_none() && id_of(&after, "new.txt").is_some());
    let ids: std::collections::HashSet<_> = after.iter().map(|r| r.id).collect();
    assert_eq!(ids.len(), after.len());
    assert_ne!(keep.to_string(), "");
}

/// Reads a folder completely; returns the entries and `(batches, end)`.
fn read_all(fs: &mut Fs, dir: &Path) -> (usize, (Vec<Entry>, End)) {
    let generation = fs.load(dir);
    let (mut all, mut batches, mut end) = (Vec::new(), 0, None);
    let start = Instant::now();
    while end.is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "waited too long");
        for e in fs.poll(10_000) {
            match e {
                FsEvent::Batch {
                    generation: g,
                    entries,
                    ..
                } => {
                    assert_eq!(g, generation);
                    batches += 1;
                    all.extend(entries);
                }
                FsEvent::Finished {
                    generation: g,
                    end: e,
                    ..
                } => {
                    assert_eq!(g, generation);
                    end = Some(e);
                }
                FsEvent::Changed { .. } => {}
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    (batches, (all, end.unwrap_or(End::Cancelled)))
}

#[test]
fn names_are_bytes_and_links_are_objects_of_their_own() {
    let t = Temp::new();
    t.file("real.txt");
    std::fs::create_dir(t.0.join("dir")).unwrap();
    std::os::unix::fs::symlink(t.0.join("real.txt"), t.0.join("to-file")).unwrap();
    std::os::unix::fs::symlink(t.0.join("dir"), t.0.join("to-dir")).unwrap();
    std::os::unix::fs::symlink(t.0.join("nowhere"), t.0.join("broken")).unwrap();
    let odd = OsString::from_vec(vec![b'f', 0xff, b'o']);
    std::fs::write(t.0.join(&odd), "x").unwrap();

    let mut fs = fs();
    let (_, (entries, end)) = read_all(&mut fs, &t.0);
    assert_eq!(end, End::Complete);
    let by = |l: &str| entries.iter().find(|e| e.label == l).cloned().unwrap();
    assert_eq!(
        (by("to-file").kind, by("to-file").link),
        (Kind::File, Link::Valid)
    );
    assert_eq!(
        (by("to-dir").kind, by("to-dir").link),
        (Kind::Dir, Link::Valid)
    );
    assert_eq!(
        (by("broken").kind, by("broken").link),
        (Kind::Other, Link::Broken)
    );
    assert_eq!(by("real.txt").size, Some("real.txt".len() as u64));
    assert_eq!(by("dir").size, None);
    assert!(by("real.txt").modified.is_some());
    let weird = entries.iter().find(|e| e.name == odd).unwrap();
    assert_eq!(weird.label, "f\u{fffd}o");
    // The row path leads to the real file, not to the display name.
    assert!(t.0.join(&weird.name).is_file());
}

#[test]
fn hidden_means_a_leading_dot() {
    let t = Temp::new();
    t.file(".env");
    t.file("a.txt");
    let mut fs = fs();
    let (_, (entries, _)) = read_all(&mut fs, &t.0);
    let hidden: Vec<_> = entries
        .iter()
        .filter(|e| e.hidden)
        .map(|e| &e.label)
        .collect();
    assert_eq!(hidden, [".env"]);
}

#[test]
fn a_missing_or_forbidden_folder_is_an_error_not_an_empty_folder() {
    let t = Temp::new();
    let mut fs = fs();
    let (_, (entries, end)) = read_all(&mut fs, &t.0.join("nope"));
    assert!(entries.is_empty());
    assert_eq!(end, End::Failed(LoadError::NotFound));

    t.file("locked/x");
    std::fs::set_permissions(
        t.0.join("locked"),
        std::os::unix::fs::PermissionsExt::from_mode(0o000),
    )
    .unwrap();
    // The superuser may read it anyway.
    if std::fs::read_dir(t.0.join("locked")).is_err() {
        let (_, (_, end)) = read_all(&mut fs, &t.0.join("locked"));
        assert_eq!(end, End::Failed(LoadError::PermissionDenied));
    }
}

#[test]
fn a_big_folder_arrives_in_pieces_and_completely() {
    let t = Temp::new();
    for i in 0..100_000 {
        std::fs::write(t.0.join(format!("file-{i:06}.txt")), "").unwrap();
    }
    let mut fs = fs();
    let started = Instant::now();
    let (batches, (entries, end)) = read_all(&mut fs, &t.0);
    eprintln!("100000 entries read in {:?}", started.elapsed());
    assert_eq!(end, End::Complete);
    assert_eq!(entries.len(), 100_000);
    assert!(batches >= 50, "{batches} pieces");
    let ids: std::collections::HashSet<_> = entries.iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), 100_000);

    // The window thread only polls: even with the whole folder in the tree it stays quick.
    let (mut tree, mut fs) = (tree(&t, false), self::fs());
    let rows = settle(&mut tree, &mut fs);
    assert_eq!(rows.len(), 100_000);
    assert_eq!(rows[0].label, "file-000000.txt");
    let frame = Instant::now();
    for _ in 0..5 {
        let _ = tree.rows(&mut fs);
    }
    eprintln!("a frame of 100000 rows takes {:?}", frame.elapsed() / 5);
}

#[test]
fn a_newer_request_makes_the_older_answer_obsolete() {
    let t = Temp::new();
    for i in 0..5_000 {
        std::fs::write(t.0.join(format!("f{i}")), "").unwrap();
    }
    let mut fs = fs();
    fs.set_batch(100);
    let first = fs.load(&t.0);
    let second = fs.load(&t.0);
    assert!(second > first);
    let mut finished = Vec::new();
    let start = Instant::now();
    while finished.len() < 2 {
        assert!(start.elapsed() < Duration::from_secs(10), "waited too long");
        for e in fs.poll(10_000) {
            if let FsEvent::Finished {
                generation, end, ..
            } = e
            {
                finished.push((generation, end));
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    finished.sort_by_key(|(g, _)| *g);
    assert_eq!(finished[0].0, first);
    assert_eq!(finished[0].1, End::Cancelled);
    assert_eq!(finished[1], (second, End::Complete));
}

#[test]
fn an_answer_to_an_old_request_does_not_change_the_tree() {
    let t = Temp::new();
    t.file("a.txt");
    let (mut fs, mut tree) = (fs(), tree(&t, false));
    let _ = tree.rows(&mut fs);
    let stale = FsEvent::Batch {
        path: t.0.clone(),
        generation: Generation::default(),
        entries: Vec::new(),
    };
    assert!(!tree.apply(stale));
    let stale_end = FsEvent::Finished {
        path: t.0.clone(),
        generation: Generation::default(),
        end: End::Complete,
    };
    assert!(!tree.apply(stale_end));
    assert_eq!(tree.status(&t.0), Status::Loading);
}

#[test]
fn a_hanging_reading_times_out_and_only_blocks_its_own_lane() {
    // A reading that cannot be ended is made with a named pipe as "folder": opening it for
    // reading waits for a writer for ever. `read_dir` on a pipe fails at once, so the hang is
    // made with the deadline itself: zero time for a folder with many entries.
    let t = Temp::new();
    for i in 0..30_000 {
        std::fs::write(t.0.join(format!("f{i}")), "").unwrap();
    }
    let mut fs = fs();
    fs.set_deadline(Duration::from_millis(0));
    let (_, (_, end)) = read_all(&mut fs, &t.0);
    assert_eq!(end, End::Failed(LoadError::TimedOut));
    // The window was never blocked; and the next reading with time to spare works.
    fs.set_deadline(Duration::from_secs(30));
    let (_, (entries, end)) = read_all(&mut fs, &t.0);
    assert_eq!((entries.len(), end), (30_000, End::Complete));
}

#[test]
fn sorting_by_a_column_keeps_folders_first_and_turns_each_group_around() {
    let t = Temp::new();
    std::fs::write(t.0.join("big.txt"), "x".repeat(300)).unwrap();
    std::fs::write(t.0.join("small.rs"), "x").unwrap();
    std::fs::write(t.0.join("mid.md"), "x".repeat(20)).unwrap();
    std::fs::write(t.0.join("noext"), "").unwrap();
    std::fs::create_dir(t.0.join("zdir")).unwrap();
    std::fs::create_dir(t.0.join("adir")).unwrap();
    let (mut fs, mut tree) = (fs(), tree(&t, false));
    let names = |tree: &mut FolderTree, fs: &mut Fs| -> Vec<String> {
        settle(tree, fs).into_iter().map(|r| r.label).collect()
    };
    assert_eq!(
        names(&mut tree, &mut fs),
        ["adir", "zdir", "big.txt", "mid.md", "noext", "small.rs"]
    );
    tree.set_sort(Sort {
        key: SortKey::Size,
        descending: false,
    });
    assert_eq!(
        names(&mut tree, &mut fs),
        ["adir", "zdir", "noext", "small.rs", "mid.md", "big.txt"]
    );
    tree.set_sort(tree.sort().toggled(SortKey::Size));
    assert_eq!(
        names(&mut tree, &mut fs),
        ["zdir", "adir", "big.txt", "mid.md", "small.rs", "noext"]
    );
    tree.set_sort(Sort {
        key: SortKey::Kind,
        descending: false,
    });
    assert_eq!(
        names(&mut tree, &mut fs),
        ["adir", "zdir", "noext", "mid.md", "small.rs", "big.txt"]
    );
    // Clicking another column starts ascending again.
    assert_eq!(
        Sort {
            key: SortKey::Size,
            descending: true
        }
        .toggled(SortKey::Name),
        Sort::default()
    );
}

#[test]
fn hidden_files_can_be_shown_and_hidden_without_reading_again() {
    let t = Temp::new();
    t.file(".env");
    t.file("a.txt");
    let (mut fs, mut tree) = (fs(), tree(&t, false));
    assert_eq!(settle(&mut tree, &mut fs).len(), 2);
    tree.set_show_hidden(false);
    assert!(!tree.busy());
    let rows = tree.rows(&mut fs);
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].hidden);
    tree.set_show_hidden(true);
    assert_eq!(tree.rows(&mut fs).len(), 2);
}

#[test]
fn rows_carry_what_the_columns_show_and_are_kept_until_something_changes() {
    let t = Temp::new();
    t.file("a.txt");
    let (mut fs, mut tree) = (fs(), tree(&t, false));
    let rows = settle(&mut tree, &mut fs);
    assert_eq!(rows[0].size, Some(5));
    assert!(rows[0].modified.is_some());
    // Without a change the same rows come back; they are not made again.
    let first = tree.rows_ref(&mut fs).as_ptr();
    assert_eq!(tree.rows_ref(&mut fs).as_ptr(), first);
    tree.set_show_hidden(false);
    assert_eq!(tree.rows_ref(&mut fs).len(), 1);
}

#[test]
fn extensions_leave_out_dot_files_and_empty_ends() {
    assert_eq!(extension("a.tar.gz"), Some("gz"));
    assert_eq!(extension(".env"), None);
    assert_eq!(extension("noext"), None);
    assert_eq!(extension("trailing."), None);
}

#[test]
fn cancel_all_ends_every_running_request() {
    let t = Temp::new();
    for i in 0..5_000 {
        std::fs::write(t.0.join(format!("f{i}")), "").unwrap();
    }
    t.file("other/x");
    let mut fs = fs();
    fs.set_batch(50);
    fs.load(&t.0);
    fs.load(&t.0.join("other"));
    fs.cancel_all();
    let mut ended = Vec::new();
    let start = Instant::now();
    while ended.len() < 2 {
        assert!(start.elapsed() < Duration::from_secs(10), "waited too long");
        for e in fs.poll(10_000) {
            if let FsEvent::Finished { path, end, .. } = e {
                ended.push((path, end));
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // A reading that was quicker than the cancel may have finished; none runs on.
    assert!(!fs.is_loading(&t.0) && !fs.is_loading(&t.0.join("other")));
    assert!(
        ended
            .iter()
            .all(|(_, e)| matches!(e, End::Cancelled | End::Complete))
    );
}

/// Reads the folders of `lists` until none is loading any more.
fn settle_lists(lists: &mut Lists, fs: &mut Fs, paths: &[&Path]) {
    let start = Instant::now();
    loop {
        for e in fs.poll(10_000) {
            lists.apply(e);
        }
        if paths
            .iter()
            .all(|p| lists.get(p).is_some_and(|s| s.status != Status::Loading) && !fs.is_loading(p))
        {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "waited too long");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn lists_hold_the_folders_by_path_and_read_again_on_request() {
    let t = Temp::new();
    t.file("b.txt");
    t.file("zdir/x");
    t.file("adir/y");
    let (mut lists, mut fs) = (Lists::new(), fs());
    lists.request(&mut fs, &t.0);
    assert_eq!(lists.get(&t.0).map(|s| s.status), Some(Status::Loading));
    settle_lists(&mut lists, &mut fs, &[&t.0]);
    let slot = lists.get(&t.0).unwrap();
    let folders: Vec<_> = slot.folders().map(|e| e.label.as_str()).collect();
    assert_eq!(folders, ["adir", "zdir"]);
    assert_eq!(slot.entries.len(), 3);

    // Asking again does not read again; reloading does, and keeps the old content meanwhile.
    t.file("cdir/z");
    lists.request(&mut fs, &t.0);
    assert!(!fs.is_loading(&t.0));
    lists.reload(&mut fs, &t.0);
    assert_eq!(lists.get(&t.0).unwrap().entries.len(), 3);
    settle_lists(&mut lists, &mut fs, &[&t.0]);
    let folders: Vec<_> = lists
        .get(&t.0)
        .unwrap()
        .folders()
        .map(|e| e.label.clone())
        .collect();
    assert_eq!(folders, ["adir", "cdir", "zdir"]);

    // A folder that is not there is an error, not an empty folder.
    let missing = t.0.join("missing");
    lists.request(&mut fs, &missing);
    settle_lists(&mut lists, &mut fs, &[&missing]);
    let slot = lists.get(&missing).unwrap();
    assert_eq!(slot.status, Status::Failed);
    assert_eq!(slot.error, Some(LoadError::NotFound));
}

#[test]
fn lists_keep_a_limited_number_of_folders() {
    let t = Temp::new();
    for i in 0..80 {
        std::fs::create_dir(t.0.join(format!("d{i}"))).unwrap();
    }
    let (mut lists, mut fs) = (Lists::new(), fs());
    for i in 0..80 {
        let p = t.0.join(format!("d{i}"));
        lists.request(&mut fs, &p);
        settle_lists(&mut lists, &mut fs, &[&p]);
    }
    let kept = (0..80)
        .filter(|i| lists.get(&t.0.join(format!("d{i}"))).is_some())
        .count();
    assert_eq!(kept, 64);
    // The newest are still there.
    assert!(lists.get(&t.0.join("d79")).is_some());
    assert!(lists.get(&t.0.join("d0")).is_none());
}

/// Polls until a change of `dir` is reported, or `None` after `wait`.
fn wait_for_change(fs: &mut Fs, dir: &Path, wait: Duration) -> Option<Duration> {
    let start = Instant::now();
    while start.elapsed() < wait {
        let hit = fs
            .poll(100)
            .into_iter()
            .any(|e| matches!(e, FsEvent::Changed { path } if path == dir));
        if hit {
            return Some(start.elapsed());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}

#[test]
fn events_of_the_kernel_are_read_from_a_buffer_and_a_cut_one_is_dropped() {
    let event = |wd: i32, mask: u32, name: &[u8]| {
        let mut b = Vec::new();
        b.extend(wd.to_ne_bytes());
        b.extend(mask.to_ne_bytes());
        b.extend(0u32.to_ne_bytes());
        b.extend((name.len() as u32).to_ne_bytes());
        b.extend(name);
        b
    };
    let mut buf = event(3, 0x100, b"a\0\0\0");
    buf.extend(event(4, 0x200, b""));
    let all = crate::watch::parse(&buf);
    assert_eq!(all.len(), 2);
    assert_eq!((all[0].wd, all[0].mask), (3, 0x100));
    assert_eq!((all[1].wd, all[1].mask), (4, 0x200));
    // Cut in the middle of the second one, and in the middle of a header.
    assert_eq!(crate::watch::parse(&buf[..buf.len() - 1]).len(), 1);
    assert_eq!(crate::watch::parse(&buf[..10]).len(), 0);
    assert!(crate::watch::parse(&[]).is_empty());
}

#[test]
fn a_watched_folder_reports_a_burst_of_changes_once() {
    let t = Temp::new();
    let mut fs = fs();
    fs.watch_only(&std::iter::once(t.0.clone()).collect());
    assert!(fs.is_watched(&t.0));
    for i in 0..20 {
        t.file(&format!("f{i}"));
    }
    let first = wait_for_change(&mut fs, &t.0, Duration::from_secs(5));
    assert!(first.is_some(), "no change reported");
    // Nothing more comes for that burst.
    assert!(wait_for_change(&mut fs, &t.0, Duration::from_millis(600)).is_none());
    // A later change is reported again.
    std::fs::remove_file(t.0.join("f0")).unwrap();
    assert!(wait_for_change(&mut fs, &t.0, Duration::from_secs(5)).is_some());
}

#[test]
fn folders_that_are_dropped_or_missing_are_not_watched() {
    let t = Temp::new();
    let mut fs = fs();
    let missing = t.0.join("missing");
    fs.watch_only(&[t.0.clone(), missing.clone()].into_iter().collect());
    assert!(fs.is_watched(&t.0));
    assert!(!fs.is_watched(&missing));
    fs.watch_only(&std::collections::HashSet::new());
    assert!(!fs.is_watched(&t.0));
    t.file("x");
    assert!(wait_for_change(&mut fs, &t.0, Duration::from_millis(600)).is_none());
}

#[test]
fn a_tree_reads_a_changed_folder_again_and_keeps_what_it_shows_meanwhile() {
    let t = Temp::new();
    t.file("a.txt");
    let (mut tree, mut fs) = (
        FolderTree::new(t.0.clone(), Excludes::default(), false),
        fs(),
    );
    tree.set_show_hidden(false);
    tree.rows_ref(&mut fs);
    settle(&mut tree, &mut fs);
    assert_eq!(tree.rows_cached().len(), 1);
    let folders: std::collections::HashSet<PathBuf> = tree.folders().map(Path::to_owned).collect();
    fs.watch_only(&folders);
    t.file("b.txt");
    let start = Instant::now();
    loop {
        for e in fs.poll(1000) {
            match e {
                FsEvent::Changed { path } => tree.reload(&mut fs, &path),
                other => {
                    tree.apply(other);
                }
            }
        }
        if tree.rows_cached().len() == 2 && !tree.busy() {
            break;
        }
        tree.rows_ref(&mut fs);
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "never saw the new file"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    // A folder that is not loaded is left alone.
    tree.reload(&mut fs, &t.0.join("elsewhere"));
    assert!(!tree.busy());
}

mod trash_tests {
    use crate::trash::*;
    use std::path::PathBuf;

    #[test]
    fn info_files_round_trip_with_odd_names() {
        let odd = PathBuf::from(odd_name());
        let date = DeletionDate::parse("2026-12-06T15:04:05").unwrap();
        let text = format_info(&odd, date);
        assert!(text.contains("%0A") && text.contains("%FF"), "{text}");
        let info = parse_info(&text).unwrap();
        assert_eq!(info.path, odd);
        assert_eq!(info.deleted, Some(date));
        assert_eq!(date.to_string(), "2026-12-06T15:04:05");
    }

    fn odd_name() -> std::ffi::OsString {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(b"/home/u/a b\nc\xff%.txt".to_vec())
    }

    #[test]
    fn broken_info_files_are_not_trusted() {
        assert!(parse_info("").is_none());
        assert!(parse_info("[Trash Info]\nDeletionDate=2026-01-01T00:00:00\n").is_none());
        assert!(parse_info("[Other]\nPath=/x\n").is_none());
        assert!(DeletionDate::parse("2026-13-01T00:00:00").is_none());
        assert!(DeletionDate::parse("yesterday").is_none());
        let i = parse_info("[Trash Info]\nPath=/x\nDeletionDate=garbage\n").unwrap();
        assert_eq!(i.deleted, None);
    }

    #[test]
    fn dates_sort_and_convert() {
        let a = DeletionDate::parse("2026-12-06T15:04:05").unwrap();
        let b = DeletionDate::parse("2026-12-06T15:04:06").unwrap();
        let c = DeletionDate::parse("2027-01-01T00:00:00").unwrap();
        assert!(a.key() < b.key() && b.key() < c.key());
        assert_eq!(DeletionDate::parse("1970-01-01T00:00:00").unwrap().key(), 0);
        assert_eq!(
            DeletionDate::parse("2000-03-01T00:00:00").unwrap().key(),
            951_868_800
        );
        assert!(DeletionDate::now().year >= 2026);
    }

    #[test]
    fn listing_reads_items_orphans_and_relative_paths() {
        let base = std::env::temp_dir().join(format!("kit-fs-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let trash = base.join("drive/.Trash-1000");
        std::fs::create_dir_all(trash.join("files/dir")).unwrap();
        std::fs::create_dir_all(trash.join("info")).unwrap();
        std::fs::write(trash.join("files/a.txt"), "abc").unwrap();
        std::fs::write(
            trash.join("info/a.txt.trashinfo"),
            "[Trash Info]\nPath=docs/a.txt\nDeletionDate=2026-12-06T10:00:00\n",
        )
        .unwrap();
        std::fs::write(trash.join("info/gone.trashinfo"), "[Trash Info]\nPath=/x\n").unwrap();
        let l = list(std::slice::from_ref(&trash), Some(&base.join("home-trash")));
        assert!(l.complete);
        assert_eq!(l.items.len(), 2);
        let a = l.items.iter().find(|i| i.stored_name == "a.txt").unwrap();
        assert_eq!(
            a.original.as_deref(),
            Some(base.join("drive/docs/a.txt").as_path())
        );
        assert_eq!(a.size, Some(3));
        let d = l.items.iter().find(|i| i.stored_name == "dir").unwrap();
        assert!(d.original.is_none() && d.kind == crate::Kind::Dir);
        assert_eq!(l.orphan_infos.len(), 1);
        // A trash that does not exist is empty; one that cannot be read is not.
        assert!(list(&[base.join("none")], None).complete);
        let _ = std::fs::remove_dir_all(&base);
    }
}

// ---- the trash location ----

/// A trash folder with entries: (stored name, original place, info text present, content).
fn trash_with(t: &Temp, entries: &[(&str, &str, bool)]) -> PathBuf {
    let trash = t.0.join("Trash");
    std::fs::create_dir_all(trash.join("files")).unwrap();
    std::fs::create_dir_all(trash.join("info")).unwrap();
    for (stored, original, with_info) in entries {
        let target = trash.join("files").join(stored);
        if stored.ends_with('/') {
            std::fs::create_dir_all(&target).unwrap();
        } else {
            std::fs::write(&target, stored).unwrap();
        }
        if *with_info {
            let info = trash::info_path(&trash, std::ffi::OsStr::new(stored.trim_end_matches('/')));
            std::fs::write(
                info,
                format!(
                    "[Trash Info]\nPath={original}\nDeletionDate=2026-12-0{}T10:00:00\n",
                    stored.len() % 9 + 1
                ),
            )
            .unwrap();
        }
    }
    trash
}

fn trash_tree(trashes: Vec<PathBuf>) -> (FolderTree, Fs) {
    let mut fs = fs();
    fs.set_trashes(trashes);
    let tree = FolderTree::new(trash::location(), Excludes::default(), false);
    (tree, fs)
}

#[test]
fn the_trash_location_lists_every_trash_with_original_names_and_places() {
    let t = Temp::new();
    let one = trash_with(
        &t,
        &[
            ("b.txt", "/home/u/docs/b.txt", true),
            ("dir/", "/home/u/dir", true),
            ("lost", "", false),
        ],
    );
    let two_root = Temp::new();
    let two = trash_with(&two_root, &[("c.txt", "/mnt/x/c.txt", true)]);
    let (mut tree, mut fs) = trash_tree(vec![one.clone(), two.clone()]);
    let rows = settle(&mut tree, &mut fs);
    assert_eq!(
        labels(&rows),
        expect(&[(0, "dir"), (0, "b.txt"), (0, "c.txt"), (0, "lost")])
    );
    let b = rows.iter().find(|r| r.label == "b.txt").unwrap();
    // The path of a row is where the entry is stored, so that opening and operating work on it.
    assert_eq!(b.path, one.join("files/b.txt"));
    let meta = b.trash.as_ref().expect("the trash knows the entry");
    assert_eq!(meta.original, Some(PathBuf::from("/home/u/docs/b.txt")));
    assert!(meta.deleted.is_some());
    assert_eq!(meta.trash, one);
    let lost = rows.iter().find(|r| r.label == "lost").unwrap();
    assert_eq!(lost.trash.as_ref().unwrap().original, None);
    assert_eq!(tree.status(&trash::location()), Status::Ready);
}

#[test]
fn an_entry_whose_name_was_changed_by_the_trash_shows_the_original_name() {
    let t = Temp::new();
    // The trash stored the second `a.txt` as `a.2.txt`.
    let trash = trash_with(&t, &[("a.2.txt", "/home/u/other/a.txt", true)]);
    let (mut tree, mut fs) = trash_tree(vec![trash]);
    let rows = settle(&mut tree, &mut fs);
    assert_eq!(labels(&rows), expect(&[(0, "a.txt")]));
    assert!(rows[0].path.ends_with("files/a.2.txt"));
}

#[test]
fn a_trashed_folder_opens_in_place_and_shows_what_is_inside() {
    let t = Temp::new();
    let trash = trash_with(&t, &[("dir/", "/home/u/dir", true)]);
    std::fs::write(trash.join("files/dir/inner.txt"), "x").unwrap();
    let (mut tree, mut fs) = trash_tree(vec![trash.clone()]);
    let rows = settle(&mut tree, &mut fs);
    tree.expand(&rows[0].path);
    let rows = settle(&mut tree, &mut fs);
    assert_eq!(labels(&rows), expect(&[(0, "dir"), (1, "inner.txt")]));
    assert!(rows[1].trash.is_none());
}

#[test]
fn the_trash_sorts_by_place_and_by_date() {
    let t = Temp::new();
    let trash = trash_with(
        &t,
        &[
            ("b", "/z/b", true),
            ("c", "/a/c", true),
            ("d", "/m/d", true),
        ],
    );
    let (mut tree, mut fs) = trash_tree(vec![trash]);
    tree.set_sort(Sort {
        key: SortKey::Original,
        descending: false,
    });
    let rows = settle(&mut tree, &mut fs);
    assert_eq!(labels(&rows), expect(&[(0, "c"), (0, "d"), (0, "b")]));
    tree.set_sort(Sort {
        key: SortKey::Original,
        descending: true,
    });
    assert_eq!(
        labels(&settle(&mut tree, &mut fs)),
        expect(&[(0, "b"), (0, "d"), (0, "c")])
    );
    tree.set_sort(Sort {
        key: SortKey::Deleted,
        descending: false,
    });
    assert_eq!(settle(&mut tree, &mut fs).len(), 3);
}

#[test]
fn a_trash_that_cannot_be_read_completely_is_flagged_and_a_missing_one_is_empty() {
    let t = Temp::new();
    let (mut tree, mut fs) = trash_tree(vec![t.0.join("no-such-trash")]);
    assert!(settle(&mut tree, &mut fs).is_empty());
    assert_eq!(tree.status(&trash::location()), Status::Ready);
    // `files` is a file instead of a folder: the listing has a hole and says so (R9).
    let broken = t.0.join("broken");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("files"), "x").unwrap();
    let (mut tree, mut fs) = trash_tree(vec![broken]);
    settle(&mut tree, &mut fs);
    assert_eq!(tree.status(&trash::location()), Status::Incomplete);
}

#[test]
fn the_trash_location_is_read_again_when_something_is_trashed_or_removed() {
    let t = Temp::new();
    let trash = trash_with(&t, &[("a", "/x/a", true)]);
    let (mut tree, mut fs) = trash_tree(vec![trash.clone()]);
    settle(&mut tree, &mut fs);
    // The folders of the trash are watched in place of the location.
    tree.handle(&mut fs, Vec::new());
    assert!(fs.is_watched(&trash::location()));
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(trash.join("files/b"), "b").unwrap();
    let start = Instant::now();
    let mut changed = false;
    while start.elapsed() < Duration::from_secs(5) && !changed {
        let events = fs.poll(100);
        changed = events
            .iter()
            .any(|e| matches!(e, FsEvent::Changed { path } if trash::is_location(path)));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        changed,
        "the change of `files` is reported for the location"
    );
}

#[test]
fn the_device_of_a_path_is_known_for_what_exists() {
    let t = Temp::new();
    let file = t.file("a");
    let dir = crate::device(&t.0, true).expect("a folder has a device");
    assert_eq!(crate::device(&file, false), Some(dir));
    assert_eq!(crate::device(&t.0.join("missing"), false), None);
}
