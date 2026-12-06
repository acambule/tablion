use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use egui::{Key, Modifiers};

/// A key combination. `ctrl` is the primary modifier key (Ctrl; Cmd on macOS).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChordError(pub String);

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ChordError {}

/// Name of a key as it appears in the keybindings file.
fn token(key: Key) -> String {
    match key {
        Key::ArrowUp => "up".into(),
        Key::ArrowDown => "down".into(),
        Key::ArrowLeft => "left".into(),
        Key::ArrowRight => "right".into(),
        Key::Slash => "/".into(),
        Key::OpenBracket => "[".into(),
        Key::CloseBracket => "]".into(),
        Key::Equals => "=".into(),
        Key::Minus => "-".into(),
        Key::Comma => ",".into(),
        Key::Period => ".".into(),
        Key::Semicolon => ";".into(),
        Key::Quote => "'".into(),
        Key::Backtick => "`".into(),
        Key::Num0 => "0".into(),
        Key::Num1 => "1".into(),
        Key::Num2 => "2".into(),
        Key::Num3 => "3".into(),
        Key::Num4 => "4".into(),
        Key::Num5 => "5".into(),
        Key::Num6 => "6".into(),
        Key::Num7 => "7".into(),
        Key::Num8 => "8".into(),
        Key::Num9 => "9".into(),
        other => other.name().to_lowercase(),
    }
}

/// Token -> key, including common alternative spellings.
fn key_table() -> &'static HashMap<String, Key> {
    static TABLE: OnceLock<HashMap<String, Key>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut m: HashMap<String, Key> = Key::ALL.iter().map(|&k| (token(k), k)).collect();
        for (alias, key) in [
            // Names as printed on German keyboards (accepted for convenience)
            ("rücktaste", Key::Backspace),
            ("ruecktaste", Key::Backspace),
            ("entf", Key::Delete),
            ("einfg", Key::Insert),
            ("pos1", Key::Home),
            ("ende", Key::End),
            ("leertaste", Key::Space),
            ("bildauf", Key::PageUp),
            ("bildab", Key::PageDown),
            ("arrowup", Key::ArrowUp),
            ("arrowdown", Key::ArrowDown),
            ("arrowleft", Key::ArrowLeft),
            ("arrowright", Key::ArrowRight),
            ("return", Key::Enter),
            ("esc", Key::Escape),
            ("del", Key::Delete),
            ("ins", Key::Insert),
            ("pgup", Key::PageUp),
            ("pgdn", Key::PageDown),
            ("slash", Key::Slash),
            ("openbracket", Key::OpenBracket),
            ("closebracket", Key::CloseBracket),
            ("equals", Key::Equals),
            ("minus", Key::Minus),
            ("comma", Key::Comma),
            ("period", Key::Period),
            ("semicolon", Key::Semicolon),
            ("quote", Key::Quote),
            ("backtick", Key::Backtick),
            ("\\", Key::Backslash),
            ("+", Key::Plus),
        ] {
            m.entry(alias.to_owned()).or_insert(key);
        }
        m
    })
}

/// Label of a key for display.
fn cap(key: Key) -> String {
    match key {
        // The UI fonts have no arrow glyphs: use words instead of arrows.
        Key::ArrowUp => "Up".into(),
        Key::ArrowDown => "Down".into(),
        Key::ArrowLeft => "Left".into(),
        Key::ArrowRight => "Right".into(),
        Key::Enter => "Enter".into(),
        Key::Tab => "Tab".into(),
        Key::Space => "Space".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Delete".into(),
        Key::Insert => "Insert".into(),
        Key::Escape => "Esc".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "Page Up".into(),
        Key::PageDown => "Page Down".into(),
        Key::Plus => "+".into(),
        Key::Minus => "−".into(),
        Key::Backslash => "\\".into(),
        other => {
            let t = token(other);
            if t.chars().count() == 1 {
                t.to_uppercase()
            } else {
                other.name().to_owned()
            }
        }
    }
}

impl Chord {
    pub fn new(key: Key) -> Self {
        Self {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// Combination from a key press; `ctrl` is egui's primary modifier key.
    pub fn from_event(key: Key, m: Modifiers) -> Self {
        Self {
            key,
            ctrl: m.command,
            shift: m.shift,
            alt: m.alt,
        }
    }

    pub fn without_shift(self) -> Self {
        Self {
            shift: false,
            ..self
        }
    }

    /// Reads `"ctrl+shift+k"`. Modifiers and key names are case-insensitive; `ctrl++` means the
    /// plus key.
    pub fn parse(text: &str) -> Result<Self, ChordError> {
        let trimmed = text.trim();
        let (mods, key_text) = if trimmed == "+" {
            ("", "plus")
        } else if let Some(mods) = trimmed.strip_suffix("++") {
            // "ctrl++": Ctrl and the plus key
            (mods, "plus")
        } else if trimmed.ends_with('+') {
            return Err(ChordError(format!("the key is missing in \"{text}\"")));
        } else {
            match trimmed.rsplit_once('+') {
                Some((m, k)) => (m, k),
                None => ("", trimmed),
            }
        };
        let mut chord = Chord {
            key: Key::A,
            ctrl: false,
            shift: false,
            alt: false,
        };
        for part in mods.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_lowercase().as_str() {
                "ctrl" | "control" | "strg" | "cmd" | "command" | "meta" => chord.ctrl = true,
                "shift" | "umschalt" => chord.shift = true,
                "alt" | "option" => chord.alt = true,
                other => {
                    return Err(ChordError(format!(
                        "unknown modifier key \"{other}\" in \"{text}\""
                    )));
                }
            }
        }
        let key_text = key_text.trim().to_lowercase();
        chord.key = *key_table()
            .get(&key_text)
            .ok_or_else(|| ChordError(format!("unknown key \"{key_text}\" in \"{text}\"")))?;
        Ok(chord)
    }

    /// Why this shortcut cannot be assigned, if it cannot: it would trigger while typing, or it
    /// belongs to the clipboard or to cancelling.
    pub fn reserved_reason(&self) -> Option<&'static str> {
        if self.key == Key::Escape && !self.ctrl && !self.alt && !self.shift {
            return Some("Esc is reserved for cancelling.");
        }
        if self.ctrl && !self.alt && !self.shift && matches!(self.key, Key::C | Key::X | Key::V) {
            return Some("Ctrl+C, Ctrl+X and Ctrl+V belong to the clipboard.");
        }
        let printable = self.key == Key::Space || token(self.key).chars().count() == 1;
        if printable && !self.ctrl && !self.alt {
            return Some(
                "Without Ctrl or Alt the shortcut would already trigger while typing. Add Ctrl or Alt.",
            );
        }
        None
    }

