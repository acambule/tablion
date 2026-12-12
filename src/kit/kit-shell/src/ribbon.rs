//! The ribbon: tabs with groups of buttons below the title bar. Like the menu it draws commands and
//! does not run them; a click puts the command id into the queue.

use egui::{
    Align2, Color32, FontId, Frame, Id, Rect, Sense, Stroke, TextStyle, TextureId, Ui, pos2, vec2,
};
use kit_commands::ribbon::{Column, Group, Ribbon, Tab};
use kit_i18n::language;

use crate::menubar::Commands;

/// The smallest heights; with larger fonts the ribbon grows.
const TAB_HEIGHT: f32 = 26.0;
const SMALL_HEIGHT: f32 = 24.0;
const GROUP_TITLE_HEIGHT: f32 = 18.0;
const GROUP_PADDING: f32 = 6.0;
const BIG_ICON: f32 = 24.0;
const SMALL_ICON: f32 = 16.0;
const SHADOW_HEIGHT: f32 = 12.0;
/// Free space between the ribbon and the panels below it.
const GAP: f32 = 6.0;

/// The heights that follow the font sizes.
#[derive(Clone, Copy)]
struct Heights {
    tab: f32,
    /// One button of a stack of three.
    small: f32,
    group_title: f32,
}

impl Heights {
    fn of(ui: &Ui) -> Self {
        let body = ui.text_style_height(&TextStyle::Body);
        let small = ui.text_style_height(&TextStyle::Small);
        Self {
            tab: (body + 8.0).max(TAB_HEIGHT),
            small: (body + 6.0).max(SMALL_HEIGHT),
            group_title: (small + 5.0).max(GROUP_TITLE_HEIGHT),
        }
    }

    /// The buttons of a group.
    fn body(self) -> f32 {
        self.small * 3.0 + 4.0
    }
}

fn body_font(ui: &Ui) -> FontId {
    TextStyle::Body.resolve(ui.style())
}

/// What the user changed at the ribbon.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RibbonState {
    /// The id of the selected tab; an unknown id falls back to the first tab.
    pub active_tab: String,
    /// Only the tab bar is shown.
    pub minimized: bool,
}

/// The colors of the ribbon.
#[derive(Clone, Copy, Debug)]
pub struct RibbonColors {
    pub tab_bar: Color32,
    pub body: Color32,
    pub hover: Color32,
    pub checked: Color32,
    pub accent: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub border: Color32,
    /// The darkest point of the shadow the ribbon casts on the workspace below it.
    pub shadow: Color32,
    /// The color of the strip between the ribbon and the panels below it.
    pub backdrop: Color32,
}

/// Looks up the texture of the icon of a command.
pub type IconLookup<'a> = &'a mut dyn FnMut(&str) -> Option<TextureId>;

/// Draws the ribbon as a top panel.
pub struct RibbonBar<'a> {
    pub ribbon: &'a Ribbon,
    pub colors: RibbonColors,
}

