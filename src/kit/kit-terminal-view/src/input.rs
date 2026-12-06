//! From the events of egui to what the program in the terminal gets.
//!
//! egui turns Ctrl+C, Ctrl+X and Ctrl+V into clipboard events and sends no key stroke for them.
//! In a terminal these are control characters of the shell; only together with Shift do they mean
//! copy and paste.

use kit_app::egui::{self, Event, Modifiers};
use kit_terminal::{Key, Mods};

/// What an event asks of the terminal.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Input<'a> {
    /// Typed text.
    Text(&'a str),
    Key(Key, Mods),
    /// Copy the selection.
    Copy,
    /// Paste this text.
    Paste(&'a str),
    /// Ask for the clipboard; a paste event follows.
    RequestPaste,
    /// Scroll the history by pages; positive goes back.
    Page(i8),
}

/// Ctrl: on Linux `ctrl` and `command` are the same, and depending on the way only one arrives.
fn ctrl(m: Modifiers) -> bool {
    m.ctrl || m.command
}

pub(crate) fn mods_of(m: Modifiers) -> Mods {
    Mods {
        shift: m.shift,
        alt: m.alt,
        ctrl: ctrl(m),
    }
}

const CONTROL: Mods = Mods {
    shift: false,
    alt: false,
    ctrl: true,
};

/// Reads one event. `shift`: whether Shift is held (the clipboard events do not say).
/// `paste_wanted`: the application asked for the clipboard (menu "Paste").
pub(crate) fn read(event: &Event, shift: bool, paste_wanted: bool) -> Option<Input<'_>> {
    match event {
        Event::Text(t) if !t.is_empty() && !t.chars().all(char::is_control) => Some(Input::Text(t)),
        Event::Copy if shift => Some(Input::Copy),
        Event::Copy => Some(Input::Key(Key::Char('c'), CONTROL)),
        Event::Cut => Some(Input::Key(Key::Char('x'), CONTROL)),
        Event::Paste(text) if shift || paste_wanted => Some(Input::Paste(text)),
        Event::Paste(_) => Some(Input::Key(Key::Char('v'), CONTROL)),
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            let m = *modifiers;
            if *key == egui::Key::Insert && ctrl(m) && !m.shift {
                return Some(Input::Copy);
            }
            if m.shift && !ctrl(m) {
                match key {
                    egui::Key::Insert => return Some(Input::RequestPaste),
                    egui::Key::PageUp => return Some(Input::Page(1)),
                    egui::Key::PageDown => return Some(Input::Page(-1)),
                    _ => {}
                }
            }
            map_key(*key, m).map(|k| Input::Key(k, mods_of(m)))
        }
        _ => None,
    }
}

/// The terminal key for an egui key. Letters and signs only with Ctrl or Alt (without them they
/// arrive as text); AltGr (Ctrl and Alt at once) arrives as text as well.
pub(crate) fn map_key(key: egui::Key, m: Modifiers) -> Option<Key> {
    use egui::Key as K;
    let named = match key {
        K::Enter => Some(Key::Enter),
        K::Tab => Some(Key::Tab),
        K::Backspace => Some(Key::Backspace),
        K::Escape => Some(Key::Escape),
        K::ArrowUp => Some(Key::Up),
        K::ArrowDown => Some(Key::Down),
        K::ArrowLeft => Some(Key::Left),
        K::ArrowRight => Some(Key::Right),
        K::Home => Some(Key::Home),
        K::End => Some(Key::End),
        K::PageUp => Some(Key::PageUp),
        K::PageDown => Some(Key::PageDown),
        K::Insert => Some(Key::Insert),
        K::Delete => Some(Key::Delete),
        K::F1 => Some(Key::F(1)),
        K::F2 => Some(Key::F(2)),
        K::F3 => Some(Key::F(3)),
        K::F4 => Some(Key::F(4)),
        K::F5 => Some(Key::F(5)),
        K::F6 => Some(Key::F(6)),
        K::F7 => Some(Key::F(7)),
        K::F8 => Some(Key::F(8)),
        K::F9 => Some(Key::F(9)),
        K::F10 => Some(Key::F(10)),
        K::F11 => Some(Key::F(11)),
        K::F12 => Some(Key::F(12)),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    if !(ctrl(m) || m.alt) || (ctrl(m) && m.alt) {
        return None;
    }
    let name = key.name();
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => Some(Key::Char(c.to_ascii_lowercase())),
        _ => match key {
            K::Space => Some(Key::Char(' ')),
            K::OpenBracket => Some(Key::Char('[')),
            K::CloseBracket => Some(Key::Char(']')),
            K::Backslash => Some(Key::Char('\\')),
            K::Minus => Some(Key::Char('-')),
            _ => None,
        },
    }
}
