//! Mouse events for programs that read the mouse themselves (`vim`, `htop`, `less`).

use vt100::{MouseProtocolEncoding, MouseProtocolMode};

use crate::keys::Mods;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    /// Movement without a pressed button.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseKind {
    Press,
    Release,
    /// Movement (with or without a pressed button).
    Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseEvent {
    pub button: Button,
    pub kind: MouseKind,
    /// Cell, counted from 0.
    pub col: u16,
    pub row: u16,
    pub mods: Mods,
}

/// The bytes for a mouse event, if the program wants it in its current mode.
pub fn encode_mouse(
    mode: MouseProtocolMode,
    encoding: MouseProtocolEncoding,
    ev: MouseEvent,
) -> Option<Vec<u8>> {
    let wheel = matches!(ev.button, Button::WheelUp | Button::WheelDown);
    let wanted = match mode {
        MouseProtocolMode::None => false,
        MouseProtocolMode::Press => ev.kind == MouseKind::Press,
        MouseProtocolMode::PressRelease => ev.kind != MouseKind::Move,
        MouseProtocolMode::ButtonMotion => ev.kind != MouseKind::Move || ev.button != Button::None,
        MouseProtocolMode::AnyMotion => true,
    };
    if !wanted {
        return None;
    }
    // The wheel only sends a press; there is no release for it.
    if wheel && ev.kind != MouseKind::Press {
        return None;
    }
    let mut code: u8 = match ev.button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
        Button::None => 3,
        Button::WheelUp => 64,
        Button::WheelDown => 65,
    };
    if ev.mods.shift {
        code += 4;
    }
    if ev.mods.alt {
        code += 8;
    }
    if ev.mods.ctrl {
        code += 16;
    }
    if ev.kind == MouseKind::Move {
        code += 32;
    }
    let (x, y) = (u32::from(ev.col) + 1, u32::from(ev.row) + 1);
    match encoding {
        MouseProtocolEncoding::Sgr => {
            let end = if ev.kind == MouseKind::Release {
                'm'
            } else {
                'M'
            };
            Some(format!("\x1b[<{code};{x};{y}{end}").into_bytes())
        }
        MouseProtocolEncoding::Default | MouseProtocolEncoding::Utf8 => {
            // In the old format a release has the code 3, and values above 222 do not fit.
            let code = if ev.kind == MouseKind::Release {
                (code & !0b11) | 3
            } else {
                code
            };
            if x > 222 || y > 222 {
                return None;
            }
            Some(vec![
                0x1b,
                b'[',
                b'M',
                code + 32,
                x as u8 + 32,
                y as u8 + 32,
            ])
        }
    }
}
