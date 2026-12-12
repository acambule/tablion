//! The dialogs every application has: settings, keyboard shortcuts and "about".

use eframe::egui;
use kit_i18n::{language, lookup, t, tf};
use kit_settings::{Kind, SettingDef, resolve_value, schema};
use serde_json::Value;

use crate::fonts;
use crate::frame::KitApp;
use crate::unsaved::Question;
use crate::{Application, Context};

const SIZE: egui::Vec2 = egui::vec2(760.0, 460.0);
/// The "about" dialog of an application with its own content may be taller.
const ABOUT_HEIGHT: f32 = 640.0;
/// The space between the edge of a dialog and its content.
const PADDING: i8 = 16;

/// A button of a dialog or a form: at least 80 by 32, with a border and rounded corners, the
/// label in the middle. Menus, lists and tool bars keep the plain button of egui.
pub fn push_button<'a>(label: impl Into<egui::WidgetText>) -> egui::Button<'a> {
    let label: egui::WidgetText = label.into();
    // A gray that shows on light and on dark surfaces.
    let border = egui::Stroke::new(1.0, egui::Color32::from_gray(128).gamma_multiply(0.55));
    egui::Button::new((egui::Atom::grow(), label, egui::Atom::grow()))
        .min_size(egui::vec2(80.0, 32.0))
        .stroke(border)
        .corner_radius(5)
}

/// The height of the row with icon, title and close button.
const HEADER_HEIGHT: f32 = 24.0;

fn icon_id() -> egui::Id {
    egui::Id::new("kit_dialog_icon")
}

/// The picture at the left of the title of every dialog, usually the icon of the application.
pub fn set_dialog_icon(ctx: &egui::Context, icon: egui::TextureHandle) {
    ctx.data_mut(|data| data.insert_temp(icon_id(), icon));
}

/// The first row of a dialog: icon at the left, title in the middle, close button at the
/// right, and a line below. `true` if the close button was clicked. The width of the dialog
/// has to be set before.
pub fn dialog_header(ui: &mut egui::Ui, title: &str) -> bool {
    let size = egui::vec2(ui.available_width(), HEADER_HEIGHT);
    let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let square = egui::vec2(HEADER_HEIGHT, HEADER_HEIGHT);
    let icon: Option<egui::TextureHandle> = ui.ctx().data(|data| data.get_temp(icon_id()));
    if let Some(icon) = icon {
        let place = egui::Rect::from_min_size(row.min, square);
        egui::Image::new((icon.id(), square)).paint_at(ui, place);
    }
    let text = egui::RichText::new(title).heading();
    let middle = row.shrink2(egui::vec2(HEADER_HEIGHT + 8.0, 0.0));
    ui.put(middle, egui::Label::new(text).truncate());

    let place = egui::Rect::from_min_size(egui::pos2(row.max.x - square.x, row.min.y), square);
    let close = ui.interact(place, ui.id().with("close"), egui::Sense::click());
    close.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, t("common.close"))
    });
    let visuals = ui.style().interact(&close);
    if close.hovered() || close.has_focus() {
        ui.painter().rect_filled(place, 4.0, visuals.weak_bg_fill);
    }
    let cross = place.shrink(7.0);
    let stroke = egui::Stroke::new(1.5, visuals.fg_stroke.color);
    ui.painter()
        .line_segment([cross.left_top(), cross.right_bottom()], stroke);
    ui.painter()
        .line_segment([cross.right_top(), cross.left_bottom()], stroke);
    ui.separator();
    close.clicked()
}

