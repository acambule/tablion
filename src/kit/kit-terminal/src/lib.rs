//! A terminal without a user interface: starts a shell in a pseudo terminal (PTY), reads its
//! output and keeps a screen up to date (colors, cursor, scrollback, alternate screen).
//!
//! Why a PTY: a shell and programs such as `vim` or `less` only behave as in a terminal (prompt,
//! colors, line editing, Ctrl+C) when they are attached to one. The operating system provides the
//! PTY; the control sequences of the output are read by the library `vt100`. This crate draws
//! nothing: the view reads the screen and paints it.

mod keys;
mod mouse;
mod selection;
mod terminal;

pub use keys::{Key, Mods, encode_key};
pub use mouse::{Button, MouseEvent, MouseKind, encode_mouse};
pub use selection::{Mode, Pos, Selection, range_contains, word_range};
pub use terminal::{Exit, Options, Terminal, default_shell};
pub use vt100::{Color, Screen};

#[cfg(test)]
mod tests;
