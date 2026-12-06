//! The clipboard for files, in the formats that Dolphin, Nautilus and other programs understand
//! (see [`formats`]): copy and cut in one program, paste in another.
//!
//! * [`Clipboard::connect`] puts it on the Wayland connection of the window. winit 0.30 does not
//!   carry files through the clipboard, and Ctrl+V does not reach the application when the
//!   clipboard holds no text; this crate sees the keyboard itself ([`Event::PasteKey`]).
//! * [`Clipboard::memory`] is a clipboard inside the process, for tests and for a window that
//!   is not on Wayland.
//! * Nothing here blocks the window: [`Clipboard::offer`] only queues the offer, and
//!   [`Clipboard::read_files`] waits for another program, so it belongs on a task of its own
//!   (it has a deadline).
//!
//! * Files can also be dragged to and from other programs ([`Clipboard::connect_window`]); Ark's
//!   archives are recognized, but extracting them is left to the application.
//!
//! The interface does not show Wayland, so that the crate can later give way to the clipboard
//! of winit 0.31.

mod ark;
mod formats;
mod memory;
mod uri;
mod wayland;

use std::sync::Arc;
use std::time::Duration;

use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

pub use ark::extract as extract_ark;
pub use formats::{FileList, MAX_BYTES, MAX_FILES, Mode, ParseError};
pub use uri::{from_uri, to_uri};

/// Wakes the window up (in egui: `ctx.request_repaint()`).
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Why the clipboard did not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The window is not on Wayland.
    NotWayland,
    /// The connection could not be used.
    Connect(String),
    /// No key or mouse button was pressed in the window yet: the compositor would not accept
    /// the clipboard.
    NoInput,
    /// The other program did not answer in time.
    Timeout,
    /// The other program sent more than [`MAX_BYTES`].
    TooLarge,
    /// The list holds more than [`MAX_FILES`] entries.
    TooMany,
    /// Reading from the other program failed.
    Io(String),
    /// The clipboard was shut down.
    Gone,
}

/// What the program that drags offers to do with the files. The other actions of the protocol
/// (asking, linking) are not carried out between programs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragAction {
    Copy,
    Move,
}

/// What was dropped on the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropContent {
    /// Files of this machine.
    Files(FileList),
    /// Files in an archive, which Ark extracts when asked over D-Bus: the service and the object
    /// path to ask (`org.kde.ark.DndExtract.extractSelectedFilesTo`).
    Ark { service: String, path: String },
}

/// What happened outside of a call.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Ctrl+V was pressed in the window. It is sent even when the clipboard holds no text, in
    /// which case the window system gives the application no paste event. A text clipboard
    /// makes the window system send the paste as well: treat both as one.
    PasteKey,
    /// Another program took the clipboard over from what [`Clipboard::offer`] put there.
    Lost,
    /// Files from another program are dragged over the window (also sent when the position or
    /// the action changes). The position is in the points of the window.
    DragOver { x: f32, y: f32, action: DragAction },
    /// The drag left the window without a drop.
    DragLeave,
    /// The drag ended with a drop: what was in it, read from the other program.
    Dropped {
        content: Result<DropContent, Error>,
        action: DragAction,
    },
    /// A drag that [`Clipboard::start_drag`] began has ended, whatever the outcome.
    DragEnded,
}

enum Backend {
    Memory(memory::Memory),
    Wayland(wayland::Wayland),
}

/// The clipboard for files. Cheap to clone; all clones are the same clipboard.
#[derive(Clone)]
pub struct Clipboard(Arc<Backend>);

impl Clipboard {
    /// A clipboard inside the process. What it holds is what `offer` put there, or what
    /// [`Clipboard::simulate_other_program`] says.
    pub fn memory() -> Self {
        Self(Arc::new(Backend::Memory(memory::Memory::default())))
    }

    /// The clipboard on the Wayland connection of the window.
    ///
    /// # Safety
    /// `display` must be the live `wl_display` of the window, and [`Clipboard::shutdown`] must
    /// have run before the display is closed: a thread of this crate uses the connection until
    /// then.
    pub unsafe fn connect(display: RawDisplayHandle, wake: Wake) -> Result<Self, Error> {
        let RawDisplayHandle::Wayland(handle) = display else {
            return Err(Error::NotWayland);
        };
        // SAFETY: the caller guarantees that the display is alive until `shutdown`.
        let wayland = unsafe { wayland::Wayland::new(handle.display.as_ptr(), None, wake)? };
        Ok(Self(Arc::new(Backend::Wayland(wayland))))
    }

