//! Color themes for the application in the VS Code color theme format (JSON with comments).
//!
//! * [`Theme`]: the `colors` map (UI colors) and `include` for a base theme.
//! * [`ThemeRegistry`]: built-in themes ("Default Dark", "Default Light") plus `*.json` files from the
//!   user themes folder ([`themes_dir`]); lookup by display name or file stem via
//!   [`ThemeRegistry::get`], listing via [`ThemeRegistry::names`]. Broken user files are
//!   reported as problems and never stop the registry.
//! * [`ChromePalette`]: opaque colors for the window chrome (title bar, activity bar, sidebar,
//!   tabs, status bar, ...), with fallbacks derived from the base colors.
//! * [`visuals`] and [`tint_foreground`]: mapping to [`egui::Visuals`].
//! * Color helpers: [`parse_color`], [`mix`], [`shade`], [`luminance`].

mod color;
mod palette;
mod registry;
mod theme;

pub use color::{luminance, mix, parse_color, shade};
pub use palette::{ChromePalette, tint_foreground, visuals};
pub use registry::{DEFAULT_THEME, THEMES_DIR, ThemeRegistry, dir_stamp, themes_dir};
pub use theme::{Theme, ThemeKind};