impl RibbonBar<'_> {
    /// Draws the panel. A click on a button queues its command.
    pub fn show_panel(
        &self,
        ui: &mut Ui,
        state: &mut RibbonState,
        cmds: &mut Commands<'_>,
        icons: IconLookup<'_>,
    ) {
        if self.ribbon.tabs.is_empty() {
            return;
        }
        if !self.ribbon.tabs.iter().any(|t| t.id == state.active_tab) {
            state.active_tab = self.ribbon.tabs[0].id.to_owned();
        }
        let frame = Frame::new().fill(self.colors.tab_bar);
        let panel = egui::Panel::top("kit_ribbon")
            .frame(frame)
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                self.tab_bar(ui, state);
                if state.minimized {
                    return;
                }
                let Some(tab) = self.ribbon.tabs.iter().find(|t| t.id == state.active_tab) else {
                    return;
                };
                self.body(ui, tab, cmds, icons);
            });
        // The panels below must not stick to the ribbon.
        let gap = egui::Panel::top("kit_ribbon_gap")
            .exact_size(GAP)
            .show_separator_line(false)
            .frame(Frame::new().fill(self.colors.backdrop))
            .show(ui, |_| {});
        let whole = panel.response.rect.union(gap.response.rect);
        self.shadow(
            ui,
            Rect::from_min_max(
                panel.response.rect.min,
                pos2(whole.max.x, panel.response.rect.max.y),
            ),
        );
    }

    /// A soft shadow under the panel. It is painted on a layer above the panels, because the
    /// workspace below is drawn after the ribbon and would cover it.
    fn shadow(&self, ui: &Ui, panel: Rect) {
        let rect = Rect::from_min_size(panel.left_bottom(), vec2(panel.width(), SHADOW_HEIGHT));
        let layer = egui::LayerId::new(egui::Order::Middle, Id::new("kit_ribbon_shadow"));
        // Three steps fall off quickly at first and then slowly, which looks softer than a ramp.
        let steps = [(0.0, 1.0), (0.3, 0.4), (1.0, 0.0)];
        let mut mesh = egui::Mesh::default();
        for (at, strength) in steps {
            let y = rect.min.y + rect.height() * at;
            let color = self.colors.shadow.gamma_multiply(strength);
            mesh.colored_vertex(pos2(rect.min.x, y), color);
            mesh.colored_vertex(pos2(rect.max.x, y), color);
        }
        for row in 0..2u32 {
            let i = row * 2;
            mesh.add_triangle(i, i + 1, i + 3);
            mesh.add_triangle(i, i + 3, i + 2);
        }
        ui.ctx().layer_painter(layer).add(egui::Shape::mesh(mesh));
    }

    fn tab_bar(&self, ui: &mut Ui, state: &mut RibbonState) {
        let language = language();
        let mut toggle_minimized = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for tab in &self.ribbon.tabs {
                let selected = tab.id == state.active_tab && !state.minimized;
                let galley = ui.painter().layout_no_wrap(
                    tab.title_in(language),
                    body_font(ui),
                    self.colors.text,
                );
                let height = Heights::of(ui).tab;
                let (rect, response) =
                    ui.allocate_exact_size(vec2(galley.size().x + 24.0, height), Sense::click());
                if selected {
                    ui.painter().rect_filled(rect, 0.0, self.colors.body);
                    ui.painter().hline(
                        rect.x_range(),
                        rect.min.y + 1.0,
                        Stroke::new(2.0, self.colors.accent),
                    );
                } else if response.hovered() {
                    ui.painter().rect_filled(rect, 0.0, self.colors.hover);
                }
                let color = if selected {
                    self.colors.text
                } else {
                    self.colors.text_weak
                };
                ui.painter().galley(
                    pos2(rect.min.x + 12.0, rect.center().y - galley.size().y / 2.0),
                    galley,
                    color,
                );
                if response.double_clicked() {
                    toggle_minimized = true;
                } else if response.clicked() {
                    state.active_tab = tab.id.to_owned();
                    state.minimized = false;
                }
            }
        });
        if toggle_minimized {
            state.minimized = !state.minimized;
        }
    }

    fn body(&self, ui: &mut Ui, tab: &Tab, cmds: &mut Commands<'_>, icons: IconLookup<'_>) {
        // The frame gives the groups room above and below; it is the ribbon's own surface.
        let frame = Frame::new()
            .fill(self.colors.body)
            .inner_margin(egui::Margin {
                left: 6,
                right: 6,
                top: 6,
                bottom: 8,
            });
        let shown = frame.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::horizontal()
                .id_salt("kit_ribbon_scroll")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        for group in &tab.groups {
                            self.group(ui, tab, group, cmds, icons);
                        }
                    });
                });
        });
        // A line at both edges sets the surface off from the tab strip and the workspace.
        let area = shown.response.rect;
        let stroke = Stroke::new(1.0, self.colors.border);
        ui.painter().hline(area.x_range(), area.min.y + 0.5, stroke);
        ui.painter().hline(area.x_range(), area.max.y - 0.5, stroke);
    }

    fn group(
        &self,
        ui: &mut Ui,
        tab: &Tab,
        group: &Group,
        cmds: &mut Commands<'_>,
        icons: IconLookup<'_>,
    ) {
        let colors = self.colors;
        let columns = group.columns();
        let title = tab.group_title_in(group, language());
        let title_galley = ui.painter().layout_no_wrap(
            title,
            TextStyle::Small.resolve(ui.style()),
            colors.text_weak,
        );
        let heights = Heights::of(ui);

        let widths: Vec<f32> = columns
            .iter()
            .map(|c| match c {
                Column::Big(id) => big_width(ui, cmds, id),
                Column::Stack(ids) => ids
                    .iter()
                    .map(|id| small_width(ui, cmds, id))
                    .fold(0.0, f32::max),
                Column::Separator => 9.0,
            })
            .collect();
        let content = widths.iter().sum::<f32>() + GROUP_PADDING * 2.0;
        let width = content.max(title_galley.size().x + GROUP_PADDING * 2.0);
        let (rect, _) = ui.allocate_exact_size(
            vec2(width, heights.body() + heights.group_title),
            Sense::hover(),
        );

        let mut x = rect.min.x + GROUP_PADDING + (width - content) / 2.0;
        let top = rect.min.y + 2.0;
        for (column, w) in columns.iter().zip(&widths) {
            match column {
                Column::Big(id) => {
                    let r = Rect::from_min_size(pos2(x, top), vec2(*w, heights.body()));
                    self.button(ui, cmds, icons, tab, group, id, r, true);
                }
                Column::Stack(ids) => {
                    for (i, id) in ids.iter().enumerate() {
                        let r = Rect::from_min_size(
                            pos2(x, top + i as f32 * heights.small),
                            vec2(*w, heights.small),
                        );
                        self.button(ui, cmds, icons, tab, group, id, r, false);
                    }
                }
                Column::Separator => {
                    ui.painter().vline(
                        x + w / 2.0,
                        (top + 4.0)..=(top + heights.body() - 4.0),
                        Stroke::new(1.0, colors.border),
                    );
                }
            }
            x += w;
        }
        let title_pos = pos2(
            rect.center().x - title_galley.size().x / 2.0,
            rect.max.y - heights.group_title + 2.0,
        );
        ui.painter()
            .galley(title_pos, title_galley, colors.text_weak);
        ui.painter().vline(
            rect.max.x,
            (rect.min.y + 4.0)..=(rect.max.y - 4.0),
            Stroke::new(1.0, colors.border),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn button(
        &self,
        ui: &mut Ui,
        cmds: &mut Commands<'_>,
        icons: IconLookup<'_>,
        tab: &Tab,
        group: &Group,
        id: &str,
        rect: Rect,
        big: bool,
    ) {
        let Some(def) = cmds.registry.get(id) else {
            // Not a command: a drop-down for a dynamic list.
            self.dropdown(ui, cmds, icons, tab, group, id, rect);
            return;
        };
        let enabled = cmds.state.enabled(id);
        let checked = def.toggle && cmds.state.checked(id).unwrap_or(false);
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(
            rect,
            Id::new(("kit_ribbon", tab.id, group.id, id, big)),
            sense,
        );

        let colors = self.colors;
        let inner = rect.shrink(1.0);
        if checked {
            ui.painter().rect_filled(inner, 3.0, colors.checked);
        } else if enabled && response.hovered() {
            ui.painter().rect_filled(inner, 3.0, colors.hover);
        }
        let color = if enabled {
            colors.text
        } else {
            colors.text_weak
        };
        let label = def.title();
        let icon = icons(id);
        if big {
            if let Some(texture) = icon {
                let r = Rect::from_center_size(
                    pos2(rect.center().x, rect.min.y + 22.0),
                    vec2(BIG_ICON, BIG_ICON),
                );
                paint_icon(ui, texture, r, color);
            }
            ui.painter().text(
                pos2(rect.center().x, rect.max.y - 14.0),
                Align2::CENTER_CENTER,
                &label,
                body_font(ui),
                color,
            );
        } else {
            let mut x = rect.min.x + 6.0;
            if let Some(texture) = icon {
                let r = Rect::from_center_size(
                    pos2(x + SMALL_ICON / 2.0, rect.center().y),
                    vec2(SMALL_ICON, SMALL_ICON),
                );
                paint_icon(ui, texture, r, color);
                x += SMALL_ICON + 6.0;
            }
            ui.painter().text(
                pos2(x, rect.center().y),
                Align2::LEFT_CENTER,
                &label,
                body_font(ui),
                color,
            );
        }

        let tooltip = match (cmds.shortcut)(id) {
            Some(keys) => format!("{label} ({keys})"),
            None => label,
        };
        if response.on_hover_text(tooltip).clicked() && enabled {
            cmds.queue.push(id);
        }
    }
}

impl RibbonBar<'_> {
    /// A small button that opens a list of choices; its face shows the current one.
    #[allow(clippy::too_many_arguments)]
    fn dropdown(
        &self,
        ui: &mut Ui,
        cmds: &mut Commands<'_>,
        icons: IconLookup<'_>,
        tab: &Tab,
        group: &Group,
        id: &str,
        rect: Rect,
    ) {
        let entries = (cmds.dynamic)(id);
        let colors = self.colors;
        let response = ui.interact(
            rect,
            Id::new(("kit_ribbon_dropdown", tab.id, group.id, id)),
            if entries.is_empty() {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
        let inner = rect.shrink(1.0);
        if open {
            ui.painter().rect_filled(inner, 3.0, colors.checked);
        } else if response.hovered() {
            ui.painter().rect_filled(inner, 3.0, colors.hover);
        }
        let mut x = rect.min.x + 6.0;
        if let Some(texture) = icons(id) {
            let r = Rect::from_center_size(
                pos2(x + SMALL_ICON / 2.0, rect.center().y),
                vec2(SMALL_ICON, SMALL_ICON),
            );
            paint_icon(ui, texture, r, colors.text);
            x += SMALL_ICON + 6.0;
        }
        ui.painter().text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            dropdown_face(cmds, id),
            body_font(ui),
            colors.text,
        );
        // The arrow at the right edge.
        let c = pos2(rect.max.x - 10.0, rect.center().y);
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                c + vec2(-3.5, -2.0),
                c + vec2(3.5, -2.0),
                c + vec2(0.0, 2.5),
            ],
            colors.text_weak,
            Stroke::NONE,
        ));
        let current = (cmds.current)(id);
        egui::Popup::menu(&response).show(|ui| {
            for (label, command) in entries {
                let selected = current.as_deref() == Some(label.as_str());
                if ui.selectable_label(selected, &label).clicked() {
                    cmds.queue.push(command);
                    ui.close();
                }
            }
        });
    }
}

