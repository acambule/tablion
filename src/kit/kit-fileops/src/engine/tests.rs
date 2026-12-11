#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Tests of the engine on temporary folders. They run on the file system of `TMPDIR`; to run
//! them on another one (the FUSE drive of the project) set `KIT_FILEOPS_TEST_DIR`.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::time::Duration;

use rustix::io::Errno;

use super::control::{Collect, Control};
use super::protocol::*;
use super::run::{Hooks, TEMP_PREFIX, run, run_with};
use super::sys::Caps;
use super::{Engine, Journal, Recovered};

/// A folder of its own for one test, removed afterwards.
struct T(PathBuf);

impl T {
    fn new() -> Self {
        Self::in_base(
            &std::env::var_os("KIT_FILEOPS_TEST_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir),
        )
    }

    fn in_base(base: &Path) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!("kit-fileops-engine-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }

    fn write(&self, rel: &str, content: &str) -> PathBuf {
        let p = self.p(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, content).unwrap();
        p
    }

    fn dir(&self, rel: &str) -> PathBuf {
        let p = self.p(rel);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.p(rel)).unwrap()
    }

    fn names(&self, rel: &str) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.p(rel))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    /// No temporary entry is left anywhere below.
    fn assert_no_temp(&self) {
        fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let e = e.unwrap();
                if e.file_name().to_string_lossy().starts_with(TEMP_PREFIX) {
                    found.push(e.path());
                }
                if e.file_type().unwrap().is_dir() {
                    walk(&e.path(), found);
                }
            }
        }
        let mut found = Vec::new();
        walk(&self.0, &mut found);
        assert!(found.is_empty(), "temporary entries left: {found:?}");
    }
}

impl Drop for T {
    fn drop(&mut self) {
        // Folders without permission could not be removed.
        fn open_up(dir: &Path) {
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755));
            if let Ok(rd) = std::fs::read_dir(dir) {
                for e in rd.flatten() {
                    if e.file_type().is_ok_and(|t| t.is_dir()) {
                        open_up(&e.path());
                    }
                }
            }
        }
        open_up(&self.0);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn do_run(op: Operation, conflicts: ConflictPolicy, errors: ErrorPolicy) -> Report {
    let req = OperationRequest::new(op)
        .conflicts(conflicts)
        .errors(errors);
    run(JobId(1), &req, &Control::new(), &mut Collect::default())
}

fn copy(from: &[&Path], to: &Path, conflicts: ConflictPolicy) -> Report {
    do_run(
        Operation::Copy {
            sources: from.iter().map(Operand::new).collect(),
            dest_dir: RawPath::new(to),
        },
        conflicts,
        ErrorPolicy::Skip,
    )
}

fn mv(from: &[&Path], to: &Path, conflicts: ConflictPolicy) -> Report {
    do_run(
        Operation::Move {
            sources: from.iter().map(Operand::new).collect(),
            dest_dir: RawPath::new(to),
        },
        conflicts,
        ErrorPolicy::Skip,
    )
}

fn delete(paths: &[&Path]) -> Report {
    do_run(
        Operation::Delete {
            sources: paths.iter().map(Operand::new).collect(),
        },
        ConflictPolicy::Always(Resolution::Skip),
        ErrorPolicy::Skip,
    )
}

const SKIP: ConflictPolicy = ConflictPolicy::Always(Resolution::Skip);
const OVERWRITE: ConflictPolicy = ConflictPolicy::Always(Resolution::Overwrite);
const KEEP: ConflictPolicy = ConflictPolicy::Always(Resolution::KeepBoth);
const MERGE: ConflictPolicy = ConflictPolicy::Always(Resolution::Merge);

/// Whether the file system keeps modes and enforces them (not every FUSE drive does).
fn enforces_modes(t: &T) -> bool {
    let probe = t.write("mode-probe", "x");
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o000)).unwrap();
    let kept = std::fs::metadata(&probe).unwrap().permissions().mode() & 0o777 == 0;
    let blocked = std::fs::File::open(&probe).is_err();
    let _ = std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o600));
    let _ = std::fs::remove_file(&probe);
    kept && blocked
}

/// Whether the file system takes any name (a FUSE drive may refuse line breaks or bytes that
/// are not UTF-8).
fn takes_odd_names(t: &T) -> bool {
    let name = OsString::from_vec(b"odd\xff\nname".to_vec());
    let path = t.0.join(&name);
    let ok = std::fs::write(&path, "x").is_ok();
    let _ = std::fs::remove_file(&path);
    ok
}

fn is_root() -> bool {
    std::fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0)
}

// ---- creating and renaming ------------------------------------------------------------

#[test]
fn create_makes_file_folder_and_link_and_never_replaces() {
    let t = T::new();
    let make = |op| do_run(op, SKIP, ErrorPolicy::Skip);
    let parent = RawPath::new(&t.0);
    let r = make(Operation::CreateFile {
        parent: parent.clone(),
        name: "a.txt".into(),
    });
    assert_eq!(r.outcome, Outcome::Completed);
    assert!(t.p("a.txt").is_file());
    let r = make(Operation::CreateDir {
        parent: parent.clone(),
        name: "d".into(),
    });
    assert_eq!(r.outcome, Outcome::Completed);
    let r = make(Operation::CreateSymlink {
        parent: parent.clone(),
        name: "l".into(),
        target: "does/not/exist".into(),
    });
    assert_eq!(r.outcome, Outcome::Completed);
    assert_eq!(
        std::fs::read_link(t.p("l")).unwrap(),
        Path::new("does/not/exist")
    );
    // A second time: refused, nothing changes.
    std::fs::write(t.p("a.txt"), "keep").unwrap();
    let r = make(Operation::CreateFile {
        parent,
        name: "a.txt".into(),
    });
    assert_eq!(r.outcome, Outcome::CompletedWithProblems);
    assert_eq!(r.failures[0].kind, ErrorKind::Exists);
    assert_eq!(t.read("a.txt"), "keep");
}

#[test]
fn create_checks_names_but_allows_odd_ones() {
    let t = T::new();
    for bad in [".", "..", "", "a/b"] {
        let r = do_run(
            Operation::CreateFile {
                parent: RawPath::new(&t.0),
                name: bad.into(),
            },
            SKIP,
            ErrorPolicy::Skip,
        );
        assert_eq!(r.failures[0].kind, ErrorKind::InvalidName, "{bad:?}");
    }
    let long = "x".repeat(256);
    let r = do_run(
        Operation::CreateFile {
            parent: RawPath::new(&t.0),
            name: long.as_str().into(),
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.failures[0].kind, ErrorKind::NameTooLong);
    // Spaces, line breaks and bytes that are not UTF-8 are names like any other.
    if !takes_odd_names(&t) {
        return;
    }
    let odd = RawPath::from_bytes(b" lead\nbreak\xff\xfe trail ".to_vec());
    let r = do_run(
        Operation::CreateFile {
            parent: RawPath::new(&t.0),
            name: odd.clone(),
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.outcome, Outcome::Completed);
    assert!(t.0.join(odd.as_os_str()).exists());
}

fn many(items: &[(&Path, &str)]) -> Operation {
    Operation::RenameMany {
        items: items
            .iter()
            .map(|(path, to)| RenameItem {
                source: Operand::new(path),
                new_name: (*to).into(),
            })
            .collect(),
    }
}

fn mode_of(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o7777
}

#[test]
fn set_mode_changes_the_permission_bits_of_one_entry_only() {
    let t = T::new();
    let f = t.write("f", "x");
    let d = t.dir("d");
    let set = |op: Operand, mode: u32| {
        do_run(
            Operation::SetMode { target: op, mode },
            SKIP,
            ErrorPolicy::Skip,
        )
    };
    let r = set(Operand::new(&f), 0o640);
    assert_eq!(r.outcome, Outcome::Completed);
    assert_eq!(mode_of(&f), 0o640);
    // A folder: only itself, not what is in it.
    t.write("d/inner", "i");
    let inner_before = mode_of(&t.p("d/inner"));
    set(Operand::new(&d), 0o750);
    assert_eq!(mode_of(&d), 0o750);
    assert_eq!(mode_of(&t.p("d/inner")), inner_before);
    // The bits above the permissions stay (sticky here), and bits above 0o777 in the request
    // are not taken.
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o1755)).unwrap();
    set(Operand::new(&d), 0o4700);
    assert_eq!(mode_of(&d), 0o1700);
}

