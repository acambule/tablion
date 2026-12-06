//! Which side of the window the activity bar (with the primary sidebar) is on.

use egui::Rect;

/// The side of the window for the activity bar and the primary sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BarSide {
    #[default]
    Left,
    Right,
}

impl BarSide {
    /// Reads `left` or `right`; anything else counts as left.
    pub fn parse(text: &str) -> Self {
        if text.trim().eq_ignore_ascii_case("right") {
            Self::Right
        } else {
            Self::Left
        }
    }

    /// The value of the setting `window.activityBarPosition`.
    pub fn id(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// The catalog key of the menu text that moves the bar to this side.
    pub fn menu_key(self) -> &'static str {
        match self {
            Self::Left => "shell.activity_bar.left",
            Self::Right => "shell.activity_bar.right",
        }
    }
}

/// The half of the window the pointer is in.
pub fn side_at(pointer_x: f32, window: Rect) -> BarSide {
    if pointer_x < window.center().x {
        BarSide::Left
    } else {
        BarSide::Right
    }
}