/// The last part of a dialog: a line, then the buttons with the same space on every side as
/// the dialog has around its content. The buttons stand at the right; `add` adds them from
/// right to left, so the one for leaving the dialog comes first.
pub fn action_bar<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let gap = f32::from(PADDING);
    let spacing = ui.spacing().item_spacing.y;
    ui.add_space((gap / 2.0 - spacing).max(0.0));
    let size = egui::vec2(ui.available_width(), 1.0);
    let (line, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().hline(line.x_range(), line.center().y, stroke);
    ui.add_space((gap - spacing).max(0.0));
    let size = egui::vec2(ui.available_width(), 32.0);
    let layout = egui::Layout::right_to_left(egui::Align::Min).with_main_wrap(true);
    ui.allocate_ui_with_layout(size, layout, add).inner
}

/// A dialog in the middle of the window, with the inner padding every dialog has.
pub fn modal(ctx: &egui::Context, id: &'static str) -> egui::Modal {
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(PADDING);
    egui::Modal::new(egui::Id::new(id)).frame(frame)
}

/// The settings the font of the desktop overrides.
const SYSTEM_FONT_SETTINGS: [&str; 6] = [
    "workbench.fontFamily",
    "workbench.monospaceFontFamily",
    "workbench.fontSize",
    "workbench.smallFontSize",
    "workbench.headingFontSize",
    "workbench.monospaceFontSize",
];

#[derive(Debug)]
pub(crate) enum Dialog {
    Settings {
        category: Option<&'static str>,
        /// Texts being typed, by setting key; written when the field loses the focus.
        drafts: std::collections::HashMap<&'static str, String>,
    },
    Shortcuts,
    About,
    Unsaved(Question),
}

impl Dialog {
    pub fn settings() -> Self {
        Dialog::Settings {
            category: None,
            drafts: Default::default(),
        }
    }
}

/// The text of `key` in the current language, else `fallback`.
fn text_or(key: &str, fallback: &str) -> String {
    lookup(language(), key).unwrap_or(fallback).to_owned()
}