#[test]
fn set_mode_checks_what_was_chosen_and_never_follows_a_link() {
    let t = T::new();
    let f = t.write("f", "x");
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
    let link = t.p("link");
    symlink(&f, &link).unwrap();
    let set = |op: Operand, mode: u32| {
        do_run(
            Operation::SetMode { target: op, mode },
            SKIP,
            ErrorPolicy::Skip,
        )
    };
    let r = set(Operand::new(&link), 0o777);
    assert_eq!(r.failures[0].kind, ErrorKind::Unsupported);
    assert_eq!(mode_of(&f), 0o600);
    // Another object than the one that was chosen (rule R5).
    let wrong = Identity { dev: 1, ino: 1 };
    let r = set(Operand::expecting(&f, wrong), 0o777);
    assert_eq!(r.failures[0].kind, ErrorKind::Changed);
    assert_eq!(mode_of(&f), 0o600);
    // The right one.
    let meta = std::fs::metadata(&f).unwrap();
    let ident = Identity {
        dev: meta.dev(),
        ino: meta.ino(),
    };
    let r = set(Operand::expecting(&f, ident), 0o644);
    assert_eq!(r.outcome, Outcome::Completed);
    assert_eq!(mode_of(&f), 0o644);
    let r = set(Operand::new(t.p("nothing")), 0o644);
    assert_eq!(r.failures[0].kind, ErrorKind::NotFound);
}

#[test]
fn rename_many_renames_all_and_may_swap_names() {
    let t = T::new();
    let (a, b, c) = (t.write("a", "A"), t.write("b", "B"), t.write("c", "C"));
    // A swap and a chain: a -> b, b -> a, c -> d.
    let r = do_run(
        many(&[(&a, "b"), (&b, "a"), (&c, "d")]),
        SKIP,
        ErrorPolicy::Abort,
    );
    assert_eq!(r.outcome, Outcome::Completed);
    assert_eq!(r.items.len(), 3);
    assert_eq!(
        (t.read("a"), t.read("b"), t.read("d")),
        ("B".into(), "A".into(), "C".into())
    );
    assert!(
        !t.names(".")
            .iter()
            .any(|n| n.starts_with(".tablion-rename-"))
    );
    // A name that another entry of the job frees: a -> x, then d -> a.
    let (a, d) = (t.p("a"), t.p("d"));
    let r = do_run(many(&[(&d, "a2"), (&a, "d")]), SKIP, ErrorPolicy::Abort);
    assert_eq!(r.outcome, Outcome::Completed);
    assert_eq!((t.read("a2"), t.read("d")), ("C".into(), "B".into()));
    // Nothing to change is no error.
    let r = do_run(many(&[(&t.p("b"), "b")]), SKIP, ErrorPolicy::Abort);
    assert_eq!(r.outcome, Outcome::Completed);
}

#[test]
fn rename_many_undoes_everything_when_one_step_fails() {
    let t = T::new();
    let (a, b) = (t.write("a", "A"), t.write("b", "B"));
    t.write("taken", "T");
    // The second target belongs to someone outside of the job: it is never replaced, and the
    // first rename is taken back.
    let r = do_run(many(&[(&a, "a2"), (&b, "taken")]), SKIP, ErrorPolicy::Abort);
    assert_ne!(r.outcome, Outcome::Completed);
    assert_eq!(r.failures[0].kind, ErrorKind::Exists);
    assert!(r.items.iter().all(|i| i.status == ItemStatus::Failed));
    assert_eq!(
        (t.read("a"), t.read("b"), t.read("taken")),
        ("A".into(), "B".into(), "T".into())
    );
    assert!(!t.p("a2").exists());
    // The same with the way over temporary names (a swap next to the failing one).
    let r = do_run(
        many(&[(&a, "b"), (&b, "a"), (&t.p("taken"), "a")]),
        SKIP,
        ErrorPolicy::Abort,
    );
    assert_ne!(r.outcome, Outcome::Completed);
    assert_eq!(
        (t.read("a"), t.read("b"), t.read("taken")),
        ("A".into(), "B".into(), "T".into())
    );
    assert!(
        !t.names(".")
            .iter()
            .any(|n| n.starts_with(".tablion-rename-"))
    );
    // An entry that is not the one that was chosen stops the job before anything changes.
    let wrong = Identity { dev: 1, ino: 1 };
    let op = Operation::RenameMany {
        items: vec![
            RenameItem {
                source: Operand::new(&a),
                new_name: "a3".into(),
            },
            RenameItem {
                source: Operand::expecting(&b, wrong),
                new_name: "b3".into(),
            },
        ],
    };
    let r = do_run(op, SKIP, ErrorPolicy::Abort);
    assert_eq!(r.failures[0].kind, ErrorKind::Changed);
    assert_eq!((t.read("a"), t.read("b")), ("A".into(), "B".into()));
}

#[test]
fn rename_never_replaces_and_checks_what_was_chosen() {
    let t = T::new();
    let a = t.write("a", "A");
    t.write("b", "B");
    let rename = |source: Operand, to: &str| {
        do_run(
            Operation::Rename {
                source,
                new_name: to.into(),
            },
            SKIP,
            ErrorPolicy::Skip,
        )
    };
    let r = rename(Operand::new(&a), "b");
    assert_eq!(r.failures[0].kind, ErrorKind::Exists);
    assert_eq!((t.read("a"), t.read("b")), ("A".into(), "B".into()));
    let r = rename(Operand::new(&a), "c");
    assert_eq!(r.outcome, Outcome::Completed);
    assert_eq!(r.items[0].target, Some(RawPath::new(t.p("c"))));
    assert_eq!(t.read("c"), "A");
    // Another object than the one that was chosen (rule R5).
    let wrong = Identity { dev: 1, ino: 1 };
    let r = rename(Operand::expecting(t.p("c"), wrong), "d");
    assert_eq!(r.failures[0].kind, ErrorKind::Changed);
    assert!(t.p("c").exists() && !t.p("d").exists());
    // Only the case changes.
    let r = rename(Operand::new(t.p("c")), "C");
    assert_eq!(r.outcome, Outcome::Completed);
    assert!(t.names(".").contains(&"C".to_owned()));
}

// ---- copying ----------------------------------------------------------------------------

#[test]
fn copy_keeps_content_mode_and_times_and_leaves_nothing_behind() {
    let t = T::new();
    let src = t.write("src/file.txt", "hello");
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o640)).unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    std::fs::File::options()
        .write(true)
        .open(&src)
        .unwrap()
        .set_modified(old)
        .unwrap();
    t.dir("dst");
    let r = copy(&[&src], &t.p("dst"), SKIP);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(t.read("dst/file.txt"), "hello");
    let (a, b) = (
        std::fs::metadata(&src).unwrap(),
        std::fs::metadata(t.p("dst/file.txt")).unwrap(),
    );
    // The mode the source really has (a FUSE drive may not keep the one that was set).
    assert_eq!(
        a.permissions().mode() & 0o7777,
        b.permissions().mode() & 0o7777
    );
    if enforces_modes(&t) {
        assert_eq!(b.permissions().mode() & 0o7777, 0o640);
    }
    assert_eq!(a.mtime(), b.mtime());
    assert_eq!(r.items[0].target, Some(RawPath::new(t.p("dst/file.txt"))));
    assert_eq!(r.done.files, 1);
    t.assert_no_temp();
}

