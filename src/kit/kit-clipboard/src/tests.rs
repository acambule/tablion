use std::path::PathBuf;
use std::time::Duration;

use crate::{Clipboard, Event, FileList, Mode};

fn list(mode: Mode, names: &[&str]) -> FileList {
    FileList {
        mode,
        paths: names.iter().map(PathBuf::from).collect(),
    }
}

const WAIT: Duration = Duration::from_millis(50);

#[test]
fn what_one_puts_in_the_clipboard_is_read_back_and_the_clipboard_says_so() {
    let clip = Clipboard::memory();
    assert!(!clip.has_files());
    assert_eq!(clip.read_files(WAIT), Ok(None));
    let sent = list(Mode::Cut, &["/a b", "/c"]);
    assert_eq!(clip.offer(sent.clone()), Ok(()));
    assert!(clip.has_files());
    assert_eq!(clip.own(), Some(sent.clone()));
    assert_eq!(clip.read_files(WAIT), Ok(Some(sent)));
}

#[test]
fn clearing_empties_only_what_we_put_there() {
    let clip = Clipboard::memory();
    assert_eq!(clip.offer(list(Mode::Copy, &["/a"])), Ok(()));
    clip.clear();
    assert!(!clip.has_files());
    assert_eq!(clip.own(), None);
    // Something of another program stays.
    clip.simulate_other_program(vec![("text/uri-list".into(), b"file:///x\r\n".to_vec())]);
    clip.clear();
    assert_eq!(clip.read_files(WAIT), Ok(Some(list(Mode::Copy, &["/x"]))));
}

#[test]
fn another_program_taking_over_is_reported_once_and_ours_is_gone() {
    let clip = Clipboard::memory();
    assert_eq!(clip.offer(list(Mode::Cut, &["/a"])), Ok(()));
    clip.simulate_other_program(vec![
        ("text/uri-list".into(), b"file:///b\r\n".to_vec()),
        ("application/x-kde-cutselection".into(), b"1".to_vec()),
    ]);
    assert_eq!(clip.poll(), vec![Event::Lost]);
    assert!(clip.poll().is_empty());
    assert_eq!(clip.own(), None);
    // What the other program put there is cut, as it says.
    assert_eq!(clip.read_files(WAIT), Ok(Some(list(Mode::Cut, &["/b"]))));
}

#[test]
fn text_in_the_clipboard_is_no_file_list() {
    let clip = Clipboard::memory();
    clip.simulate_other_program(vec![("text/plain;charset=utf-8".into(), b"hello".to_vec())]);
    assert!(!clip.has_files());
    assert_eq!(clip.read_files(WAIT), Ok(None));
}

#[test]
fn the_paste_key_is_passed_on() {
    let clip = Clipboard::memory();
    clip.simulate_paste_key();
    assert_eq!(clip.poll(), vec![Event::PasteKey]);
}

#[test]
fn a_window_that_is_not_on_wayland_gets_no_connection() {
    use raw_window_handle::{RawDisplayHandle, XlibDisplayHandle};
    let display = RawDisplayHandle::Xlib(XlibDisplayHandle::new(None, 0));
    // SAFETY: the handle is not a Wayland one, so nothing is touched.
    let result = unsafe { Clipboard::connect(display, std::sync::Arc::new(|| {})) };
    assert!(matches!(result, Err(crate::Error::NotWayland)));
}

#[test]
fn the_memory_clipboard_passes_on_events_and_remembers_what_was_dragged() {
    let clip = Clipboard::memory();
    let over = Event::DragOver {
        x: 1.0,
        y: 2.0,
        action: crate::DragAction::Copy,
    };
    clip.simulate_event(over.clone());
    assert_eq!(clip.poll(), vec![over]);
    let files = list(Mode::Copy, &["/a"]);
    assert_eq!(clip.start_drag(files.clone()), Ok(()));
    assert_eq!(clip.dragged(), Some(files));
}

#[test]
fn ark_names_that_look_like_options_are_refused() {
    let dir = std::path::Path::new("/nonexistent");
    assert!(crate::extract_ark("--help", "/x", dir).is_err());
    assert!(crate::extract_ark("org.x", "-x", dir).is_err());
}
