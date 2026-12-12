//! Built-in icon set for the application.
//!
//! Icons are addressed by logical names (`"activity.files"`, `"tab.close"`, ...) that are
//! independent of the embedded SVG files. Each icon is rasterized in white with an alpha channel,
//! so callers tint it at paint time (`painter.image(texture, rect, uv, tint)`). An application adds
//! its own with [`register`].

mod builtin;
mod button;
mod manager;
mod menu;
mod render;

pub use builtin::{ICONS, register, registered, svg};
pub use button::{BUTTON, GLYPH, icon_button, paint_icon};
pub use manager::IconManager;
pub use menu::{context_menu, icon_at, menu_button_of, menu_item, menu_style, sub_menu};
pub use render::{Raster, render, render_color};

#[cfg(test)]
mod tests;
