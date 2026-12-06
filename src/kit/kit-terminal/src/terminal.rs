use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use vt100::{Callbacks, Parser, Screen};

use crate::keys::{Key, Mods, encode_key};
use crate::mouse::{MouseEvent, encode_mouse};
use crate::selection::{Mode, Pos, Selection, word_range};

/// How much output is processed in one pass; the rest follows in the next one (so that a `cat` of
/// a large file does not stall the interface).
const PUMP_BUDGET: usize = 256 * 1024;

/// How the terminal starts.
#[derive(Clone, Debug)]
pub struct Options {
    /// The program, usually the shell of the user.
    pub shell: String,
    pub args: Vec<String>,
    /// Working folder; without one that of the application.
    pub cwd: Option<PathBuf>,
    /// Additional environment variables.
    pub env: Vec<(String, String)>,
    pub rows: u16,
    pub cols: u16,
    /// How many lines the terminal keeps for scrolling back.
    pub scrollback: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            shell: default_shell(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            rows: 24,
            cols: 80,
            scrollback: 5000,
        }
    }
}

/// The shell of the user (`$SHELL`), else `/bin/sh`.
pub fn default_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "/bin/sh".to_owned())
}

/// How the process ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exit {
    pub code: Option<u32>,
    pub signal: Option<String>,
}

/// What the program in the terminal reports and what we have to answer.
#[derive(Default)]
struct Events {
    /// Answers to requests of the program (cursor position, device attributes).
    replies: Vec<u8>,
    title: Option<String>,
    bell: bool,
}

impl Callbacks for Events {
    fn audible_bell(&mut self, _: &mut Screen) {
        self.bell = true;
    }

    fn set_window_title(&mut self, _: &mut Screen, title: &[u8]) {
        self.title = Some(String::from_utf8_lossy(title).into_owned());
    }

    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        i1: Option<u8>,
        i2: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        let first = params.first().and_then(|p| p.first()).copied();
        match (i1, i2, c) {
            // Status report and cursor position
            (None, None, 'n') if first == Some(5) => self.replies.extend(b"\x1b[0n"),
            (None, None, 'n') if first == Some(6) => {
                let (row, col) = screen.cursor_position();
                self.replies
                    .extend(format!("\x1b[{};{}R", row + 1, col + 1).into_bytes());
            }
            // Device attributes: a VT220 with colors
            (None, None, 'c') if first.unwrap_or(0) == 0 => {
                self.replies.extend(b"\x1b[?62;22c");
            }
            (Some(b'>'), None, 'c') => self.replies.extend(b"\x1b[>0;0;0c"),
            _ => {}
        }
    }
}

/// What one pass of [`Terminal::pump`] found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pump {
    /// The screen changed.
    pub changed: bool,
    /// More output is waiting (the budget was used up).
    pub more: bool,
    /// The process ended in this pass.
    pub exited: bool,
    /// The program rang the bell.
    pub bell: bool,
}

pub struct Terminal {
    parser: Parser<Events>,
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn Child + Send + Sync>,
    rx: Receiver<Vec<u8>>,
    eof: bool,
    exit: Option<Exit>,
    title: Option<String>,
    rows: u16,
    cols: u16,
}