#[test]
fn copy_can_verify_the_content() {
    let t = T::new();
    let src = t.write("src/f.txt", "content to compare");
    t.dir("dst");
    let req = OperationRequest::new(Operation::Copy {
        sources: vec![Operand::new(&src)],
        dest_dir: RawPath::new(t.p("dst")),
    })
    .verify(Verify::Content);
    let r = run(JobId(1), &req, &Control::new(), &mut Collect::default());
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(t.read("dst/f.txt"), "content to compare");
}

#[test]
fn copy_of_a_tree_copies_links_as_links() {
    let t = T::new();
    t.write("src/tree/a.txt", "a");
    t.write("src/tree/sub/b.txt", "b");
    t.dir("src/tree/empty");
    t.write("src/outside.txt", "outside");
    symlink("a.txt", t.p("src/tree/link-file")).unwrap();
    symlink("../sub-does-not-exist", t.p("src/tree/dangling")).unwrap();
    symlink("../../src", t.p("src/tree/sub/to-folder")).unwrap();
    t.dir("dst");
    let r = copy(&[&t.p("src/tree")], &t.p("dst"), SKIP);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(t.read("dst/tree/sub/b.txt"), "b");
    assert!(t.p("dst/tree/empty").is_dir());
    for (link, target) in [
        ("dst/tree/link-file", "a.txt"),
        ("dst/tree/dangling", "../sub-does-not-exist"),
        ("dst/tree/sub/to-folder", "../../src"),
    ] {
        let m = std::fs::symlink_metadata(t.p(link)).unwrap();
        assert!(m.file_type().is_symlink(), "{link}");
        assert_eq!(std::fs::read_link(t.p(link)).unwrap(), Path::new(target));
    }
    // The link to a folder was not followed: nothing of src/ doubled below the link.
    assert_eq!(
        t.names("dst/tree"),
        ["a.txt", "dangling", "empty", "link-file", "sub"]
    );
    t.assert_no_temp();
}

#[test]
fn copy_handles_names_that_are_not_utf8() {
    let t = T::new();
    if !takes_odd_names(&t) {
        return;
    }
    let name = OsString::from_vec(b"na\xffme\nwith break".to_vec());
    let src = t.0.join("src").join(&name);
    std::fs::create_dir_all(src.parent().unwrap()).unwrap();
    std::fs::write(&src, "x").unwrap();
    t.dir("dst");
    let r = copy(&[&src], &t.p("dst"), SKIP);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(
        std::fs::read_to_string(t.0.join("dst").join(&name)).unwrap(),
        "x"
    );
    // And it survives the protocol.
    let json = serde_json::to_string(&r).unwrap();
    let back: Report = serde_json::from_str(&json).unwrap();
    assert_eq!(back, r);
}

#[test]
fn copy_keeps_holes_in_sparse_files() {
    let t = T::new();
    let src = t.p("sparse");
    {
        use std::os::unix::fs::FileExt;
        let f = std::fs::File::create(&src).unwrap();
        f.set_len(16 * 1024 * 1024).unwrap();
        f.write_at(b"start", 0).unwrap();
        f.write_at(b"middle", 8 * 1024 * 1024).unwrap();
        f.write_at(b"end", 16 * 1024 * 1024 - 3).unwrap();
    }
    t.dir("dst");
    let r = copy(&[&src], &t.p("dst"), SKIP);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    let (a, b) = (
        std::fs::read(&src).unwrap(),
        std::fs::read(t.p("dst/sparse")).unwrap(),
    );
    assert!(a == b, "content differs");
    let (sa, sb) = (
        std::fs::metadata(&src).unwrap().blocks(),
        std::fs::metadata(t.p("dst/sparse")).unwrap().blocks(),
    );
    // Where the source is really sparse, the copy is too (not every file system is).
    if sa * 512 < 4 * 1024 * 1024 {
        assert!(
            sb * 512 < 8 * 1024 * 1024,
            "copy is not sparse: {sb} blocks, source {sa}"
        );
    }
}

#[test]
fn copy_of_a_fifo_creates_a_fifo() {
    let t = T::new();
    let fifo = t.p("pipe");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &fifo,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_bits_truncate(0o600),
        0,
    )
    .unwrap();
    t.dir("dst");
    let r = copy(&[&fifo], &t.p("dst"), SKIP);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    use std::os::unix::fs::FileTypeExt;
    assert!(
        std::fs::symlink_metadata(t.p("dst/pipe"))
            .unwrap()
            .file_type()
            .is_fifo()
    );
}

#[test]
fn copy_refuses_a_target_inside_the_source() {
    let t = T::new();
    t.write("tree/a", "a");
    t.dir("tree/inner/deeper");
    for dest in ["tree", "tree/inner/deeper"] {
        let r = copy(&[&t.p("tree")], &t.p(dest), KEEP);
        assert_eq!(r.failures[0].kind, ErrorKind::IntoItself, "{dest}");
        assert_eq!(r.items[0].status, ItemStatus::Failed);
    }
    // Also through a link to the folder.
    symlink(t.p("tree/inner"), t.p("via-link")).unwrap();
    let r = copy(&[&t.p("tree")], &t.p("via-link"), KEEP);
    assert_eq!(r.failures[0].kind, ErrorKind::IntoItself);
    assert_eq!(t.names("tree"), ["a", "inner"]);
    let r = mv(&[&t.p("tree")], &t.p("tree/inner"), KEEP);
    assert_eq!(r.failures[0].kind, ErrorKind::IntoItself);
    assert!(t.p("tree/a").exists());
}

