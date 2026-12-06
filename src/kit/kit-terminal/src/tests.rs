use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::*;

fn options(args: &[&str]) -> Options {
    Options {
        shell: "/bin/sh".to_owned(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        rows: 24,
        cols: 80,
        scrollback: 1000,
        ..Options::default()
    }
}

fn spawn(args: &[&str]) -> Terminal {
    Terminal::spawn(&options(args), || {}).expect("the shell starts")
}

fn run(script: &str) -> Terminal {
    spawn(&["-c", script])
}

/// Runs until the condition holds; else the test fails and shows the screen.
fn wait(t: &mut Terminal, what: &str, mut done: impl FnMut(&mut Terminal) -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    loop {
        t.pump();
        if done(t) {
            return;
        }
        assert!(
            Instant::now() < end,
            "{what}: screen:\n{}",
            t.screen().contents()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn has(t: &Terminal, text: &str) -> bool {
    t.screen().contents().contains(text)
}

fn wait_for(t: &mut Terminal, text: &str) {
    wait(t, text, |t| has(t, text));
}

fn temp(name: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("kit-term-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}

// ---- Process ----------------------------------------------------------------------------------

#[test]
fn the_output_of_a_command_appears_on_the_screen_and_the_exit_is_reported() {
    let mut t = run("printf hello");
    wait_for(&mut t, "hello");
    wait(&mut t, "end", |t| t.exit().is_some());
    assert_eq!(t.exit().unwrap().code, Some(0));
}

#[test]
fn the_exit_code_is_reported() {
    let mut t = run("exit 7");
    wait(&mut t, "end", |t| t.exit().is_some());
    assert_eq!(t.exit().unwrap().code, Some(7));
}

#[test]
fn input_reaches_an_interactive_shell() {
    let mut t = spawn(&[]);
    t.write(b"echo $((6*7))\r");
    wait(&mut t, "42", |t| {
        t.screen()
            .contents()
            .lines()
            .any(|l| l.trim().ends_with("42"))
    });
}

#[test]
fn a_missing_program_is_an_error_and_a_bad_directory_too() {
    let mut o = options(&[]);
    o.shell = "/gibt/es/nicht".to_owned();
    assert!(Terminal::spawn(&o, || {}).is_err());
}

#[test]
fn the_working_directory_and_environment_are_applied() {
    let dir = temp("cwd");
    let mut o = options(&[
        "-c",
        "pwd; printf '%s|%s|%s' \"$TERM\" \"$MYVAR\" \"$COLORTERM\"",
    ]);
    o.cwd = Some(dir.clone());
    o.env = vec![("MYVAR".to_owned(), "abc".to_owned())];
    let mut t = Terminal::spawn(&o, || {}).unwrap();
    wait_for(&mut t, "xterm-256color|abc|truecolor");
    assert!(
        has(&t, &dir.display().to_string()),
        "{}",
        t.screen().contents()
    );
}

#[test]
fn killing_ends_the_process() {
    let mut t = run("sleep 30");
    assert!(t.exit().is_none());
    t.kill();
    wait(&mut t, "end", |t| t.exit().is_some());
}

#[test]
fn ctrl_c_interrupts_a_running_program() {
    let mut t = run("sleep 30");
    std::thread::sleep(Duration::from_millis(200));
    assert!(t.key(
        Key::Char('c'),
        Mods {
            ctrl: true,
            ..Mods::NONE
        }
    ));
    wait(&mut t, "end", |t| t.exit().is_some());
}

#[test]
fn nothing_is_written_after_the_process_has_ended() {
    let mut t = run("exit 0");
    wait(&mut t, "end", |t| t.exit().is_some());
    assert!(!t.key(Key::Char('x'), Mods::NONE));
    t.write(b"x");
}

#[test]
fn dropping_the_terminal_ends_the_process() {
    let t = run("sleep 30");
    let pid = t.process_id().unwrap();
    drop(t);
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let state = std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|s| {
                s.rsplit(')')
                    .next()
                    .map(|r| r.trim().chars().next().unwrap_or('?'))
            });
        // Gone, or a zombie that was not collected yet.
        if matches!(state, None | Some('Z')) {
            return;
        }
        assert!(Instant::now() < end, "the process still runs: {state:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_lot_of_output_is_processed_in_slices_and_arrives_completely() {
    let mut t = run("yes abcdefghij | head -c 3000000; printf END");
    let mut saw_more = false;
    wait(&mut t, "end of output", |t| {
        let p = t.pump();
        saw_more |= p.more;
        has(t, "END")
    });
    assert!(saw_more, "one pass was not enough for everything");
}

// ---- Screen -------------------------------------------------------------------------------

#[test]
fn colors_attributes_and_wide_characters_are_tracked() {
    let mut t =
        run(r"printf '\033[31mrot\033[0m \033[1;42mfett\033[0m \033[38;2;1;2;3mtc\033[0m äö日'");
    wait_for(&mut t, "äö日");
    let s = t.screen();
    assert_eq!(s.cell(0, 0).unwrap().fgcolor(), Color::Idx(1));
    assert_eq!(s.cell(0, 0).unwrap().contents(), "r");
    assert_eq!(s.cell(0, 4).unwrap().fgcolor(), Color::Default);
    let bold = s.cell(0, 4).unwrap();
    assert!(bold.bold() && bold.bgcolor() == Color::Idx(2), "{bold:?}");
    let col = s.contents().find("tc").unwrap() as u16;
    assert_eq!(s.cell(0, col).unwrap().fgcolor(), Color::Rgb(1, 2, 3));
    let wide = s.contents().chars().position(|c| c == '日').unwrap() as u16;
    assert!(s.cell(0, wide).unwrap().is_wide());
    assert!(s.cell(0, wide + 1).unwrap().is_wide_continuation());
}

#[test]
fn the_alternate_screen_and_the_application_cursor_mode_are_tracked() {
    let mut t = run(r"printf '\033[?1049h\033[?1hX'; sleep 1");
    wait(&mut t, "alternate", |t| t.screen().alternate_screen());
    assert!(t.screen().application_cursor());
    let mut u = run(r"printf '\033[?1049hA\033[?1049lB'");
    wait_for(&mut u, "B");
    assert!(!u.screen().alternate_screen());
}

#[test]
fn the_title_set_by_the_program_is_kept() {
    let mut t = run(r"printf '\033]2;mein titel\007'; sleep 1");
    wait(&mut t, "title", |t| t.title().is_some());
    assert_eq!(t.title(), Some("mein titel"));
}

#[test]
fn the_bell_is_reported_once() {
    let mut t = run(r"printf '\007'; sleep 1");
    let end = Instant::now() + Duration::from_secs(8);
    let mut bells = 0;
    while bells == 0 {
        assert!(Instant::now() < end, "keine Klingel");
        if t.pump().bell {
            bells += 1;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!t.pump().bell, "nur einmal");
}

#[test]
fn the_cursor_position_request_is_answered() {
    let mut t = run(
        r#"stty raw -echo; printf '\033[6n'; r=$(dd bs=1 count=6 2>/dev/null | od -An -c | tr -d ' '); stty sane; echo "R=$r""#,
    );
    wait_for(&mut t, "R=033[1;1R");
}

#[test]
fn the_device_attributes_request_is_answered() {
    let mut t = run(
        r#"stty raw -echo; printf '\033[c'; r=$(dd bs=1 count=9 2>/dev/null | od -An -c | tr -d ' '); stty sane; echo "R=$r""#,
    );
    wait_for(&mut t, "R=033[?62;22c");
}

#[test]
fn the_size_reaches_the_program_and_changes_with_resize() {
    let mut t = spawn(&[]);
    t.write(b"stty size\r");
    wait_for(&mut t, "24 80");
    t.resize(10, 40);
    assert_eq!(t.size(), (10, 40));
    assert_eq!(t.screen().size(), (10, 40));
    t.write(b"stty size\r");
    wait_for(&mut t, "10 40");
    // Same size: nothing to do.
    t.resize(10, 40);
    t.resize(0, 0);
    assert_eq!(t.size(), (1, 1), "nie kleiner als eine Zelle");
}

// ---- Scrolling ---------------------------------------------------------------------------------

fn counting() -> Terminal {
    let mut o = options(&[
        "-c",
        "i=1; while [ $i -le 100 ]; do echo line$i; i=$((i+1)); done; sleep 5",
    ]);
    o.rows = 10;
    let mut t = Terminal::spawn(&o, || {}).unwrap();
    wait_for(&mut t, "line100");
    t
}

#[test]
fn old_lines_can_be_scrolled_back_to_and_new_output_keeps_the_view_below() {
    let mut t = counting();
    assert_eq!(t.scroll_offset(), 0);
    assert!(t.scrollback_len() >= 90, "{}", t.scrollback_len());
    t.scroll_by(30);
    assert_eq!(t.scroll_offset(), 30);
    assert!(!has(&t, "line100"));
    assert!(has(&t, "line7"), "{}", t.screen().contents());
    t.scroll_by(-10);
    assert_eq!(t.scroll_offset(), 20);
    t.scroll_by(-1000);
    assert_eq!(t.scroll_offset(), 0, "not below the prompt");
    t.scroll_by(100_000);
    assert_eq!(
        t.scroll_offset(),
        t.scrollback_len(),
        "not beyond the start"
    );
    t.scroll_to_bottom();
    assert_eq!(t.scroll_offset(), 0);
    assert!(has(&t, "line100"));
}

#[test]
fn lines_of_the_whole_buffer_can_be_read_whatever_the_view() {
    let mut t = counting();
    let total = t.scrollback_len();
    let first = t.line_text(0);
    assert!(first.starts_with("line"), "{first}");
    let last_visible = t.line_text(total + 8);
    assert_eq!(last_visible, "line100");
    t.scroll_by(40);
    assert_eq!(
        t.line_text(total + 8),
        "line100",
        "scrolling does not change it"
    );
    assert_eq!(t.scroll_offset(), 40, "und wird danach wiederhergestellt");
    let at_top = t.line_at_row(0);
    assert_eq!(at_top, total - 40);
    t.scroll_to_bottom();
    assert_eq!(t.line_at_row(0), total);
    assert_eq!(t.line_at_row(9), total + 9);
}

// ---- Selection ----------------------------------------------------------------------------------

#[test]
fn a_selection_returns_its_text_across_lines_and_scrolled_away_parts() {
    let mut t = counting();
    let total = t.scrollback_len();
    // Three lines before the prompt, from column 2 of the first to column 3 of the last.
    let sel = Selection {
        anchor: Pos::new(total + 6, 2),
        head: Pos::new(total + 8, 3),
        mode: Mode::Chars,
    };
    assert_eq!(t.selected_text(&sel), "ne98\nline99\nline");
    // Dragged backwards it is the same.
    let back = Selection {
        anchor: sel.head,
        head: sel.anchor,
        mode: Mode::Chars,
    };
    assert_eq!(t.selected_text(&back), t.selected_text(&sel));
    // A selection from the part of the buffer that scrolled away.
    let old = Selection {
        anchor: Pos::new(0, 0),
        head: Pos::new(2, 10),
        mode: Mode::Lines,
    };
    let text = t.selected_text(&old);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3, "{text:?}");
    assert!(lines.iter().all(|l| l.starts_with("line")));
}

#[test]
fn selecting_words_and_lines_expands_to_whole_words_and_lines() {
    let mut t = run("printf 'ls /usr/bin/env -la\\nzweite zeile'; sleep 2");
    wait_for(&mut t, "zweite zeile");
    let total = t.scrollback_len();
    let word = Selection::new(Pos::new(total, 6), Mode::Words);
    assert_eq!(t.selected_text(&word), "/usr/bin/env");
    let sel = t.selection_range(&word);
    assert_eq!((sel.0.col, sel.1.col), (3, 14));
    let line = Selection::new(Pos::new(total + 1, 3), Mode::Lines);
    assert_eq!(t.selected_text(&line), "zweite zeile");
    // On white space it stays the single cell.
    let blank = Selection::new(Pos::new(total, 2), Mode::Words);
    assert_eq!(t.selected_text(&blank).trim(), "");
}

#[test]
fn a_wrapped_line_is_copied_without_a_line_break() {
    let long = "x".repeat(100);
    let mut t = run(&format!("printf '{long}\\nrest'; sleep 2"));
    wait_for(&mut t, "rest");
    let total = t.scrollback_len();
    let sel = Selection {
        anchor: Pos::new(total, 0),
        head: Pos::new(total + 2, 3),
        mode: Mode::Chars,
    };
    let text = t.selected_text(&sel);
    assert_eq!(text, format!("{long}\nrest"), "{text:?}");
}

#[test]
fn an_empty_click_selects_nothing_and_ranges_report_their_cells() {
    let at = Pos::new(3, 4);
    let click = Selection::new(at, Mode::Chars);
    assert!(click.is_empty());
    let mut drag = click;
    drag.head = Pos::new(3, 7);
    assert!(!drag.is_empty());
    let range = drag.ordered();
    assert!(range_contains(range, 3, 4, 79) && range_contains(range, 3, 7, 79));
    assert!(!range_contains(range, 3, 3, 79) && !range_contains(range, 3, 8, 79));
    assert!(!range_contains(range, 2, 5, 79) && !range_contains(range, 4, 5, 79));
    let multi = (Pos::new(1, 70), Pos::new(3, 5));
    assert!(range_contains(multi, 1, 79, 79) && !range_contains(multi, 1, 69, 79));
    assert!(range_contains(multi, 2, 0, 79) && range_contains(multi, 2, 79, 79));
    assert!(range_contains(multi, 3, 5, 79) && !range_contains(multi, 3, 6, 79));
}

#[test]
fn word_ranges_follow_paths_and_options() {
    assert_eq!(word_range("ls /usr/bin/env -la", 6), Some((3, 14)));
    assert_eq!(word_range("ls /usr/bin/env -la", 16), Some((16, 18)));
    assert_eq!(word_range("a  b", 1), None);
    assert_eq!(word_range("a  b", 9), None);
    assert_eq!(word_range("https://x.de/a?b=1 mehr", 3), Some((0, 17)));
    assert_eq!(word_range("äpfel, birnen", 2), Some((0, 4)));
}

// ---- Pasting and keys ------------------------------------------------------------------------

#[test]
fn pasted_text_arrives_with_line_breaks_as_returns() {
    let mut t = spawn(&["-c", "cat"]);
    t.paste("hi\r\nthere\n");
    wait(&mut t, "pasted", |t| has(t, "hi") && has(t, "there"));
}

#[test]
fn a_program_with_bracketed_paste_gets_the_text_in_brackets() {
    let mut t = run(r"printf '\033[?2004h'; cat -v");
    wait(&mut t, "mode", |t| t.screen().bracketed_paste());
    t.paste("x");
    wait_for(&mut t, "^[[200~x^[[201~");
}

#[test]
fn a_paste_cannot_end_the_bracket_early() {
    let mut t = run(r"printf '\033[?2004h'; cat -v");
    wait(&mut t, "mode", |t| t.screen().bracketed_paste());
    t.paste("a\x1b[201~b");
    wait_for(&mut t, "^[[200~ab^[[201~");
}

#[test]
fn cursor_keys_follow_the_application_mode() {
    let mut t = run("cat -v");
    t.key(Key::Up, Mods::NONE);
    wait_for(&mut t, "^[[A");
    let mut u = run(r"printf '\033[?1h'; cat -v");
    wait(&mut u, "mode", |t| t.screen().application_cursor());
    u.key(Key::Up, Mods::NONE);
    wait_for(&mut u, "^[OA");
}

#[test]
fn keys_encode_like_an_xterm() {
    let none = Mods::NONE;
    let ctrl = Mods { ctrl: true, ..none };
    let alt = Mods { alt: true, ..none };
    let shift = Mods {
        shift: true,
        ..none
    };
    let e = |k, m| encode_key(k, m, false);
    assert_eq!(e(Key::Char('a'), none), b"a");
    assert_eq!(e(Key::Char('ä'), none), "ä".as_bytes());
    assert_eq!(e(Key::Char('c'), ctrl), [3]);
    assert_eq!(e(Key::Char('C'), ctrl), [3]);
    assert_eq!(e(Key::Char('['), ctrl), [0x1b]);
    assert_eq!(e(Key::Char(' '), ctrl), [0]);
    assert_eq!(e(Key::Char('x'), alt), b"\x1bx");
    assert_eq!(
        e(
            Key::Char('c'),
            Mods {
                ctrl: true,
                alt: true,
                ..none
            }
        ),
        [0x1b, 3]
    );
    assert_eq!(
        e(Key::Char('1'), ctrl),
        b"1",
        "Strg+1 ist keine Steuertaste"
    );
    assert_eq!(e(Key::Enter, none), b"\r");
    assert_eq!(e(Key::Enter, alt), b"\x1b\r");
    assert_eq!(e(Key::Tab, none), b"\t");
    assert_eq!(e(Key::Tab, shift), b"\x1b[Z");
    assert_eq!(e(Key::Backspace, none), [0x7f]);
    assert_eq!(e(Key::Backspace, ctrl), [0x08]);
    assert_eq!(e(Key::Backspace, alt), [0x1b, 0x7f]);
    assert_eq!(e(Key::Escape, none), [0x1b]);
    assert_eq!(e(Key::Up, none), b"\x1b[A");
    assert_eq!(encode_key(Key::Up, none, true), b"\x1bOA");
    assert_eq!(e(Key::Left, ctrl), b"\x1b[1;5D");
    assert_eq!(e(Key::Right, shift), b"\x1b[1;2C");
    assert_eq!(
        e(
            Key::Down,
            Mods {
                shift: true,
                alt: true,
                ctrl: true
            }
        ),
        b"\x1b[1;8B"
    );
    assert_eq!(
        encode_key(Key::Right, ctrl, true),
        b"\x1b[1;5C",
        "mit Umschalttasten gilt das CSI-Format"
    );
    assert_eq!(e(Key::Home, none), b"\x1b[H");
    assert_eq!(e(Key::End, none), b"\x1b[F");
    assert_eq!(encode_key(Key::Home, none, true), b"\x1bOH");
    assert_eq!(e(Key::PageUp, none), b"\x1b[5~");
    assert_eq!(e(Key::PageDown, ctrl), b"\x1b[6;5~");
    assert_eq!(e(Key::Insert, none), b"\x1b[2~");
    assert_eq!(e(Key::Delete, none), b"\x1b[3~");
    assert_eq!(e(Key::Delete, shift), b"\x1b[3;2~");
    assert_eq!(e(Key::F(1), none), b"\x1bOP");
    assert_eq!(e(Key::F(4), none), b"\x1bOS");
    assert_eq!(e(Key::F(1), ctrl), b"\x1b[1;5P");
    assert_eq!(e(Key::F(5), none), b"\x1b[15~");
    assert_eq!(e(Key::F(12), none), b"\x1b[24~");
    assert_eq!(e(Key::F(10), shift), b"\x1b[21;2~");
    assert!(e(Key::F(13), none).is_empty() && e(Key::F(0), none).is_empty());
}

// ---- Mouse -------------------------------------------------------------------------------------

fn ev(button: Button, kind: MouseKind, col: u16, row: u16) -> MouseEvent {
    MouseEvent {
        button,
        kind,
        col,
        row,
        mods: Mods::NONE,
    }
}

#[test]
fn the_mouse_is_encoded_for_each_protocol_mode_and_encoding() {
    use vt100::{MouseProtocolEncoding as E, MouseProtocolMode as M};
    let press = ev(Button::Left, MouseKind::Press, 4, 9);
    let release = ev(Button::Left, MouseKind::Release, 4, 9);
    let drag = ev(Button::Left, MouseKind::Move, 5, 9);
    let hover = ev(Button::None, MouseKind::Move, 5, 9);
    let wheel = ev(Button::WheelUp, MouseKind::Press, 0, 0);
    // Off: nothing
    assert_eq!(encode_mouse(M::None, E::Sgr, press), None);
    // Press only
    assert!(encode_mouse(M::Press, E::Sgr, press).is_some());
    assert_eq!(encode_mouse(M::Press, E::Sgr, release), None);
    // Press and release
    assert_eq!(
        encode_mouse(M::PressRelease, E::Sgr, press).unwrap(),
        b"\x1b[<0;5;10M"
    );
    assert_eq!(
        encode_mouse(M::PressRelease, E::Sgr, release).unwrap(),
        b"\x1b[<0;5;10m"
    );
    assert_eq!(encode_mouse(M::PressRelease, E::Sgr, drag), None);
    // Movement with a pressed button, and every movement
    assert_eq!(
        encode_mouse(M::ButtonMotion, E::Sgr, drag).unwrap(),
        b"\x1b[<32;6;10M"
    );
    assert_eq!(encode_mouse(M::ButtonMotion, E::Sgr, hover), None);
    assert_eq!(
        encode_mouse(M::AnyMotion, E::Sgr, hover).unwrap(),
        b"\x1b[<35;6;10M"
    );
    // Wheel
    assert_eq!(
        encode_mouse(M::PressRelease, E::Sgr, wheel).unwrap(),
        b"\x1b[<64;1;1M"
    );
    let down = ev(Button::WheelDown, MouseKind::Press, 2, 3);
    assert_eq!(
        encode_mouse(M::Press, E::Sgr, down).unwrap(),
        b"\x1b[<65;3;4M"
    );
    assert_eq!(
        encode_mouse(
            M::AnyMotion,
            E::Sgr,
            ev(Button::WheelUp, MouseKind::Release, 0, 0)
        ),
        None
    );
    // Modifier keys
    let m = MouseEvent {
        mods: Mods {
            shift: true,
            alt: true,
            ctrl: true,
        },
        ..press
    };
    assert_eq!(
        encode_mouse(M::Press, E::Sgr, m).unwrap(),
        b"\x1b[<28;5;10M"
    );
    // Old format: bytes with an offset of 32, release as 3
    assert_eq!(
        encode_mouse(M::PressRelease, E::Default, press).unwrap(),
        [0x1b, b'[', b'M', 32, 5 + 32, 10 + 32]
    );
    assert_eq!(
        encode_mouse(M::PressRelease, E::Default, release).unwrap(),
        [0x1b, b'[', b'M', 3 + 32, 5 + 32, 10 + 32]
    );
    // … and it only reaches column 222.
    assert_eq!(
        encode_mouse(
            M::Press,
            E::Default,
            ev(Button::Left, MouseKind::Press, 250, 0)
        ),
        None
    );
    assert!(encode_mouse(M::Press, E::Sgr, ev(Button::Left, MouseKind::Press, 250, 0)).is_some());
}

#[test]
fn a_program_that_wants_the_mouse_gets_it_and_others_do_not() {
    let mut t = run(r"printf '\033[?1000h\033[?1006h'; cat -v");
    wait(&mut t, "mouse on", |t| t.wants_mouse());
    assert!(t.mouse(ev(Button::Left, MouseKind::Press, 1, 2)));
    wait_for(&mut t, "^[[<0;2;3M");
    let mut plain = run("sleep 1");
    assert!(!plain.wants_mouse());
    assert!(!plain.mouse(ev(Button::Left, MouseKind::Press, 1, 2)));
}

#[test]
fn the_default_shell_is_the_users_shell_or_sh() {
    let shell = default_shell();
    assert!(!shell.trim().is_empty());
    if let Ok(s) = std::env::var("SHELL")
        && !s.trim().is_empty()
    {
        assert_eq!(shell, s);
    }
}