    /// Notation for the keybindings file, e.g. `"ctrl+shift+k"`.
    pub fn storage(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("ctrl".to_owned());
        }
        if self.shift {
            parts.push("shift".to_owned());
        }
        if self.alt {
            parts.push("alt".to_owned());
        }
        parts.push(token(self.key));
        parts.join("+")
    }

    /// Individual keys for display, e.g. `["Ctrl", "Shift", "K"]`.
    pub fn caps(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_owned());
        }
        if self.shift {
            parts.push("Shift".to_owned());
        }
        if self.alt {
            parts.push("Alt".to_owned());
        }
        parts.push(cap(self.key));
        parts
    }

    /// As text, e.g. `"Ctrl+Shift+K"`.
    pub fn text(&self) -> String {
        self.caps().join("+")
    }
}

/// A key sequence of one or two strokes in a row, for example `ctrl+k ctrl+c` (Ctrl+K, then
/// Ctrl+C). A single stroke is the normal case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Keys {
    pub first: Chord,
    pub second: Option<Chord>,
}

impl From<Chord> for Keys {
    fn from(first: Chord) -> Self {
        Keys::single(first)
    }
}

impl From<&Chord> for Keys {
    fn from(first: &Chord) -> Self {
        Keys::single(*first)
    }
}

impl From<&Keys> for Keys {
    fn from(keys: &Keys) -> Self {
        *keys
    }
}

impl Keys {
    pub fn single(first: Chord) -> Self {
        Self {
            first,
            second: None,
        }
    }

    pub fn pair(first: Chord, second: Chord) -> Self {
        Self {
            first,
            second: Some(second),
        }
    }

    /// Does the sequence consist of two strokes?
    pub fn is_sequence(&self) -> bool {
        self.second.is_some()
    }

    /// Reads `"ctrl+k ctrl+c"`: one or two key strokes separated by whitespace.
    pub fn parse(text: &str) -> Result<Self, ChordError> {
        let parts: Vec<&str> = text.split_whitespace().collect();
        match parts.as_slice() {
            [] => Err(ChordError("the shortcut is empty".into())),
            [one] => Ok(Keys::single(Chord::parse(one)?)),
            [a, b] => Ok(Keys::pair(Chord::parse(a)?, Chord::parse(b)?)),
            _ => Err(ChordError(format!(
                "\"{text}\" has more than two key strokes in a row"
            ))),
        }
    }

    /// Notation for the keybindings file, e.g. `"ctrl+k ctrl+c"`.
    pub fn storage(&self) -> String {
        match &self.second {
            None => self.first.storage(),
            Some(second) => format!("{} {}", self.first.storage(), second.storage()),
        }
    }

    /// As text, e.g. `"Ctrl+K Ctrl+C"`.
    pub fn text(&self) -> String {
        match &self.second {
            None => self.first.text(),
            Some(second) => format!("{} {}", self.first.text(), second.text()),
        }
    }

    /// The keys of each stroke for display, e.g. `[["Ctrl", "K"], ["Ctrl", "C"]]`.
    pub fn cap_groups(&self) -> Vec<Vec<String>> {
        let mut groups = vec![self.first.caps()];
        if let Some(second) = &self.second {
            groups.push(second.caps());
        }
        groups
    }

    /// All keys of the sequence in one list (for searching by keys).
    pub fn caps(&self) -> Vec<String> {
        self.cap_groups().into_iter().flatten().collect()
    }

    /// Why this sequence cannot be assigned, if it cannot. The first stroke follows the same rules as
    /// a single shortcut; as the second stroke only Esc (which cancels the sequence) is not
    /// assignable. Letters, digits and even Ctrl+C/X/V are allowed (Ctrl+K Ctrl+C comments in VS
    /// Code): while a sequence is open, the second stroke belongs to the sequence and not to the
    /// clipboard.
    pub fn reserved_reason(&self) -> Option<&'static str> {
        if let Some(why) = self.first.reserved_reason() {
            return Some(why);
        }
        let second = self.second.as_ref()?;
        if second.key == Key::Escape && !second.ctrl && !second.alt && !second.shift {
            return Some("Esc cancels a sequence and cannot be assigned within it.");
        }
        None
    }
}
