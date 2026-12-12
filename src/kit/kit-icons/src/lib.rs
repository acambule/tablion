//! Built-in icon set for the application.
//!
//! Icons are addressed by the function they stand for (`"activity.files"`, `"tab.close"`, ...).
//! Which picture that is, a mapping says: function to `"pack:icon"`, with the kit's `mapping.jsonc`
//! below those of the application and of the user. Each icon is rasterized in white with an alpha
//! channel, so callers tint it at paint time (`painter.image(texture, rect, uv, tint)`). An
//! application adds packs ([`register_pack`]) and its mapping ([`register_mapping`]), or single
//! icons ([`register`]).

mod bundled;
mod button;
mod manager;
mod menu;
mod registry;
mod render;

pub use button::{BUTTON, GLYPH, icon_button, paint_icon};
pub use manager::IconManager;
pub use menu::{context_menu, icon_at, menu_button_of, menu_item, menu_style, sub_menu};
pub use registry::{
    add_pack, chosen_target, names, packs, register, register_mapping, register_pack, remove_pack,
    set_chosen_mapping, set_user_mapping, standard_target, svg,
};
pub use render::{Raster, render, render_color};

#[cfg(test)]
mod tests;