    /// Like [`Clipboard::connect`], and the window is known, so that files can be dragged to and
    /// from other programs (`Event::DragOver`, [`Clipboard::start_drag`]).
    ///
    /// # Safety
    /// As [`Clipboard::connect`]; the surface of `window` must live until `shutdown` as well.
    pub unsafe fn connect_window(
        display: RawDisplayHandle,
        window: RawWindowHandle,
        wake: Wake,
    ) -> Result<Self, Error> {
        let (RawDisplayHandle::Wayland(d), RawWindowHandle::Wayland(w)) = (display, window) else {
            return Err(Error::NotWayland);
        };
        // SAFETY: the caller guarantees that display and surface are alive until `shutdown`.
        let wayland =
            unsafe { wayland::Wayland::new(d.display.as_ptr(), Some(w.surface.as_ptr()), wake)? };
        Ok(Self(Arc::new(Backend::Wayland(wayland))))
    }

    /// Hands the running drag with the primary button over to the window system, so that the
    /// files can be dropped on other programs. Call it while the button is still down. The end
    /// comes as `Event::DragEnded`.
    pub fn start_drag(&self, list: FileList) -> Result<(), Error> {
        match &*self.0 {
            Backend::Memory(m) => m.start_drag(list),
            Backend::Wayland(w) => w.start_drag(list),
        }
    }

    /// Whether a drop on the window would be taken now. Files dragged over the window are
    /// accepted at first; the application says no where it has no place for them, so that the
    /// other program shows it.
    pub fn accept_drop(&self, accept: bool) {
        if let Backend::Wayland(w) = &*self.0 {
            w.accept_drop(accept);
        }
    }

    /// Puts files in the clipboard. Returns at once; other programs read them when they paste.
    pub fn offer(&self, list: FileList) -> Result<(), Error> {
        match &*self.0 {
            Backend::Memory(m) => m.offer(list),
            Backend::Wayland(w) => w.offer(list),
        }
    }

    /// Empties the clipboard if it still holds what [`Clipboard::offer`] put there.
    pub fn clear(&self) {
        match &*self.0 {
            Backend::Memory(m) => m.clear(),
            Backend::Wayland(w) => w.clear(),
        }
    }

    /// What this program put in the clipboard, as long as it is still there.
    pub fn own(&self) -> Option<FileList> {
        match &*self.0 {
            Backend::Memory(m) => m.own(),
            Backend::Wayland(w) => w.own(),
        }
    }

    /// Whether the clipboard seems to hold files (only the format names are looked at).
    pub fn has_files(&self) -> bool {
        match &*self.0 {
            Backend::Memory(m) => m.has_files(),
            Backend::Wayland(w) => w.has_files(),
        }
    }

    /// The files in the clipboard; `None` if it holds something else. Waits for the other
    /// program up to `timeout`: call it from a task, not from the window thread.
    pub fn read_files(&self, timeout: Duration) -> Result<Option<FileList>, Error> {
        match &*self.0 {
            Backend::Memory(m) => m.read(),
            Backend::Wayland(w) => w.read(timeout),
        }
    }

    /// What happened since the last call.
    pub fn poll(&self) -> Vec<Event> {
        match &*self.0 {
            Backend::Memory(m) => m.poll(),
            Backend::Wayland(w) => w.poll(),
        }
    }

    /// Stops the thread of the connection. Call it before the window goes away. Later calls
    /// fail with [`Error::Gone`].
    pub fn shutdown(&self) {
        if let Backend::Wayland(w) = &*self.0 {
            w.shutdown();
        }
    }

    /// For tests of the in-process clipboard: another program puts these formats in the
    /// clipboard (taking it from whoever had it, which gives [`Event::Lost`]). Does nothing
    /// with a Wayland clipboard.
    pub fn simulate_other_program(&self, formats: Vec<(String, Vec<u8>)>) {
        if let Backend::Memory(m) = &*self.0 {
            m.take_over(formats);
        }
    }

    /// For tests of the in-process clipboard: another program drags over the window, or drops.
    pub fn simulate_event(&self, event: Event) {
        if let Backend::Memory(m) = &*self.0 {
            m.push(event);
        }
    }

    /// What `start_drag` handed over last, for tests of the in-process clipboard.
    pub fn dragged(&self) -> Option<FileList> {
        match &*self.0 {
            Backend::Memory(m) => m.dragged(),
            Backend::Wayland(_) => None,
        }
    }

    /// For tests of the in-process clipboard: Ctrl+V was pressed.
    pub fn simulate_paste_key(&self) {
        if let Backend::Memory(m) = &*self.0 {
            m.paste_key();
        }
    }
}

#[cfg(test)]
mod tests;