#[test]
fn copy_checks_the_identity_of_the_sources() {
    let t = T::new();
    let src = t.write("src/a", "a");
    t.dir("dst");
    let r = do_run(
        Operation::Copy {
            sources: vec![Operand::expecting(&src, Identity { dev: 7, ino: 7 })],
            dest_dir: RawPath::new(t.p("dst")),
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.failures[0].kind, ErrorKind::Changed);
    assert!(t.names("dst").is_empty());
    // A source that is gone is an error, not an empty copy.
    let r = copy(&[&t.p("src/none")], &t.p("dst"), SKIP);
    assert_eq!(r.failures[0].kind, ErrorKind::NotFound);
}

// ---- conflicts --------------------------------------------------------------------------

fn conflict_setup(t: &T) -> (PathBuf, PathBuf) {
    let src = t.write("src/f.txt", "new");
    t.write("dst/f.txt", "old");
    (src, t.p("dst"))
}

#[test]
fn conflict_skip_overwrite_keep_both() {
    let t = T::new();
    let (src, dst) = conflict_setup(&t);
    let r = copy(&[&src], &dst, SKIP);
    assert_eq!(r.items[0].status, ItemStatus::Skipped);
    assert_eq!(t.read("dst/f.txt"), "old");

    let r = copy(&[&src], &dst, KEEP);
    assert_eq!(r.items[0].target, Some(RawPath::new(t.p("dst/f (2).txt"))));
    assert_eq!(
        (t.read("dst/f.txt"), t.read("dst/f (2).txt")),
        ("old".into(), "new".into())
    );
    let r = copy(&[&src], &dst, KEEP);
    assert_eq!(r.items[0].target, Some(RawPath::new(t.p("dst/f (3).txt"))));

    let r = copy(&[&src], &dst, OVERWRITE);
    assert_eq!(r.outcome, Outcome::Completed);
    assert_eq!(t.read("dst/f.txt"), "new");
    t.assert_no_temp();
}

#[test]
fn conflict_without_an_answer_cancels_and_changes_nothing() {
    let t = T::new();
    let (src, dst) = conflict_setup(&t);
    let r = copy(&[&src], &dst, ConflictPolicy::Ask);
    assert_eq!(r.outcome, Outcome::Cancelled);
    assert_eq!(t.read("dst/f.txt"), "old");
    t.assert_no_temp();
}

#[test]
fn copy_onto_itself_cannot_overwrite() {
    let t = T::new();
    let src = t.write("a/f.txt", "x");
    let r = copy(&[&src], &t.p("a"), OVERWRITE);
    // Overwrite is not on offer for the same entry: skipped.
    assert_eq!(r.items[0].status, ItemStatus::Skipped);
    assert_eq!(t.read("a/f.txt"), "x");
    let r = copy(&[&src], &t.p("a"), KEEP);
    assert_eq!(t.read("a/f (2).txt"), "x");
    assert_eq!(r.outcome, Outcome::Completed);
}

#[test]
fn folders_merge_and_a_file_does_not_replace_a_folder() {
    let t = T::new();
    t.write("src/box/new.txt", "n");
    t.write("src/box/both.txt", "from src");
    t.write("dst/box/old.txt", "o");
    t.write("dst/box/both.txt", "from dst");
    let r = copy(&[&t.p("src/box")], &t.p("dst"), MERGE);
    assert_eq!(r.outcome, Outcome::CompletedWithProblems, "{r:?}");
    assert_eq!(t.names("dst/box"), ["both.txt", "new.txt", "old.txt"]);
    // Files inside conflict too; with Merge as the only answer they are skipped.
    assert_eq!(t.read("dst/box/both.txt"), "from dst");

    t.write("src2/thing", "file");
    t.dir("dst2/thing");
    t.write("dst2/thing/keep", "k");
    let r = copy(&[&t.p("src2/thing")], &t.p("dst2"), OVERWRITE);
    assert_eq!(r.items[0].status, ItemStatus::Skipped);
    assert_eq!(t.read("dst2/thing/keep"), "k");
    // A file can sit next to the folder.
    let r = copy(&[&t.p("src2/thing")], &t.p("dst2"), KEEP);
    assert_eq!(t.read("dst2/thing (2)"), "file");
    assert_eq!(r.outcome, Outcome::Completed);
}

#[test]
fn a_target_that_appears_during_the_copy_is_not_lost() {
    /// Creates the target once, just before the file is put in its place.
    struct Appears(&'static str, std::cell::Cell<bool>);
    impl Hooks for Appears {
        fn before_place(&self, target: &Path) {
            if !self.1.replace(true) {
                std::fs::write(target, self.0).unwrap();
            }
        }
    }
    for (policy, newcomer, copied) in [
        (SKIP, "newcomer", None),
        (KEEP, "newcomer", Some("f (2).txt")),
        (OVERWRITE, "src content", None),
    ] {
        let t = T::new();
        let src = t.write("src/f.txt", "src content");
        t.dir("dst");
        let req = OperationRequest::new(Operation::Copy {
            sources: vec![Operand::new(&src)],
            dest_dir: RawPath::new(t.p("dst")),
        })
        .conflicts(policy)
        .errors(ErrorPolicy::Skip);
        let r = run_with(
            JobId(1),
            &req,
            &Control::new(),
            &mut Collect::default(),
            &Appears("newcomer", Default::default()),
        );
        assert_eq!(t.read("dst/f.txt"), newcomer, "{policy:?}: {r:?}");
        if let Some(name) = copied {
            assert_eq!(t.read(&format!("dst/{name}")), "src content");
        }
        t.assert_no_temp();
    }
}

// ---- failures ---------------------------------------------------------------------------

#[test]
fn a_full_disk_leaves_no_half_file_and_keeps_the_old_one() {
    struct Full;
    impl Hooks for Full {
        fn after_chunk(&self, _copied: u64, _c: &Control) -> Option<Errno> {
            Some(Errno::NOSPC)
        }
    }
    let t = T::new();
    let src = t.write("src/f.txt", "new content");
    t.write("dst/f.txt", "old content");
    t.write("dst/other.txt", "o");
    let req = OperationRequest::new(Operation::Copy {
        sources: vec![Operand::new(&src)],
        dest_dir: RawPath::new(t.p("dst")),
    })
    .conflicts(OVERWRITE)
    .errors(ErrorPolicy::Skip);
    let r = run_with(
        JobId(1),
        &req,
        &Control::new(),
        &mut Collect::default(),
        &Full,
    );
    assert_eq!(r.failures[0].kind, ErrorKind::NoSpace);
    assert_eq!(r.outcome, Outcome::CompletedWithProblems);
    assert_eq!(t.read("dst/f.txt"), "old content");
    t.assert_no_temp();
    // With the policy "abort" the job stops at the first error.
    let req = OperationRequest::new(Operation::Copy {
        sources: vec![Operand::new(&src), Operand::new(t.write("src/g.txt", "g"))],
        dest_dir: RawPath::new(t.p("dst")),
    })
    .conflicts(OVERWRITE)
    .errors(ErrorPolicy::Abort);
    let r = run_with(
        JobId(2),
        &req,
        &Control::new(),
        &mut Collect::default(),
        &Full,
    );
    assert_eq!(r.outcome, Outcome::Aborted);
    assert_eq!(r.items[1].status, ItemStatus::Untouched);
    assert!(!t.p("dst/g.txt").exists());
}

#[test]
fn missing_rights_are_reported_per_entry() {
    let t = T::new();
    if is_root() || !enforces_modes(&t) {
        return;
    }
    let a = t.write("src/a.txt", "a");
    let b = t.write("src/b.txt", "b");
    let secret = t.write("src/secret.txt", "s");
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();
    t.dir("dst");
    let r = copy(&[&a, &secret, &b], &t.p("dst"), SKIP);
    assert_eq!(r.outcome, Outcome::CompletedWithProblems);
    assert_eq!(r.failures.len(), 1);
    assert_eq!(r.failures[0].kind, ErrorKind::PermissionDenied);
    assert_eq!(
        r.items.iter().map(|i| i.status).collect::<Vec<_>>(),
        [ItemStatus::Done, ItemStatus::Failed, ItemStatus::Done]
    );
    assert_eq!(t.names("dst"), ["a.txt", "b.txt"]);
    t.assert_no_temp();

    // No right to write into the target.
    t.dir("locked");
    std::fs::set_permissions(t.p("locked"), std::fs::Permissions::from_mode(0o500)).unwrap();
    let r = copy(&[&a], &t.p("locked"), SKIP);
    assert_eq!(r.failures[0].kind, ErrorKind::PermissionDenied);
    assert!(t.names("locked").is_empty());
    // And none to delete inside of it.
    t.write("locked2/x", "x");
    std::fs::set_permissions(t.p("locked2"), std::fs::Permissions::from_mode(0o500)).unwrap();
    let r = delete(&[&t.p("locked2")]);
    assert_eq!(r.outcome, Outcome::CompletedWithProblems);
    assert!(t.p("locked2/x").exists());
}

#[test]
fn cancel_in_the_middle_removes_the_half_file() {
    struct CancelAt;
    impl Hooks for CancelAt {
        fn after_chunk(&self, copied: u64, c: &Control) -> Option<Errno> {
            if copied >= 4 * 1024 * 1024 {
                c.cancel();
            }
            None
        }
    }
    let t = T::new();
    let big = t.p("src/big.bin");
    std::fs::create_dir_all(big.parent().unwrap()).unwrap();
    std::fs::write(&big, vec![7u8; 20 * 1024 * 1024]).unwrap();
    let small = t.write("src/z.txt", "z");
    t.dir("dst");
    let req = OperationRequest::new(Operation::Copy {
        sources: vec![Operand::new(&big), Operand::new(&small)],
        dest_dir: RawPath::new(t.p("dst")),
    })
    .conflicts(SKIP);
    let control = Control::new();
    let mut host = Collect::default();
    let r = run_with(JobId(1), &req, &control, &mut host, &CancelAt);
    assert_eq!(r.outcome, Outcome::Cancelled);
    assert!(t.names("dst").is_empty(), "{:?}", t.names("dst"));
    assert_eq!(r.items[0].status, ItemStatus::Untouched);
    assert!(matches!(host.events.last(), Some(Event::Finished(_))));
    // The source is whole.
    assert_eq!(std::fs::metadata(&big).unwrap().len(), 20 * 1024 * 1024);
}

#[test]
fn a_job_cancelled_before_it_starts_does_nothing() {
    let t = T::new();
    let src = t.write("src/a", "a");
    t.dir("dst");
    let req = OperationRequest::new(Operation::Copy {
        sources: vec![Operand::new(&src)],
        dest_dir: RawPath::new(t.p("dst")),
    });
    let control = Control::new();
    control.cancel();
    let r = run(JobId(1), &req, &control, &mut Collect::default());
    assert_eq!(r.outcome, Outcome::Cancelled);
    assert!(t.names("dst").is_empty());
}

// ---- file systems with less ----------------------------------------------------------

#[test]
fn without_renameat2_the_engine_uses_a_link_and_then_a_check() {
    struct Weak(Caps);
    impl Hooks for Weak {
        fn initial_caps(&self) -> Caps {
            self.0
        }
    }
    for (caps, expect_weak) in [
        (
            Caps {
                noreplace: false,
                link: true,
            },
            false,
        ),
        (
            Caps {
                noreplace: false,
                link: false,
            },
            true,
        ),
    ] {
        let t = T::new();
        let src = t.write("src/f.txt", "new");
        t.write("dst/f.txt", "old");
        t.dir("dst2");
        let req = |dest: &str, policy| {
            OperationRequest::new(Operation::Copy {
                sources: vec![Operand::new(&src)],
                dest_dir: RawPath::new(t.p(dest)),
            })
            .conflicts(policy)
        };
        let hooks = Weak(caps);
        let r = run_with(
            JobId(1),
            &req("dst2", SKIP),
            &Control::new(),
            &mut Collect::default(),
            &hooks,
        );
        assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
        assert_eq!(t.read("dst2/f.txt"), "new");
        assert_eq!(
            r.warnings.iter().any(|(_, w)| *w == Warning::WeakReplace),
            expect_weak
        );
        // Names that are taken are still found.
        let r = run_with(
            JobId(2),
            &req("dst", KEEP),
            &Control::new(),
            &mut Collect::default(),
            &hooks,
        );
        assert_eq!(t.read("dst/f.txt"), "old");
        assert_eq!(t.read("dst/f (2).txt"), "new", "{r:?}");
        t.assert_no_temp();
    }
}

// ---- moving -----------------------------------------------------------------------------

#[test]
fn move_within_a_file_system_renames() {
    let t = T::new();
    let a = t.write("src/a.txt", "a");
    t.write("src/dir/b.txt", "b");
    t.dir("dst");
    let ino = std::fs::metadata(&a).unwrap().ino();
    let r = mv(&[&a, &t.p("src/dir")], &t.p("dst"), SKIP);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(std::fs::metadata(t.p("dst/a.txt")).unwrap().ino(), ino);
    assert!(!a.exists() && !t.p("src/dir").exists());
    assert_eq!(t.read("dst/dir/b.txt"), "b");
}

#[test]
fn move_handles_conflicts_and_merges_folders() {
    let t = T::new();
    t.write("src/f.txt", "new");
    t.write("src/box/x", "x");
    t.write("src/box/same", "from src");
    t.write("dst/f.txt", "old");
    t.write("dst/box/y", "y");
    t.write("dst/box/same", "from dst");
    let r = mv(&[&t.p("src/f.txt")], &t.p("dst"), SKIP);
    assert_eq!(r.items[0].status, ItemStatus::Skipped);
    assert!(t.p("src/f.txt").exists());
    let r = mv(&[&t.p("src/f.txt")], &t.p("dst"), KEEP);
    assert_eq!(t.read("dst/f (2).txt"), "new");
    assert!(!t.p("src/f.txt").exists(), "{r:?}");
    let r = mv(&[&t.p("src/box")], &t.p("dst"), MERGE);
    assert_eq!(t.names("dst/box"), ["same", "x", "y"]);
    assert_eq!(t.read("dst/box/same"), "from dst");
    // The file that was skipped stays in the source, so the folder stays too.
    assert!(t.p("src/box/same").exists());
    assert_eq!(r.items[0].status, ItemStatus::Partial);
    let r = mv(&[&t.p("src/box/same")], &t.p("dst/box"), OVERWRITE);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(t.read("dst/box/same"), "from src");
}

#[test]
fn move_onto_its_own_place_changes_nothing() {
    let t = T::new();
    let a = t.write("a/f.txt", "x");
    let r = mv(&[&a], &t.p("a"), SKIP);
    assert_eq!(r.outcome, Outcome::Completed);
    assert_eq!(t.read("a/f.txt"), "x");
}

/// A folder on another device than `t`, if there is one.
fn far_from(t: &T) -> Option<T> {
    let other = Path::new("/dev/shm");
    if !other.is_dir() {
        return None;
    }
    let far = T::in_base(other);
    let same = std::fs::metadata(&t.0).unwrap().dev() == std::fs::metadata(&far.0).unwrap().dev();
    (!same).then_some(far)
}

#[test]
fn move_across_devices_copies_checks_and_then_deletes() {
    let t = T::new();
    let Some(far) = far_from(&t) else { return };
    t.write("src/tree/a.txt", "a");
    t.write("src/tree/sub/b.txt", "b");
    symlink("a.txt", t.p("src/tree/link")).unwrap();
    t.write("src/one.txt", "one");
    far.write("dst/one.txt", "taken");
    let r = mv(
        &[&t.p("src/tree"), &t.p("src/one.txt")],
        &far.p("dst"),
        SKIP,
    );
    assert_eq!(r.outcome, Outcome::CompletedWithProblems, "{r:?}");
    assert_eq!(r.items[0].status, ItemStatus::Done, "{r:?}");
    assert_eq!(far.read("dst/tree/sub/b.txt"), "b");
    assert_eq!(
        std::fs::read_link(far.p("dst/tree/link")).unwrap(),
        Path::new("a.txt")
    );
    assert!(!t.p("src/tree").exists());
    // The skipped one is still at home, the other one was not touched.
    assert!(t.p("src/one.txt").exists());
    assert_eq!(far.read("dst/one.txt"), "taken");
    t.assert_no_temp();
    far.assert_no_temp();
}

#[test]
fn a_failed_copy_across_devices_keeps_the_source() {
    struct Full;
    impl Hooks for Full {
        fn after_chunk(&self, _c: u64, _k: &Control) -> Option<Errno> {
            Some(Errno::NOSPC)
        }
    }
    let t = T::new();
    let Some(far) = far_from(&t) else { return };
    let src = t.write("src/a.txt", "precious");
    far.dir("dst");
    let req = OperationRequest::new(Operation::Move {
        sources: vec![Operand::new(&src)],
        dest_dir: RawPath::new(far.p("dst")),
    })
    .errors(ErrorPolicy::Skip);
    let r = run_with(
        JobId(1),
        &req,
        &Control::new(),
        &mut Collect::default(),
        &Full,
    );
    assert_eq!(r.failures[0].kind, ErrorKind::NoSpace);
    assert_eq!(t.read("src/a.txt"), "precious");
    assert!(far.names("dst").is_empty());
}

// ---- deleting ---------------------------------------------------------------------------

#[test]
fn delete_removes_links_and_not_what_they_point_to() {
    let t = T::new();
    t.write("outside/keep.txt", "keep");
    t.write("tree/a.txt", "a");
    t.write("tree/sub/b.txt", "b");
    symlink(t.p("outside"), t.p("tree/link-to-folder")).unwrap();
    symlink("nowhere", t.p("tree/dangling")).unwrap();
    symlink(t.p("outside/keep.txt"), t.p("tree/sub/link-to-file")).unwrap();
    let r = delete(&[&t.p("tree")]);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert!(!t.p("tree").exists());
    assert_eq!(t.read("outside/keep.txt"), "keep");
    assert_eq!(r.done.files, 5);
    assert_eq!(r.done.dirs, 2);
    // A link given as the operand is removed itself.
    symlink(t.p("outside"), t.p("l")).unwrap();
    let r = delete(&[&t.p("l")]);
    assert_eq!(r.outcome, Outcome::Completed);
    assert!(t.p("outside/keep.txt").exists());
}

#[test]
fn delete_checks_the_identity_and_reports_missing_entries() {
    let t = T::new();
    let a = t.write("a", "a");
    let r = do_run(
        Operation::Delete {
            sources: vec![Operand::expecting(&a, Identity { dev: 3, ino: 3 })],
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.failures[0].kind, ErrorKind::Changed);
    assert!(a.exists());
    let r = delete(&[&t.p("missing")]);
    assert_eq!(r.failures[0].kind, ErrorKind::NotFound);
    assert_eq!(r.outcome, Outcome::CompletedWithProblems);
}

// ---- links ------------------------------------------------------------------------------

#[test]
fn link_creates_symbolic_links_to_the_sources() {
    let t = T::new();
    let a = t.write("src/a.txt", "a");
    let d = t.dir("src/folder");
    t.dir("dst");
    let r = do_run(
        Operation::Link {
            sources: vec![Operand::new(&a), Operand::new(&d)],
            dest_dir: RawPath::new(t.p("dst")),
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(std::fs::read_link(t.p("dst/a.txt")).unwrap(), a);
    assert_eq!(std::fs::read_link(t.p("dst/folder")).unwrap(), d);
    // The name is taken: a link may be kept next to it.
    let r = do_run(
        Operation::Link {
            sources: vec![Operand::new(&a)],
            dest_dir: RawPath::new(t.p("dst")),
        },
        KEEP,
        ErrorPolicy::Skip,
    );
    assert_eq!(
        std::fs::read_link(t.p("dst/a (2).txt")).unwrap(),
        a,
        "{r:?}"
    );
}

// ---- progress, protocol, service --------------------------------------------------------

#[test]
fn progress_counts_the_work_and_ends_with_the_report() {
    let t = T::new();
    t.write("src/a", "12345");
    t.write("src/d/b", "123");
    t.dir("dst");
    let req = OperationRequest::new(Operation::Copy {
        sources: vec![Operand::new(t.p("src/a")), Operand::new(t.p("src/d"))],
        dest_dir: RawPath::new(t.p("dst")),
    });
    let mut host = Collect::default();
    let r = run(JobId(9), &req, &Control::new(), &mut host);
    assert_eq!(r.outcome, Outcome::Completed);
    let last = host
        .events
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::Progress(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(last.phase, Phase::Finished);
    assert_eq!((last.files_total, last.bytes_total), (3, 8));
    assert_eq!((last.files_done, last.bytes_done), (3, 8));
    assert!(matches!(host.events.last(), Some(Event::Finished(f)) if f == &r));
    assert_eq!((r.done.files, r.done.dirs, r.done.bytes), (2, 1, 8));
}

#[test]
fn the_protocol_survives_serialization() {
    let cmd = Command::Submit {
        job: JobId(4),
        request: OperationRequest::new(Operation::Move {
            sources: vec![Operand::expecting(
                RawPath::from_bytes(b"/tmp/\xff".to_vec()).to_path_buf(),
                Identity { dev: 1, ino: 2 },
            )],
            dest_dir: "/tmp/x".into(),
        })
        .conflicts(ConflictPolicy::Always(Resolution::KeepBoth)),
    };
    let json = serde_json::to_string(&cmd).unwrap();
    assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), cmd);
}

fn wait_finished(rx: &std::sync::mpsc::Receiver<Event>, job: JobId) -> Report {
    loop {
        match rx.recv_timeout(Duration::from_secs(20)).expect("no event") {
            Event::Finished(r) if r.job == job => return r,
            _ => {}
        }
    }
}

fn start() -> (Engine, std::sync::mpsc::Receiver<Event>) {
    let (tx, rx) = channel();
    let tx = std::sync::Mutex::new(tx);
    let engine = Engine::start(move |e| {
        let _ = tx.lock().unwrap().send(e);
    });
    (engine, rx)
}

fn copy_request(t: &T, from: &str) -> OperationRequest {
    OperationRequest::new(Operation::Copy {
        sources: vec![Operand::new(t.p(from))],
        dest_dir: RawPath::new(t.p("dst")),
    })
}

#[test]
fn the_service_runs_jobs_in_order_and_asks_about_conflicts() {
    let t = T::new();
    t.write("src/f.txt", "new");
    t.write("src/g.txt", "g");
    t.write("dst/f.txt", "old");
    let (engine, rx) = start();
    let first = engine.submit(copy_request(&t, "src/f.txt"));
    let second = engine.submit(copy_request(&t, "src/g.txt"));
    // The first job asks; the second waits behind it.
    let query = loop {
        if let Event::Conflict(q) = rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            break q;
        }
    };
    assert_eq!(query.job, first);
    assert!(query.allowed.contains(&Resolution::KeepBoth));
    assert!(!t.p("dst/g.txt").exists());
    engine.send(Command::Resolve {
        job: first,
        id: query.id,
        resolution: Resolution::KeepBoth,
        for_all: false,
    });
    let r1 = wait_finished(&rx, first);
    let r2 = wait_finished(&rx, second);
    assert_eq!(r1.outcome, Outcome::Completed);
    assert_eq!(r2.outcome, Outcome::Completed);
    assert_eq!(t.names("dst"), ["f (2).txt", "f.txt", "g.txt"]);
}

#[test]
fn the_service_cancels_a_waiting_question_and_a_queued_job() {
    let t = T::new();
    t.write("src/f.txt", "new");
    t.write("src/g.txt", "g");
    t.write("dst/f.txt", "old");
    let (engine, rx) = start();
    let first = engine.submit(copy_request(&t, "src/f.txt"));
    let second = engine.submit(copy_request(&t, "src/g.txt"));
    loop {
        if matches!(
            rx.recv_timeout(Duration::from_secs(20)).unwrap(),
            Event::Conflict(_)
        ) {
            break;
        }
    }
    engine.cancel(second);
    engine.cancel(first);
    assert_eq!(wait_finished(&rx, first).outcome, Outcome::Cancelled);
    assert_eq!(wait_finished(&rx, second).outcome, Outcome::Cancelled);
    assert_eq!(t.names("dst"), ["f.txt"]);
}

#[test]
fn the_service_applies_an_answer_to_all_conflicts() {
    let t = T::new();
    for n in 0..4 {
        t.write(&format!("src/f{n}"), "new");
        t.write(&format!("dst/f{n}"), "old");
    }
    let (engine, rx) = start();
    let sources = (0..4)
        .map(|n| Operand::new(t.p(&format!("src/f{n}"))))
        .collect();
    let job = engine.submit(OperationRequest::new(Operation::Copy {
        sources,
        dest_dir: RawPath::new(t.p("dst")),
    }));
    let mut asked = 0;
    let report = loop {
        match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            Event::Conflict(q) => {
                asked += 1;
                engine.send(Command::Resolve {
                    job,
                    id: q.id,
                    resolution: Resolution::Overwrite,
                    for_all: true,
                });
            }
            Event::Finished(r) => break r,
            _ => {}
        }
    };
    assert_eq!(asked, 1);
    assert_eq!(report.outcome, Outcome::Completed);
    assert_eq!(t.read("dst/f3"), "new");
}

#[test]
fn pause_holds_a_job_until_it_is_resumed() {
    let t = T::new();
    t.write("src/a", "a");
    t.dir("dst");
    let control = std::sync::Arc::new(Control::new());
    control.pause();
    let req = copy_request(&t, "src/a");
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let handle = {
        let (done, control) = (done.clone(), control.clone());
        std::thread::spawn(move || {
            let r = run(JobId(1), &req, &control, &mut Collect::default());
            done.store(true, Ordering::SeqCst);
            r
        })
    };
    std::thread::sleep(Duration::from_millis(300));
    assert!(!done.load(Ordering::SeqCst), "ran while paused");
    assert!(!t.p("dst/a").exists());
    control.resume();
    let r = handle.join().unwrap();
    assert_eq!(r.outcome, Outcome::Completed);
    assert_eq!(t.read("dst/a"), "a");
}

#[test]
fn names_for_keeping_both() {
    use super::sys::numbered_name;
    let n = |s: &str, k, d| {
        numbered_name(std::ffi::OsStr::new(s), k, d)
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(n("a.txt", 2, false), "a (2).txt");
    assert_eq!(n("a.tar.gz", 3, false), "a.tar (3).gz");
    assert_eq!(n(".gitignore", 2, false), ".gitignore (2)");
    assert_eq!(n("folder.d", 2, true), "folder.d (2)");
    assert_eq!(n("noext", 2, false), "noext (2)");
    let long = format!("{}.txt", "x".repeat(255 - 4));
    assert!(n(&long, 12, false).len() <= 255);
    assert!(n(&long, 12, false).ends_with(" (12).txt"));
}

// ---- the trash --------------------------------------------------------------------------

fn trash_op(t: &T, sources: &[&Path]) -> Report {
    do_run(
        Operation::Trash {
            sources: sources.iter().copied().map(Operand::new).collect(),
            home_trash: Some(RawPath::new(t.p("Trash"))),
        },
        SKIP,
        ErrorPolicy::Skip,
    )
}

fn in_trash(t: &T) -> kit_fs::trash::TrashListing {
    kit_fs::trash::list(&[t.p("Trash")], Some(&t.p("Trash")))
}

fn restore_op(items: &[PathBuf], conflicts: ConflictPolicy) -> Report {
    do_run(
        Operation::Restore {
            items: items.iter().map(Operand::new).collect(),
        },
        conflicts,
        ErrorPolicy::Skip,
    )
}

#[test]
fn trash_moves_an_entry_and_describes_where_it_was() {
    let t = T::new();
    let a = t.write("docs/a b\n.txt", "a");
    let r = trash_op(&t, &[&a]);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert!(!a.exists());
    let l = in_trash(&t);
    assert!(l.complete && l.orphan_infos.is_empty());
    assert_eq!(l.items.len(), 1);
    let item = &l.items[0];
    assert_eq!(item.original.as_deref(), Some(a.as_path()));
    assert!(item.deleted.is_some());
    assert_eq!(std::fs::read_to_string(item.files_path()).unwrap(), "a");
    assert_eq!(r.items[0].target, Some(RawPath::new(item.files_path())));
    assert_eq!(item.original_name(), OsString::from("a b\n.txt"));
}

#[test]
fn trashing_the_same_name_twice_keeps_both() {
    let t = T::new();
    for round in ["one", "two"] {
        let a = t.write("x/f.txt", round);
        assert_eq!(trash_op(&t, &[&a]).outcome, Outcome::Completed);
    }
    let l = in_trash(&t);
    assert_eq!(l.items.len(), 2);
    let mut names: Vec<_> = l
        .items
        .iter()
        .map(|i| i.stored_name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["f (2).txt", "f.txt"]);
    // Both remember the original name.
    assert!(l.items.iter().all(|i| i.original_name() == "f.txt"));
}

#[test]
fn trashing_a_tree_does_not_follow_links() {
    let t = T::new();
    t.write("outside/keep", "keep");
    t.write("tree/a", "a");
    symlink(t.p("outside"), t.p("tree/link")).unwrap();
    let r = trash_op(&t, &[&t.p("tree")]);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(t.read("outside/keep"), "keep");
    assert!(
        std::fs::symlink_metadata(t.p("Trash/files/tree/link"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn trash_checks_what_was_chosen_and_reports_missing() {
    let t = T::new();
    let a = t.write("a", "a");
    let r = do_run(
        Operation::Trash {
            sources: vec![Operand::expecting(&a, Identity { dev: 1, ino: 1 })],
            home_trash: Some(RawPath::new(t.p("Trash"))),
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.failures[0].kind, ErrorKind::Changed);
    assert!(a.exists());
    let r = trash_op(&t, &[&t.p("missing")]);
    assert_eq!(r.failures[0].kind, ErrorKind::NotFound);
    assert!(in_trash(&t).items.is_empty());
}

#[test]
fn restore_puts_entries_back_and_removes_their_info() {
    let t = T::new();
    let a = t.write("docs/sub/a.txt", "a");
    let tree = t.write("tree/x", "x");
    assert_eq!(
        trash_op(&t, &[&a, &t.p("tree")]).outcome,
        Outcome::Completed
    );
    let _ = tree;
    // The folder it came from is gone too.
    std::fs::remove_dir_all(t.p("docs")).unwrap();
    let items: Vec<PathBuf> = in_trash(&t).items.iter().map(|i| i.files_path()).collect();
    let r = restore_op(&items, SKIP);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(t.read("docs/sub/a.txt"), "a");
    assert_eq!(t.read("tree/x"), "x");
    let l = in_trash(&t);
    assert!(l.items.is_empty() && l.orphan_infos.is_empty(), "{l:?}");
}

#[test]
fn restore_onto_a_taken_name_asks_and_never_overwrites_silently() {
    let t = T::new();
    let a = t.write("d/a.txt", "old");
    trash_op(&t, &[&a]);
    t.write("d/a.txt", "new");
    let item = in_trash(&t).items[0].files_path();
    let r = restore_op(std::slice::from_ref(&item), ConflictPolicy::Ask);
    assert_eq!(r.outcome, Outcome::Cancelled);
    assert_eq!(t.read("d/a.txt"), "new");
    assert!(item.exists());
    let r = restore_op(std::slice::from_ref(&item), KEEP);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(
        (t.read("d/a.txt"), t.read("d/a (2).txt")),
        ("new".into(), "old".into())
    );
    assert!(in_trash(&t).items.is_empty());
}

#[test]
fn restore_and_purge_refuse_what_is_not_in_a_trash() {
    let t = T::new();
    let a = t.write("plain/a.txt", "a");
    let r = restore_op(std::slice::from_ref(&a), SKIP);
    assert_eq!(r.failures[0].kind, ErrorKind::Unsupported);
    let r = do_run(
        Operation::Purge {
            items: vec![Operand::new(&a)],
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.failures[0].kind, ErrorKind::Unsupported);
    assert_eq!(t.read("plain/a.txt"), "a");
    // An entry without an info file cannot be restored, but it can be purged.
    t.write("Trash/files/lost", "l");
    t.dir("Trash/info");
    let lost = t.p("Trash/files/lost");
    let r = restore_op(std::slice::from_ref(&lost), SKIP);
    assert_eq!(r.failures[0].kind, ErrorKind::Io, "{r:?}");
    assert!(lost.exists());
}

#[test]
fn purge_and_empty_remove_entries_and_their_infos() {
    let t = T::new();
    let a = t.write("a.txt", "a");
    let b = t.write("b/inner", "b");
    let c = t.write("c.txt", "c");
    trash_op(&t, &[&a, &t.p("b"), &c]);
    let _ = b;
    let items = in_trash(&t).items;
    let first = items.iter().find(|i| i.original_name() == "a.txt").unwrap();
    let r = do_run(
        Operation::Purge {
            items: vec![Operand::new(first.files_path())],
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert!(!first.info_path().exists());
    assert_eq!(in_trash(&t).items.len(), 2);
    // An info file without an entry is left over from a crash; emptying takes it as well.
    t.write("Trash/info/orphan.trashinfo", "[Trash Info]\nPath=/x\n");
    let r = do_run(
        Operation::EmptyTrash {
            trashes: vec![RawPath::new(t.p("Trash"))],
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    let l = in_trash(&t);
    assert!(l.items.is_empty() && l.orphan_infos.is_empty());
    assert!(t.p("Trash/files").is_dir());
    // A folder that is no trash is not emptied.
    t.write("not-a-trash/keep", "k");
    let r = do_run(
        Operation::EmptyTrash {
            trashes: vec![RawPath::new(t.p("not-a-trash"))],
        },
        SKIP,
        ErrorPolicy::Skip,
    );
    assert_eq!(r.failures[0].kind, ErrorKind::Unsupported);
    assert_eq!(t.read("not-a-trash/keep"), "k");
}

#[test]
fn another_drive_gets_its_own_trash_with_relative_paths() {
    let t = T::new();
    let Some(far) = far_from(&t) else { return };
    let file = far.write("docs/a.txt", "far");
    let uid = kit_fs::trash::uid();
    let own = Path::new("/dev/shm").join(format!(".Trash-{uid}"));
    if own.exists() {
        // Somebody else's: leave it alone.
        return;
    }
    let r = trash_op(&t, &[&file]);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert!(!file.exists());
    let l = kit_fs::trash::list(std::slice::from_ref(&own), Some(&t.p("Trash")));
    let cleanup = || {
        let _ = std::fs::remove_dir_all(&own);
    };
    assert_eq!(l.items.len(), 1, "{l:?}");
    let info = std::fs::read_to_string(l.items[0].info_path()).unwrap();
    assert!(
        info.contains("Path=") && !info.contains("Path=/dev/shm"),
        "{info}"
    );
    assert_eq!(l.items[0].original.as_deref(), Some(file.as_path()));
    assert!(in_trash(&t).items.is_empty());
    let r = restore_op(&[l.items[0].files_path()], SKIP);
    assert_eq!(r.outcome, Outcome::Completed, "{r:?}");
    assert_eq!(far.read("docs/a.txt"), "far");
    cleanup();
}

// ---- the journal ------------------------------------------------------------------------

fn dead_pid() -> u32 {
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
}

/// Makes the entry look as if a process that is gone had written it.
fn make_orphan(entry_file: &Path, pid: u32) {
    let mut v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(entry_file).unwrap()).unwrap();
    v["owner"]["pid"] = pid.into();
    v["owner"]["ticks"] = 1.into();
    std::fs::write(entry_file, serde_json::to_vec(&v).unwrap()).unwrap();
}

fn journal_files(t: &T) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(t.p("journal"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    v.sort();
    v
}

#[test]
fn a_job_that_ended_is_not_reported_after_a_restart() {
    let t = T::new();
    t.write("src/a", "a");
    t.dir("dst");
    let journal = Journal::new(t.p("journal"));
    let request = copy_request(&t, "src/a");
    let entry = journal.begin(JobId(1), &request).unwrap();
    let r = recover_now(&journal);
    // Written, owned by this process, still running: not interrupted.
    assert!(r.interrupted.is_empty(), "{r:?}");
    journal.end(entry, Outcome::Completed).unwrap();
    assert!(recover_now(&journal).interrupted.is_empty());
    assert_eq!(journal_files(&t).len(), 1);
}

fn recover_now(j: &Journal) -> Recovered {
    j.recover()
}

#[test]
fn a_crashed_job_is_found_and_its_temporary_names_are_removed() {
    let t = T::new();
    t.write("src/tree/a", "a");
    t.dir("dst/tree/sub");
    let journal = Journal::new(t.p("journal"));
    let request = OperationRequest::new(Operation::Copy {
        sources: vec![Operand::new(t.p("src/tree"))],
        dest_dir: RawPath::new(t.p("dst")),
    });
    journal.begin(JobId(7), &request).unwrap();
    let file = journal_files(&t).remove(0);
    let dead = dead_pid();
    make_orphan(&file, dead);
    // What the dead job left, and what is not its.
    let mine = t.write(&format!("dst/{TEMP_PREFIX}{dead}-1.tmp"), "half");
    let deep = t.write(&format!("dst/tree/sub/{TEMP_PREFIX}{dead}-2.tmp"), "half");
    let other = t.write(
        &format!("dst/{TEMP_PREFIX}{}-1.tmp", std::process::id()),
        "alive",
    );
    let user = t.write("dst/tree/sub/keep.txt", "keep");
    let unrelated = t.write("dst/elsewhere/deep/x", "x");
    let r = recover_now(&journal);
    assert_eq!(r.interrupted.len(), 1, "{r:?}");
    assert_eq!(r.interrupted[0].job, JobId(7));
    assert_eq!(r.interrupted[0].request, request);
    assert_eq!(r.removed.len(), 2, "{r:?}");
    assert!(!mine.exists() && !deep.exists());
    assert!(other.exists() && user.exists() && unrelated.exists());
    // Not acknowledged: reported again, nothing more to clean.
    let again = recover_now(&journal);
    assert_eq!(again.interrupted.len(), 1);
    assert!(again.removed.is_empty());
    journal.acknowledge(&r.interrupted[0]).unwrap();
    assert!(recover_now(&journal).interrupted.is_empty());
    assert!(journal_files(&t).is_empty());
}

#[test]
fn journal_entries_that_cannot_be_read_are_kept_and_reported() {
    let t = T::new();
    t.write("journal/broken.json", "{ not json");
    t.write(
        "journal/newer.json",
        r#"{"version": 99, "job": 1, "owner": {"pid": 1, "ticks": 1}, "started": 0, "state": "Running", "request": null, "outcome": null, "finished": null}"#,
    );
    let r = Journal::new(t.p("journal")).recover();
    assert!(r.interrupted.is_empty());
    assert_eq!(r.problems.len(), 2, "{r:?}");
    assert_eq!(journal_files(&t).len(), 2);
}

#[test]
fn the_service_writes_the_journal_and_does_not_start_without_it() {
    let t = T::new();
    t.write("src/a", "a");
    t.dir("dst");
    let (tx, rx) = channel();
    let tx = std::sync::Mutex::new(tx);
    let engine = Engine::start_with(Some(Journal::new(t.p("journal"))), move |e| {
        let _ = tx.lock().unwrap().send(e);
    });
    let job = engine.submit(copy_request(&t, "src/a"));
    assert_eq!(wait_finished(&rx, job).outcome, Outcome::Completed);
    let files = journal_files(&t);
    assert_eq!(files.len(), 1);
    // The entry is marked a moment after the report was sent.
    let mut text = String::new();
    for _ in 0..100 {
        text = std::fs::read_to_string(&files[0]).unwrap();
        if text.contains("\"Finished\"") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        text.contains("\"Finished\"") && text.contains("\"Completed\""),
        "{text}"
    );

    // The journal cannot be written (a file is in the way): the job does not start.
    t.write("blocked", "file");
    let (tx2, rx2) = channel();
    let tx2 = std::sync::Mutex::new(tx2);
    let engine = Engine::start_with(Some(Journal::new(t.p("blocked/journal"))), move |e| {
        let _ = tx2.lock().unwrap().send(e);
    });
    t.write("src/b", "b");
    let job = engine.submit(copy_request(&t, "src/b"));
    let r = wait_finished(&rx2, job);
    assert_eq!(r.outcome, Outcome::Aborted);
    assert!(!r.failures.is_empty());
    assert!(!t.p("dst/b").exists());
}

#[test]
fn a_crashed_trash_job_loses_its_orphan_info() {
    let t = T::new();
    let a = t.write("a.txt", "a");
    let journal = Journal::new(t.p("journal"));
    let request = OperationRequest::new(Operation::Trash {
        sources: vec![Operand::new(&a)],
        home_trash: Some(RawPath::new(t.p("Trash"))),
    });
    journal.begin(JobId(1), &request).unwrap();
    make_orphan(&journal_files(&t).remove(0), dead_pid());
    // The info was written, the entry never moved.
    t.dir("Trash/files");
    t.write(
        "Trash/info/a.txt.trashinfo",
        "[Trash Info]\nPath=/x/a.txt\n",
    );
    let r = journal.recover();
    assert_eq!(r.interrupted.len(), 1);
    assert!(!t.p("Trash/info/a.txt.trashinfo").exists(), "{r:?}");
    assert_eq!(t.read("a.txt"), "a");
}
