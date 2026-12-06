//! Key bindings as data.
//!
//! * [`Chord`]: a key combination (key plus Ctrl/Alt/Shift), readable and storable as
//!   `"ctrl+shift+k"`, displayable as "Ctrl+Shift+K".
//! * [`Keymap`]: the mapping shortcut -> command id, read from `keybindings.json`. The bundled
//!   file is built in; a user file can add or replace entries, or remove them with
//!   `"-command"`.
//! * [`Layout`]: a whole shortcut set as a file that only describes the differences from the
//!   base; [`Keymap::with_layout`] assembles the mapping from it.
//! * [`CommandInfo`]: name and category of a command for display.
//!
//! The crate does not know any commands itself; the application registers and executes them.

mod chord;
mod keymap;
mod layout;
pub mod userfile;
mod when;

pub use chord::{Chord, ChordError, Keys};
pub use keymap::{Binding, CommandInfo, Keymap, Source};
pub use layout::{Layout, LayoutSource, builtin_layouts, load_user_layouts, valid_id};
pub use when::{Context, FOCUS_AREAS, When, overlap};

#[cfg(test)]
mod tests;