/// The text on the face of a drop-down: its title and the current choice.
fn dropdown_face(cmds: &Commands<'_>, id: &str) -> String {
    let title = kit_commands::menu::dynamic_title_in(language(), id);
    match (cmds.current)(id) {
        Some(current) => format!("{title}: {current}"),
        None => title,
    }
}

fn paint_icon(ui: &Ui, texture: TextureId, rect: Rect, color: Color32) {
    ui.painter().image(
        texture,
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        color,
    );
}

fn text_width(ui: &Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), body_font(ui), Color32::WHITE)
        .size()
        .x
}

fn title_of(cmds: &Commands<'_>, id: &str) -> String {
    cmds.registry.get(id).map(|d| d.title()).unwrap_or_default()
}

fn big_width(ui: &Ui, cmds: &Commands<'_>, id: &str) -> f32 {
    (text_width(ui, &title_of(cmds, id)) + 16.0).max(52.0)
}

fn small_width(ui: &Ui, cmds: &Commands<'_>, id: &str) -> f32 {
    if cmds.registry.contains(id) {
        text_width(ui, &title_of(cmds, id)) + SMALL_ICON + 6.0 + 16.0
    } else {
        // A drop-down has an arrow after its text.
        text_width(ui, &dropdown_face(cmds, id)) + SMALL_ICON + 6.0 + 30.0
    }
}
