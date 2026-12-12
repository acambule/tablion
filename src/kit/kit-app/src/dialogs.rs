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
            Dialog::About => t("command.app.about"),
            Dialog::Unsaved(_) => return,
        };
        let mut changes = Vec::new();
        let mut close = false;
        let room = ctx.content_rect().size() - egui::vec2(40.0, 40.0);
        let size = SIZE.min(room);
        let response = egui::Modal::new(egui::Id::new("kit_dialog")).show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            ui.heading(title.trim_end_matches('…'));
            ui.separator();
            let body = (size.y - 90.0).max(80.0);
            match &mut dialog {
                Dialog::Settings { category, drafts } => {
                    self.settings_body(ui, body, category, drafts, &mut changes)
                }
                Dialog::Shortcuts => self.shortcuts_body(ui, body),
                Dialog::About => {
                    ui.label(egui::RichText::new(self.identity.name).size(24.0).strong());
                    ui.label(tf("welcome.version", &[("version", self.identity.version)]));
                    ui.add_space(12.0);
                    ui.label(t("about.thirdParty"));
                    ui.label(t("about.icons"));
                    ui.label(t("about.fonts"));
                    ui.add_space(12.0);
                    let mut cx = Context {
                        queue: &mut self.queue,
                        message: &mut self.message,
                        user: &self.user,
                        requests: &mut self.requests,
                        folder: self.folder.as_deref(),
                    };
                    self.app.about_ui(ui, &mut cx);
                }
                Dialog::Unsaved(_) => {}
            }
            ui.separator();
            close = ui.button(t("common.close")).clicked();
        });
        for (key, value) in changes {
            self.set_setting(key, value);
        }
        if !close && !response.should_close() {
            self.dialog = Some(dialog);
        }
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
