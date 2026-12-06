//! Selecting text in the terminal. Positions count from the first line of the scrollback (not of
//! the window), so that the selection stays on its text while scrolling.

/// A position: line in the whole buffer (0 = oldest line) and column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: usize,
    pub col: u16,
}

impl Pos {
    pub fn new(line: usize, col: u16) -> Self {
        Self { line, col }
    }
}

/// How the selection grows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// By characters (dragging).
    Chars,
    /// By words (double click).
    Words,
    /// By lines (triple click).
    Lines,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Pos,
    pub head: Pos,
    pub mode: Mode,
}

impl Selection {
    pub fn new(at: Pos, mode: Mode) -> Self {
        Self {
            anchor: at,
            head: at,
            mode,
        }
    }

    /// Start and end in the order of the text.
    pub fn ordered(&self) -> (Pos, Pos) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    /// Whether the selection covers anything (a click without dragging selects nothing).
    pub fn is_empty(&self) -> bool {
        self.mode == Mode::Chars && self.anchor == self.head
    }
}

/// Whether the cell lies in the range (`last_col` is the last column of the line).
pub fn range_contains(range: (Pos, Pos), line: usize, col: u16, last_col: u16) -> bool {
    let (a, b) = range;
    if line < a.line || line > b.line {
        return false;
    }
    let from = if line == a.line { a.col } else { 0 };
    let to = if line == b.line { b.col } else { last_col };
    col >= from && col <= to
}

/// Characters that belong to a "word": letters, digits and what occurs in paths, addresses and
/// options.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || "_-./~:@%+=?#&\\".contains(c)
}

/// The word at the column (start and end, both included); `None` on white space.
pub fn word_range(line: &str, col: u16) -> Option<(u16, u16)> {
    let chars: Vec<char> = line.chars().collect();
    let i = usize::from(col);
    if !chars.get(i).copied().is_some_and(is_word_char) {
        return None;
    }
    let mut a = i;
    while a > 0 && is_word_char(chars[a - 1]) {
        a -= 1;
    }
    let mut b = i;
    while b + 1 < chars.len() && is_word_char(chars[b + 1]) {
        b += 1;
    }
    Some((a as u16, b as u16))
}