impl Terminal {
    /// Starts the shell. `wake` is called from the reading thread as soon as output is there and
    /// should wake the interface so that it fetches it ([`Terminal::pump`]).
    pub fn spawn(options: &Options, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let (rows, cols) = (options.rows.max(1), options.cols.max(1));
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| e.to_string())?;
        let mut cmd = CommandBuilder::new(&options.shell);
        cmd.args(&options.args);
        if let Some(dir) = &options.cwd {
            cmd.cwd(dir);
        }
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        for (k, v) in &options.env {
            cmd.env(k, v);
        }
        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("{}: {e}", options.shell))?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let (tx, rx) = channel();
        thread::spawn(move || {
            let mut buf = [0u8; 16 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                        wake();
                    }
                }
            }
            // The end of the output: the process is gone.
            wake();
        });
        Ok(Self {
            parser: Parser::new_with_callbacks(rows, cols, options.scrollback, Events::default()),
            master: pair.master,
            writer,
            child,
            rx,
            eof: false,
            exit: None,
            title: None,
            rows,
            cols,
        })
    }

    /// Fetches the output of the program and updates the screen.
    pub fn pump(&mut self) -> Pump {
        let mut out = Pump::default();
        let mut budget = PUMP_BUDGET;
        while budget > 0 {
            match self.rx.try_recv() {
                Ok(bytes) => {
                    budget = budget.saturating_sub(bytes.len());
                    self.parser.process(&bytes);
                    out.changed = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.eof = true;
                    break;
                }
            }
        }
        out.more = budget == 0;
        let events = self.parser.callbacks_mut();
        if !events.replies.is_empty() {
            let replies = std::mem::take(&mut events.replies);
            let _ = self.writer.write_all(&replies);
            let _ = self.writer.flush();
        }
        if let Some(t) = events.title.take() {
            self.title = Some(t);
            out.changed = true;
        }
        out.bell = std::mem::take(&mut events.bell);
        if self.exit.is_none()
            && let Ok(Some(status)) = self.child.try_wait()
            && (self.eof || !out.more)
        {
            // The process only counts as ended once everything it wrote has been read.
            if self.eof || self.rx.try_recv().is_err() {
                self.exit = Some(Exit {
                    code: Some(status.exit_code()),
                    signal: status.signal().map(str::to_owned),
                });
                out.exited = true;
                out.changed = true;
            }
        }
        out
    }

    /// Sends bytes to the program (keys, pasting).
    pub fn write(&mut self, bytes: &[u8]) {
        if self.exit.is_some() || bytes.is_empty() {
            return;
        }
        let _ = self.writer.write_all(bytes);
        let _ = self.writer.flush();
    }

    /// A key; returns whether something was sent.
    pub fn key(&mut self, key: Key, mods: Mods) -> bool {
        let bytes = encode_key(key, mods, self.screen().application_cursor());
        let sent = !bytes.is_empty() && self.exit.is_none();
        self.write(&bytes);
        sent
    }

    /// Pastes text; with "bracketed paste" of the program inside its brackets, so that a shell does
    /// not run pasted lines at once.
    pub fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\n', "\r");
        if self.screen().bracketed_paste() {
            // An end marker in the text must not close the bracket early.
            let safe = text.replace("\x1b[201~", "");
            self.write(format!("\x1b[200~{safe}\x1b[201~").as_bytes());
        } else {
            self.write(text.as_bytes());
        }
    }

    /// A mouse event for programs that read the mouse; `false` if the program does not want one
    /// (then the mouse belongs to the view: selection and scrolling).
    pub fn mouse(&mut self, ev: MouseEvent) -> bool {
        let screen = self.screen();
        let bytes = encode_mouse(
            screen.mouse_protocol_mode(),
            screen.mouse_protocol_encoding(),
            ev,
        );
        match bytes {
            Some(b) => {
                self.write(&b);
                true
            }
            None => false,
        }
    }

    /// Whether the program wants the mouse for itself.
    pub fn wants_mouse(&self) -> bool {
        self.screen().mouse_protocol_mode() != vt100::MouseProtocolMode::None
    }

    /// Changes the size (columns and rows); the program learns of it through the PTY.
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let (rows, cols) = (rows.max(1), cols.max(1));
        if (rows, cols) == (self.rows, self.cols) {
            return;
        }
        self.rows = rows;
        self.cols = cols;
        let _ = self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        });
        self.parser.screen_mut().set_size(rows, cols);
    }

    pub fn size(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    pub fn screen(&self) -> &Screen {
        self.parser.screen()
    }

    /// The title set by the program (for example "user@host: ~/project").
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// How the process ended, or `None` while it runs.
    pub fn exit(&self) -> Option<&Exit> {
        self.exit.as_ref()
    }

    /// Ends the process.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
    }

    /// The process id of the shell (for displays and tests).
    pub fn process_id(&self) -> Option<u32> {
        self.child.process_id()
    }

    // ---- Scrolling ----------------------------------------------------------------------------

    /// How far it is scrolled back (0 = at the bottom, at the prompt).
    pub fn scroll_offset(&self) -> usize {
        self.screen().scrollback()
    }

    /// How many lines of the buffer lie above the window.
    pub fn scrollback_len(&mut self) -> usize {
        let at = self.screen().scrollback();
        let screen = self.parser.screen_mut();
        screen.set_scrollback(usize::MAX);
        let len = screen.scrollback();
        screen.set_scrollback(at);
        len
    }

    /// Scrolls by `lines`; positive goes back into the past.
    pub fn scroll_by(&mut self, lines: isize) {
        let at = self.screen().scrollback();
        let to = at.saturating_add_signed(lines);
        self.parser.screen_mut().set_scrollback(to);
    }

    pub fn scroll_to_bottom(&mut self) {
        self.parser.screen_mut().set_scrollback(0);
    }

    // ---- Text and selection ----------------------------------------------------------------------

    /// Line `line` of the whole buffer (0 = oldest) as text without trailing white space.
    pub fn line_text(&mut self, line: usize) -> String {
        self.with_line(line, |screen, row| {
            screen
                .rows(0, screen.size().1)
                .nth(usize::from(row))
                .unwrap_or_default()
        })
    }

    /// The last `n` lines of the buffer (screen and scrollback), the newest last.
    pub fn tail_text(&mut self, n: usize) -> Vec<String> {
        let total = self.scrollback_len() + usize::from(self.rows);
        (total.saturating_sub(n)..total)
            .map(|i| self.line_text(i))
            .collect()
    }

    /// Whether the line is wrapped at its end (it continues in the next one).
    pub fn line_wrapped(&mut self, line: usize) -> bool {
        self.with_line(line, |screen, row| screen.row_wrapped(row))
    }

    /// Brings the line into the window and calls `f` with the screen and the line in the window.
    fn with_line<R>(&mut self, line: usize, f: impl FnOnce(&Screen, u16) -> R) -> R {
        let at = self.screen().scrollback();
        let total = self.scrollback_len();
        let (offset, row) = if line >= total {
            (0, (line - total).min(usize::from(self.rows) - 1))
        } else {
            (total - line, 0)
        };
        self.parser.screen_mut().set_scrollback(offset);
        let result = f(self.parser.screen(), row as u16);
        self.parser.screen_mut().set_scrollback(at);
        result
    }

    /// The line of the buffer that stands in window row `row`.
    pub fn line_at_row(&mut self, row: u16) -> usize {
        let total = self.scrollback_len();
        total - self.scroll_offset().min(total) + usize::from(row)
    }

    /// The selection that a click at this position starts.
    pub fn start_selection(&self, at: Pos, mode: Mode) -> Selection {
        Selection::new(at, mode)
    }

    /// Drags the end of the selection to the position.
    pub fn extend_selection(&self, sel: &mut Selection, to: Pos) {
        sel.head = to;
    }

    /// The range the selection covers, in the order of the text: widened to whole words for a word
    /// selection, to whole lines for a line selection.
    pub fn selection_range(&mut self, sel: &Selection) -> (Pos, Pos) {
        let (mut a, mut b) = sel.ordered();
        let last = self.cols.saturating_sub(1);
        match sel.mode {
            Mode::Chars => {}
            Mode::Words => {
                let start = self.line_text(a.line);
                if let Some((from, _)) = word_range(&start, a.col) {
                    a.col = from;
                }
                let end = self.line_text(b.line);
                if let Some((_, to)) = word_range(&end, b.col) {
                    b.col = to;
                }
            }
            Mode::Lines => {
                a.col = 0;
                b.col = last;
            }
        }
        (a, b)
    }

    /// The selected text: lines separated by line breaks, except where the terminal wrapped them
    /// itself; white space at the end of a line is dropped.
    pub fn selected_text(&mut self, sel: &Selection) -> String {
        let (a, b) = self.selection_range(sel);
        let mut out = String::new();
        for line in a.line..=b.line {
            let text = self.line_text(line);
            let chars: Vec<char> = text.chars().collect();
            let from = if line == a.line {
                usize::from(a.col)
            } else {
                0
            };
            let to = if line == b.line {
                usize::from(b.col) + 1
            } else {
                chars.len()
            };
            let part: String = chars
                .iter()
                .skip(from)
                .take(to.saturating_sub(from))
                .collect();
            out.push_str(part.trim_end());
            if line != b.line && !self.line_wrapped(line) {
                out.push('\n');
            }
        }
        out
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}
