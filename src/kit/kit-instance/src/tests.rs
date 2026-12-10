use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::*;

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kit-instance-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn arguments_become_absolute_paths_without_options() {
    let cwd = Path::new("/home/me/work");
    let got = paths_from_args(
        args(&[
            "--new-window",
            "a/b",
            "../c/./d",
            "/abs",
            "",
            "--",
            "-odd",
            "file:///x/My%20Dir",
            "file://localhost/y",
            "file://other/z",
        ]),
        cwd,
    );
    let want: Vec<PathBuf> = [
        "/home/me/work/a/b",
        "/home/me/c/d",
        "/abs",
        "/home/me/work/-odd",
        "/x/My Dir",
        "/y",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    assert_eq!(got, want);
}

#[test]
fn a_name_that_is_not_text_survives() {
    let odd = OsString::from_vec(b"/tmp/caf\xe9".to_vec());
    let got = paths_from_args([odd.clone()], Path::new("/"));
    assert_eq!(got, [PathBuf::from(odd)]);
}

#[test]
fn a_file_stands_for_its_folder_and_a_missing_path_for_the_nearest_one() {
    let d = dir("folder");
    let file = d.join("a.txt");
    std::fs::write(&file, "x").unwrap();
    assert_eq!(folder_of(&d), d);
    assert_eq!(folder_of(&file), d);
    assert_eq!(folder_of(&d.join("gone/deeper")), d);
}

fn wait_for(primary: &Primary) -> Vec<Request> {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        let got = primary.poll();
        if !got.is_empty() {
            return got;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Vec::new()
}

#[test]
fn the_second_copy_hands_its_folders_to_the_first_and_the_socket_goes_with_it() {
    let d = dir("socket");
    let socket = d.join("t.sock");
    let woken = Arc::new(AtomicUsize::new(0));
    let w = woken.clone();
    let wake: Wake = Arc::new(move || {
        w.fetch_add(1, Ordering::SeqCst);
    });
    let Start::Primary(primary) = start_at(&socket, &[], wake.clone()).unwrap() else {
        panic!("the first copy is the primary");
    };
    let sub = d.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let file = d.join("f.txt");
    std::fs::write(&file, "x").unwrap();
    assert!(matches!(
        start_at(&socket, &[sub.clone(), file.clone()], wake.clone()).unwrap(),
        Start::Forwarded
    ));
    assert_eq!(
        wait_for(&primary),
        [Request {
            folders: vec![sub, d.clone()]
        }]
    );
    assert_eq!(woken.load(Ordering::SeqCst), 1);

    drop(primary);
    assert!(!socket.exists());
}

#[test]
fn a_socket_left_by_a_crash_is_taken_over() {
    let d = dir("stale");
    let socket = d.join("t.sock");
    // Bind and forget without removing the file: nobody listens afterwards.
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    assert!(socket.exists());
    let wake: Wake = Arc::new(|| {});
    assert!(matches!(
        start_at(&socket, &[], wake).unwrap(),
        Start::Primary(_)
    ));
}

#[test]
fn garbage_on_the_socket_is_ignored() {
    use std::io::Write;
    let d = dir("garbage");
    let socket = d.join("t.sock");
    let wake: Wake = Arc::new(|| {});
    let Start::Primary(primary) = start_at(&socket, &[], wake.clone()).unwrap() else {
        panic!("primary");
    };
    let mut s = std::os::unix::net::UnixStream::connect(&socket).unwrap();
    s.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    drop(s);
    assert!(matches!(
        start_at(&socket, std::slice::from_ref(&d), wake).unwrap(),
        Start::Forwarded
    ));
    assert_eq!(wait_for(&primary).len(), 1);
}