impl<A: Application> KitApp<A> {
    pub(crate) fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        if let Dialog::Unsaved(question) = dialog {
            self.unsaved_dialog(question, ctx);
            return;
        }
        let title = match &dialog {
            Dialog::Settings { .. } => t("command.app.settings"),
            Dialog::Shortcuts => t("command.app.showShortcuts"),
            Dialog::About => t("about.title"),
            Dialog::Unsaved(_) => return,
        };
        let mut changes = Vec::new();
        let mut close = false;
        let about = matches!(dialog, Dialog::About);
        let inset = 40.0 + 2.0 * f32::from(PADDING);
        let room = ctx.content_rect().size() - egui::vec2(inset, inset);
        let mut size = SIZE.min(room);
        if about {
            size.y = ABOUT_HEIGHT.min(room.y);
        }
        let response = modal(ctx, "kit_dialog").show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            close = dialog_header(ui, title.trim_end_matches('…'));
            let body = (size.y - 112.0).max(80.0);
            match &mut dialog {
                Dialog::Settings { category, drafts } => {
                    self.settings_body(ui, body, category, drafts, &mut changes)
                }
                Dialog::Shortcuts => self.shortcuts_body(ui, body),
                Dialog::About => {
                    egui::ScrollArea::vertical()
                        .max_height(body)
                        .auto_shrink([false, true])
                        .show(ui, |ui| self.about_body(ui));
                }
                Dialog::Unsaved(_) => {}
            }
            action_bar(ui, |ui| {
                close |= ui.add(push_button(t("common.close"))).clicked();
                if about {
                    self.about_actions(ui);
                }
            });
        });
        for (key, value) in changes {
            self.set_setting(key, value);
        }
        if !close && !response.should_close() {
            self.dialog = Some(dialog);
        }
    }

    fn about_actions(&mut self, ui: &mut egui::Ui) {
        let mut cx = Context {
            queue: &mut self.queue,
            message: &mut self.message,
            user: &self.user,
            requests: &mut self.requests,
            folder: self.folder.as_deref(),
        };
        self.app.about_actions(ui, &mut cx);
    }

    /// What the application draws, or else name, version and the notes of the kit.
    fn about_body(&mut self, ui: &mut egui::Ui) {
        let mut cx = Context {
            queue: &mut self.queue,
            message: &mut self.message,
            user: &self.user,
            requests: &mut self.requests,
            folder: self.folder.as_deref(),
        };
        if self.app.about_dialog(ui, &mut cx) {
            return;
        }
        ui.label(egui::RichText::new(self.identity.name).size(24.0).strong());
        ui.label(tf("welcome.version", &[("version", self.identity.version)]));
        ui.add_space(12.0);
        ui.label(t("about.thirdParty"));
        ui.label(t("about.icons"));
        ui.label(t("about.fonts"));
        ui.add_space(12.0);
        self.app.about_ui(ui, &mut cx);
    }

    fn settings_body(
        &mut self,
        ui: &mut egui::Ui,
        height: f32,
        category: &mut Option<&'static str>,
        drafts: &mut std::collections::HashMap<&'static str, String>,
        changes: &mut Vec<(&'static str, Value)>,
    ) {
        let all = schema();
        let mut categories: Vec<&'static str> = Vec::new();
        for def in &all {
            if !categories.contains(&def.category) {
                categories.push(def.category);
            }
        }
        let pages = self.app.settings_pages();
        categories.extend(pages.iter().copied());
        let Some(current) = category.or_else(|| categories.first().copied()) else {
            return;
        };
        ui.horizontal_top(|ui| {
            ui.allocate_ui(egui::vec2(170.0, height), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(170.0);
                    for name in &categories {
                        let label = text_or(&format!("settings.category.{name}"), name);
                        if ui.selectable_label(*name == current, label).clicked() {
                            *category = Some(name);
                        }
                    }
                });
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt(current)
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        if pages.contains(&current) {
                            let mut cx = Context {
                                queue: &mut self.queue,
                                message: &mut self.message,
                                user: &self.user,
                                requests: &mut self.requests,
                                folder: self.folder.as_deref(),
                            };
                            self.app.settings_page_ui(current, ui, &mut cx);
                            return;
                        }
                        for def in all.iter().filter(|d| d.category == current) {
                            self.setting_row(ui, def, drafts, changes);
                            ui.add_space(10.0);
                        }
                    });
                });
        });
    }

    fn setting_row(
        &self,
        ui: &mut egui::Ui,
        def: &'static SettingDef,
        drafts: &mut std::collections::HashMap<&'static str, String>,
        changes: &mut Vec<(&'static str, Value)>,
    ) {
        let key = def.key;
        let mut value = resolve_value(&[&self.user], key);
        // With the font of the desktop the other font settings show what it uses and are locked.
        let locked = SYSTEM_FONT_SETTINGS.contains(&key)
            && resolve_value(&[&self.user], "workbench.systemFont")
                .as_bool()
                .unwrap_or(true);
        if locked {
            let sizes = fonts::choose(&self.user, &self.fonts.system()).sizes;
            value = match key {
                "workbench.fontSize" => sizes.body.into(),
                "workbench.smallFontSize" => sizes.small.into(),
                "workbench.headingFontSize" => sizes.heading.into(),
                "workbench.monospaceFontSize" => sizes.monospace.into(),
                _ => "".into(),
            };
        }
        ui.label(egui::RichText::new(text_or(&format!("setting.{key}"), def.title)).strong());
        let description = text_or(&format!("setting.{key}.description"), def.description);
        ui.add(egui::Label::new(egui::RichText::new(description).weak()).wrap());
        ui.add_enabled_ui(!locked, |ui| {
            self.setting_control(ui, def, value, drafts, changes);
        });
    }

    fn setting_control(
        &self,
        ui: &mut egui::Ui,
        def: &'static SettingDef,
        value: Value,
        drafts: &mut std::collections::HashMap<&'static str, String>,
        changes: &mut Vec<(&'static str, Value)>,
    ) {
        let key = def.key;
        if let "workbench.fontFamily" | "workbench.monospaceFontFamily" = key {
            self.font_picker(ui, key, value.as_str().unwrap_or_default(), changes);
            return;
        }
        // The color theme is free text in the file, but the themes that exist are known.
        let options: Option<Vec<&str>> = match &def.kind {
            _ if key == "workbench.colorTheme" => Some(self.themes.names()),
            Kind::Choice(options) => Some(options.to_vec()),
            _ => None,
        };
        if let Some(options) = options {
            let selected = value.as_str().unwrap_or_default().to_owned();
            egui::ComboBox::from_id_salt(key)
                .width(220.0)
                .selected_text(&selected)
                .show_ui(ui, |ui| {
                    for option in options {
                        if ui.selectable_label(option == selected, option).clicked() {
                            changes.push((key, option.into()));
                        }
                    }
                });
            return;
        }
        match &def.kind {
            Kind::Bool => {
                let mut on = value.as_bool().unwrap_or(false);
                if ui.checkbox(&mut on, t("common.enabled")).changed() {
                    changes.push((key, on.into()));
                }
            }
            Kind::Int { min, max } => {
                let mut n = value.as_i64().unwrap_or(*min);
                if ui
                    .add(egui::DragValue::new(&mut n).range(*min..=*max))
                    .changed()
                {
                    changes.push((key, n.into()));
                }
            }
            Kind::Float { min, max } => {
                let mut n = value.as_f64().unwrap_or(*min);
                if ui
                    .add(
                        egui::DragValue::new(&mut n)
                            .range(*min..=*max)
                            .speed(0.1)
                            .max_decimals(1),
                    )
                    .changed()
                {
                    changes.push((key, ((n * 10.0).round() / 10.0).into()));
                }
            }
            Kind::Text | Kind::Path | Kind::Choice(_) => {
                let stored = value.as_str().unwrap_or_default();
                let draft = drafts.entry(key).or_insert_with(|| stored.to_owned());
                let field = ui.add(egui::TextEdit::singleline(draft).desired_width(320.0));
                if field.lost_focus() && draft != stored {
                    changes.push((key, draft.clone().into()));
                }
            }
        }
    }

    /// The list of installed fonts; the first entry is the one of the desktop (stored as "").
    fn font_picker(
        &self,
        ui: &mut egui::Ui,
        key: &'static str,
        current: &str,
        changes: &mut Vec<(&'static str, Value)>,
    ) {
        let monospace = key == "workbench.monospaceFontFamily";
        let system = self.fonts.system();
        let desktop = if monospace {
            system.mono_family
        } else {
            system.family
        };
        let desktop = desktop.map_or_else(
            || t("settings.font.default").to_owned(),
            |name| tf("settings.font.system", &[("name", &name)]),
        );
        let selected = if current.is_empty() {
            desktop.as_str()
        } else {
            current
        };
        egui::ComboBox::from_id_salt(key)
            .width(320.0)
            .selected_text(selected)
            .show_ui(ui, |ui| {
                if ui.selectable_label(current.is_empty(), &desktop).clicked() {
                    changes.push((key, "".into()));
                }
                for family in self.fonts.installed(monospace) {
                    if ui.selectable_label(family == current, &family).clicked() {
                        changes.push((key, family.into()));
                    }
                }
            });
    }

    fn shortcuts_body(&self, ui: &mut egui::Ui, height: f32) {
        egui::ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("kit_shortcuts")
                    .striped(true)
                    .num_columns(2)
                    .min_col_width(300.0)
                    .show(ui, |ui| {
                        for def in self.registry.all() {
                            let keys: Vec<String> = self
                                .keymap
                                .bindings_for(def.id)
                                .map(|b| b.keys().text())
                                .collect();
                            if keys.is_empty() {
                                continue;
                            }
                            ui.label(def.title());
                            ui.label(keys.join(", "));
                            ui.end_row();
                        }
                    });
            });
    }
}
