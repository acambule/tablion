//! Context menus: one look for all of them (more room than egui gives, a column for icons) and
//! the entries with their icons.

use std::sync::{Arc, Mutex, PoisonError};

use egui::containers::menu::{SubMenuButton, menu_style as egui_menu_style};
use egui::{
    Atom, Atoms, Button, Color32, Context, Id, Image, Margin, Popup, Pos2, Rect, Response, Style,
    TextStyle, TextureId, Ui, pos2, vec2,
};

use crate::IconManager;

/// The side of the icon of an entry.
const ICON: f32 = 16.0;
const MIN_WIDTH: f32 = 190.0;
/// The body text size the spacing below is meant for; other sizes scale it.
const BASE_TEXT: f32 = 13.5;

/// The textures of the icons, kept in the egui context, so that whoever draws an icon does not
/// need a cache of its own.
fn texture(ctx: &Context, name: &str, size: f32) -> Option<TextureId> {
    let id = Id::new("kit_icons_shared");
    let icons: Arc<Mutex<IconManager>> = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Arc<Mutex<IconManager>>>(id)
            .clone()
    });
    let mut icons = icons.lock().unwrap_or_else(PoisonError::into_inner);
    icons.texture(ctx, name, size)
}

/// Draws the icon `name`, `size` points wide, around `center`.
pub fn icon_at(painter: &egui::Painter, name: &str, center: Pos2, size: f32, color: Color32) {
    if let Some(icon) = texture(painter.ctx(), name, size) {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let rect = Rect::from_center_size(center, vec2(size, size));
        painter.image(icon, rect, uv, color);
    }
}

/// The spacing of a context menu and of its sub menus.
pub fn menu_style(style: &mut Style) {
    egui_menu_style(style);
    let body = style
        .text_styles
        .get(&TextStyle::Body)
        .map_or(BASE_TEXT, |font| font.size);
    let scale = body / BASE_TEXT;
    style.spacing.button_padding = vec2(10.0, 5.0) * scale;
    style.spacing.item_spacing.y = 2.0;
    style.spacing.interact_size.y = 28.0 * scale;
    style.spacing.icon_spacing = 8.0;
    style.spacing.menu_margin = Margin::same(6);
}

/// The context menu of `response`, opened by the right button.
pub fn context_menu(response: &Response, add: impl FnOnce(&mut Ui)) {
    Popup::context_menu(response).style(menu_style).show(|ui| {
        ui.set_min_width(MIN_WIDTH);
        add(ui);
    });
}

/// The content of an entry: the icon, or the room for it, then the text.
fn content<'a>(ui: &Ui, icon: Option<&str>, label: &str) -> Atoms<'a> {
    let size = vec2(ICON, ICON);
    let color = ui.visuals().text_color();
    let picture = icon.and_then(|name| texture(ui.ctx(), name, ICON));
    let first = match picture {
        Some(id) => Atom::from(Image::new((id, size)).tint(color)),
        None => Atom::custom(Id::new("kit_menu_no_icon"), size),
    };
    let mut atoms = Atoms::new(first);
    atoms.push_right(label.to_owned());
    atoms
}

/// An entry of a menu as a button, for adding it enabled or not.
pub fn menu_button_of<'a>(ui: &Ui, icon: Option<&str>, label: &str) -> Button<'a> {
    Button::new(content(ui, icon, label))
}

/// An entry of a menu.
pub fn menu_item(ui: &mut Ui, icon: Option<&str>, label: &str) -> Response {
    let button = menu_button_of(ui, icon, label);
    ui.add(button)
}

/// An entry that opens a sub menu; the response is the one of the entry.
pub fn sub_menu(
    ui: &mut Ui,
    icon: Option<&str>,
    label: &str,
    add: impl FnOnce(&mut Ui),
) -> Response {
    let mut atoms = content(ui, icon, label);
    // The sign that more follows, at the right.
    atoms.push_right(Atom::grow());
    if let Some(id) = texture(ui.ctx(), "tree.chevronRight", ICON) {
        let color = ui.visuals().weak_text_color();
        atoms.push_right(Image::new((id, vec2(ICON, ICON))).tint(color));
    }
    SubMenuButton::from_button(Button::new(atoms))
        .ui(ui, |ui| {
            ui.set_min_width(MIN_WIDTH);
            add(ui);
        })
        .0
}
