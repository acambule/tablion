//! The colors of the grid.

use kit_app::egui::Color32;
use kit_terminal::{Color, Screen};

use crate::view::Style;

const DARK: [u32; 16] = [
    0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666,
    0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xe5e5e5,
];
const LIGHT: [u32; 16] = [
    0x000000, 0xcd3131, 0x00bc00, 0x949800, 0x0451a5, 0xbc05bc, 0x0598bc, 0x555555, 0x666666,
    0xcd3131, 0x14ce14, 0xb5ba00, 0x0451a5, 0xbc05bc, 0x0598bc, 0xa5a5a5,
];

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Color number `index` of the table of 256: 16 named ones, a 6×6×6 cube and 24 shades of gray.
pub(crate) fn ansi_color(index: u8, light: bool) -> Color32 {
    match index {
        0..=15 => rgb(if light { LIGHT } else { DARK }[usize::from(index)]),
        16..=231 => {
            let i = index - 16;
            let level = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
            Color32::from_rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
        }
        232..=255 => {
            let v = 8 + 10 * (index - 232);
            Color32::from_rgb(v, v, v)
        }
    }
}

/// How a cell looks.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Look {
    pub fg: Color32,
    pub bg: Color32,
    pub italic: bool,
    pub underline: bool,
}

fn resolve(color: Color, default: Color32, light: bool, bright: bool) -> Color32 {
    match color {
        Color::Default => default,
        Color::Idx(i) => ansi_color(if bright && i < 8 { i + 8 } else { i }, light),
        Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    }
}

fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The look of a cell with inverse and dim display and bold as bright.
pub(crate) fn look_of(screen: &Screen, row: u16, col: u16, style: &Style) -> Look {
    let Some(c) = screen.cell(row, col) else {
        return Look {
            fg: style.fg,
            bg: style.bg,
            italic: false,
            underline: false,
        };
    };
    let mut fg = resolve(c.fgcolor(), style.fg, style.light, c.bold());
    let mut bg = resolve(c.bgcolor(), style.bg, style.light, false);
    if c.inverse() {
        std::mem::swap(&mut fg, &mut bg);
    }
    if c.dim() {
        fg = blend(fg, bg, 0.45);
    }
    Look {
        fg,
        bg,
        italic: c.italic(),
        underline: c.underline(),
    }
}
