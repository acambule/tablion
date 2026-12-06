//! Colors from themes: `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`.

use egui::Color32;

/// Reads a color in VS Code notation.
pub fn parse_color(text: &str) -> Option<Color32> {
    let hex = text.trim().strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok().map(|d| d * 17);
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let (r, g, b, a) = match hex.len() {
        3 => (digit(0)?, digit(1)?, digit(2)?, 255),
        4 => (digit(0)?, digit(1)?, digit(2)?, digit(3)?),
        6 => (pair(0)?, pair(2)?, pair(4)?, 255),
        8 => (pair(0)?, pair(2)?, pair(4)?, pair(6)?),
        _ => return None,
    };
    Some(Color32::from_rgba_unmultiplied(r, g, b, a))
}

/// Mixes `over` with share `t` (0 to 1) onto `base`; the result is opaque.
pub fn mix(base: Color32, over: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |a: u8, b: u8| (f32::from(a) * (1.0 - t) + f32::from(b) * t).round() as u8;
    Color32::from_rgb(
        f(base.r(), over.r()),
        f(base.g(), over.g()),
        f(base.b(), over.b()),
    )
}

/// Lightens a color (`t` > 0) or darkens it (`t` < 0).
pub fn shade(c: Color32, t: f32) -> Color32 {
    if t >= 0.0 {
        mix(c, Color32::WHITE, t)
    } else {
        mix(c, Color32::BLACK, -t)
    }
}

/// How bright a color looks (0 to 1).
pub fn luminance(c: Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_hex_forms_are_read() {
        assert_eq!(parse_color("#fff"), Some(Color32::from_rgb(255, 255, 255)));
        assert_eq!(
            parse_color("#1e1e1e"),
            Some(Color32::from_rgb(0x1e, 0x1e, 0x1e))
        );
        assert_eq!(
            parse_color(" #569CD6 "),
            Some(Color32::from_rgb(0x56, 0x9c, 0xd6))
        );
        assert_eq!(
            parse_color("#00000080"),
            Some(Color32::from_rgba_unmultiplied(0, 0, 0, 0x80))
        );
        assert_eq!(
            parse_color("#f008"),
            Some(Color32::from_rgba_unmultiplied(255, 0, 0, 0x88))
        );
    }

    #[test]
    fn bad_colors_are_rejected() {
        for bad in [
            "",
            "#",
            "fff",
            "#ff",
            "#fffff",
            "#ggg",
            "red",
            "#1e1e1e1",
            "rgb(1,2,3)",
        ] {
            assert_eq!(parse_color(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn mixing_and_shading() {
        let a = Color32::from_rgb(0, 0, 0);
        let b = Color32::from_rgb(200, 100, 50);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(100, 50, 25));
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 2.0), b);
        assert_eq!(shade(a, 1.0), Color32::WHITE);
        assert_eq!(shade(Color32::WHITE, -1.0), Color32::BLACK);
        assert!(luminance(Color32::WHITE) > 0.99 && luminance(Color32::BLACK) < 0.01);
    }
}
