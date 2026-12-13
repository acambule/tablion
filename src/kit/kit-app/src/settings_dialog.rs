//! The dialog of the settings: a search field and the groups at the left, the settings of the
//! chosen group at the right, and "OK", "Apply" and "Cancel" below. What is changed is only
//! collected until it is applied.

use std::collections::{BTreeMap, HashSet};

use crate::Navigation;
use eframe::egui;
use kit_i18n::{language, lookup, t, tf};
use kit_settings::{Kind, SettingDef, resolve_value, schema};
use serde_json::Value;

use crate::fonts;
use crate::frame::KitApp;
use crate::modal::{action_bar, dialog_header, modal, push_button_with_icon};
use crate::{Application, Context};

/// The size of the dialog until the user gives it another one, and the smallest one.
const SIZE: egui::Vec2 = egui::vec2(980.0, 640.0);
const MIN_SIZE: egui::Vec2 = egui::vec2(820.0, 420.0);
const LIST_WIDTH: f32 = 240.0;
const LABEL_WIDTH: f32 = 230.0;
const ROW_HEIGHT: f32 = 26.0;
/// The icon of a group the application did not describe.
const ANY_ICON: &str = "activity.settings";

/// The settings the font of the desktop overrides.
const SYSTEM_FONT_SETTINGS: [&str; 6] = [
    "workbench.fontFamily",
    "workbench.monospaceFontFamily",
    "workbench.fontSize",
    "workbench.smallFontSize",
    "workbench.headingFontSize",
    "workbench.monospaceFontSize",
];

/// A group at the left of the dialog. Its title is the text of `settings.group.<id>`.
#[derive(Clone, Copy, Debug)]
pub struct SettingsGroup {
    pub id: &'static str,
    /// Logical icon name (see `kit-icons`).
    pub icon: &'static str,
    /// With more than one, the group shows tabs.
    pub tabs: &'static [SettingsTab],
}

/// A tab of a group. Its title is the text of `settings.tab.<id>`.
#[derive(Clone, Copy, Debug)]
pub struct SettingsTab {
    pub id: &'static str,
    /// In this order: the key of a setting, the category of settings (all of them that are
    /// not named by key anywhere), or a page of the application.
    pub items: &'static [&'static str],
    /// The tab is named also when it is the only one of its group.
    pub titled: bool,
}

/// The state of the dialog between frames.
#[derive(Debug, Default)]
pub(crate) struct SettingsState {
    pub(crate) group: Option<&'static str>,
    tab: Option<&'static str>,
    search: String,
    /// What was changed and is not applied yet.
    pub(crate) pending: BTreeMap<&'static str, Value>,
    /// The description at the bottom: of the setting used last.
    help: Option<String>,
}

/// What the user clicked in the action bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsAnswer {
    Ok,
    Apply,
    Cancel,
}

/// A group as it is shown.
#[derive(Debug)]
pub(crate) struct Group {
    pub(crate) id: &'static str,
    pub(crate) title: String,
    icon: &'static str,
    pub(crate) tabs: Vec<Tab>,
}

#[derive(Debug)]
pub(crate) struct Tab {
    id: &'static str,
    title: String,
    titled: bool,
    pub(crate) items: Vec<Item>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Item {
    Setting(&'static SettingDef),
    Page(&'static str),
}

impl Item {
    #[cfg(test)]
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Item::Setting(def) => def.key,
            Item::Page(name) => name,
        }
    }
}

/// The text of `key` in the current language, else `fallback`.
fn text_or(key: &str, fallback: &str) -> String {
    lookup(language(), key).unwrap_or(fallback).to_owned()
}

fn category_title(name: &str) -> String {
    text_or(&format!("settings.category.{name}"), name)
}

fn setting_title(def: &SettingDef) -> String {
    text_or(&format!("setting.{}", def.key), def.title)
}

fn setting_description(def: &SettingDef) -> String {
    text_or(&format!("setting.{}.description", def.key), def.description)
}

/// The text of one of the values a setting can have.
fn choice_title(key: &str, value: &str) -> String {
    text_or(&format!("choice.{key}.{value}"), value)
}

/// The groups as the application wants them. A category or page it did not name gets a group
/// of its own after them, so that nothing is left out.
pub(crate) fn arrange(
    groups: &[SettingsGroup],
    all: &[&'static SettingDef],
    pages: &[&'static str],
) -> Vec<Group> {
    let named: HashSet<&str> = groups
        .iter()
        .flat_map(|g| g.tabs)
        .flat_map(|t| t.items.iter().copied())
        .collect();
    let mut placed: HashSet<&str> = HashSet::new();
    let mut out: Vec<Group> = Vec::new();
    for group in groups {
        let mut tabs = Vec::new();
        for tab in group.tabs {
            let mut items = Vec::new();
            for name in tab.items {
                if let Some(def) = all.iter().find(|d| d.key == *name) {
                    if placed.insert(def.key) {
                        items.push(Item::Setting(def));
                    }
                } else if let Some(page) = pages.iter().find(|p| *p == name) {
                    if placed.insert(page) {
                        items.push(Item::Page(page));
                    }
                } else {
                    for def in all.iter().filter(|d| d.category == *name) {
                        if !named.contains(def.key) && placed.insert(def.key) {
                            items.push(Item::Setting(def));
                        }
                    }
                }
            }
            if !items.is_empty() {
                tabs.push(Tab {
                    id: tab.id,
                    title: text_or(&format!("settings.tab.{}", tab.id), tab.id),
                    titled: tab.titled,
                    items,
                });
            }
        }
        if !tabs.is_empty() {
            out.push(Group {
                id: group.id,
                title: text_or(&format!("settings.group.{}", group.id), group.id),
                icon: group.icon,
                tabs,
            });
        }
    }
    let mut own = |id: &'static str, items: Vec<Item>| {
        out.push(Group {
            id,
            title: category_title(id),
            icon: ANY_ICON,
            tabs: vec![Tab {
                id,
                title: category_title(id),
                titled: false,
                items,
            }],
        });
    };
    let mut categories: Vec<&'static str> = Vec::new();
    for def in all {
        if !placed.contains(def.key) && !categories.contains(&def.category) {
            categories.push(def.category);
        }
    }
    for category in categories {
        let items = all
            .iter()
            .filter(|d| d.category == category && !placed.contains(d.key))
            .map(|d| Item::Setting(d))
            .collect();
        own(category, items);
    }
    for page in pages.iter().filter(|p| !placed.contains(**p)) {
        own(page, vec![Item::Page(page)]);
    }
    out
}

/// Leaves what the query is found in. A match of the title of a group or tab keeps all of it.
/// `page_texts` are the catalog keys of the texts on a page of the application.
pub(crate) fn search(
    groups: Vec<Group>,
    query: &str,
    page_texts: impl Fn(&str) -> &'static [&'static str],
) -> Vec<Group> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return groups;
    }
    let found = |text: &str| text.to_lowercase().contains(&query);
    let item_found = |item: &Item| match item {
        Item::Setting(def) => {
            found(&setting_title(def))
                || found(&setting_description(def))
                || matches!(&def.kind, Kind::Choice(options)
                    if options.iter().any(|o| found(&choice_title(def.key, o))))
        }
        Item::Page(page) => {
            found(&category_title(page))
                || page_texts(page)
                    .iter()
                    .any(|key| lookup(language(), key).is_some_and(found))
        }
    };
    groups
        .into_iter()
        .filter_map(|mut group| {
            if !found(&group.title) {
                for tab in &mut group.tabs {
                    if !found(&tab.title) {
                        tab.items.retain(item_found);
                    }
                }
                group.tabs.retain(|tab| !tab.items.is_empty());
            }
            (!group.tabs.is_empty()).then_some(group)
        })
        .collect()
}

impl<A: Application> KitApp<A> {
    /// Draws the dialog; `true` while it stays open.
    pub(crate) fn settings_dialog(
        &mut self,
        ctx: &egui::Context,
        state: &mut SettingsState,
    ) -> bool {
        let mut answer = None;
        let wanted = self.settings_size.unwrap_or(SIZE);
        let dialog = modal(ctx, "kit_settings").resizable(wanted, MIN_SIZE);
        let response = dialog.show(ctx, |ui| {
            let size = ui.max_rect().size();
            if dialog_header(ui, t("command.app.settings").trim_end_matches('…')) {
                answer = Some(SettingsAnswer::Cancel);
            }
            let height = (size.y - 112.0).max(160.0);
            self.settings_content(ui, height, state);
            let dirty = !state.pending.is_empty() || self.app.settings_dirty();
            let icons = &mut self.icons;
            let mut icon = |ui: &egui::Ui, name| icons.texture(ui.ctx(), name, 16.0);
            action_bar(ui, |ui| {
                // From right to left.
                let cross = icon(ui, "dialog.cancel");
                let check = icon(ui, "path.accept");
                let color = ui.visuals().text_color();
                let cancel = push_button_with_icon(cross, color, t("settings.cancel"));
                if ui.add(cancel).clicked() {
                    answer = Some(SettingsAnswer::Cancel);
                }
                let apply = push_button_with_icon(check, color, t("settings.apply"));
                if ui.add_enabled(dirty, apply).clicked() {
                    answer = Some(SettingsAnswer::Apply);
                }
                // The button Enter would stand for, so it stands out.
                let selection = ui.visuals().selection;
                let ok = push_button_with_icon(check, color, t("settings.ok"))
                    .primary(selection.bg_fill);
                if ui.add(ok).clicked() {
                    answer = Some(SettingsAnswer::Ok);
                }
            });
        });
        if let Some(size) = response.resized {
            self.settings_size = Some(size);
        }
        if response.should_close() {
            answer = answer.or(Some(SettingsAnswer::Cancel));
        }
        match answer {
            Some(answer) => self.answer_settings(answer, state),
            None => true,
        }
    }

    /// Carries out a button of the action bar; `true` if the dialog stays open.
    pub(crate) fn answer_settings(
        &mut self,
        answer: SettingsAnswer,
        state: &mut SettingsState,
    ) -> bool {
        if answer != SettingsAnswer::Cancel {
            for (key, value) in std::mem::take(&mut state.pending) {
                self.set_setting(key, value);
            }
            let mut cx = Context {
                queue: &mut self.queue,
                message: &mut self.message,
                user: &self.user,
                requests: &mut self.requests,
                folder: self.folder.as_deref(),
                keymap: self.keymap,
                registry: &self.registry,
                burger: &self.burger,
            };
            self.app.settings_apply(&mut cx);
        }
        let stays = answer == SettingsAnswer::Apply;
        if !stays {
            self.app.settings_closed();
        }
        stays
    }

    fn settings_content(&mut self, ui: &mut egui::Ui, height: f32, state: &mut SettingsState) {
        let mut all = schema();
        if self.app.navigation() == Navigation::BurgerOnly {
            let bars = ["window.menuBar", "window.burgerMenu", "window.navigation"];
            all.retain(|d| !bars.contains(&d.key));
        }
        let pages = self.app.settings_pages();
        let groups = arrange(self.app.settings_groups(), &all, pages);
        let app = &self.app;
        let groups = search(groups, &state.search, |page| app.settings_page_texts(page));
        let width = ui.available_width();
        ui.horizontal_top(|ui| {
            let layout = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(egui::vec2(LIST_WIDTH, height), layout, |ui| {
                ui.set_min_size(egui::vec2(LIST_WIDTH, height));
                self.settings_list(ui, &groups, state);
            });
            ui.add_space(12.0);
            let rest = (width - LIST_WIDTH - 12.0 - 2.0 * ui.spacing().item_spacing.x).max(200.0);
            ui.allocate_ui_with_layout(egui::vec2(rest, height), layout, |ui| {
                ui.set_min_size(egui::vec2(rest, height));
                ui.set_max_width(rest);
                let chosen = groups
                    .iter()
                    .find(|g| Some(g.id) == state.group)
                    .or_else(|| groups.first());
                match chosen {
                    Some(group) => self.settings_group(ui, group, state),
                    None => {
                        ui.weak(t("settings.nothing_found"));
                    }
                }
            });
        });
    }

    /// The search field and the list of the groups.
    fn settings_list(&mut self, ui: &mut egui::Ui, groups: &[Group], state: &mut SettingsState) {
        let field = egui::TextEdit::singleline(&mut state.search)
            .hint_text(t("settings.search"))
            .margin(egui::Margin::symmetric(8, 6))
            .desired_width(f32::INFINITY);
        ui.add(field);
        ui.add_space(4.0);
        let chosen = state
            .group
            .filter(|id| groups.iter().any(|g| g.id == *id))
            .or_else(|| groups.first().map(|g| g.id));
        let frame = egui::Frame::NONE
            .fill(ui.visuals().extreme_bg_color)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(5)
            .inner_margin(3);
        let height = ui.available_height();
        frame.show(ui, |ui| {
            ui.set_min_height(height - 8.0);
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("settings.groups")
                .max_height(height - 8.0)
                .show(ui, |ui| {
                    for group in groups {
                        let selected = Some(group.id) == chosen;
                        if self.settings_list_row(ui, group, selected).clicked() {
                            state.group = Some(group.id);
                            state.tab = None;
                            state.help = None;
                        }
                    }
                });
        });
    }

    fn settings_list_row(
        &mut self,
        ui: &mut egui::Ui,
        group: &Group,
        selected: bool,
    ) -> egui::Response {
        let size = egui::vec2(ui.available_width(), ROW_HEIGHT + 2.0);
        let (row, response) = ui.allocate_exact_size(size, egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                selected,
                &group.title,
            )
        });
        let selection = ui.visuals().selection;
        let color = if selected {
            ui.painter().rect_filled(row, 4.0, selection.bg_fill);
            selection.stroke.color
        } else {
            if response.hovered() {
                let fill = ui.visuals().widgets.hovered.weak_bg_fill;
                ui.painter().rect_filled(row, 4.0, fill);
            }
            ui.visuals().text_color()
        };
        if let Some(icon) = self.icons.texture(ui.ctx(), group.icon, 16.0) {
            let center = egui::pos2(row.left() + 16.0, row.center().y);
            let place = egui::Rect::from_center_size(center, egui::vec2(16.0, 16.0));
            egui::Image::new((icon, place.size()))
                .tint(color)
                .paint_at(ui, place);
        }
        let font = egui::TextStyle::Body.resolve(ui.style());
        let at = egui::pos2(row.left() + 32.0, row.center().y);
        ui.painter()
            .text(at, egui::Align2::LEFT_CENTER, &group.title, font, color);
        response
    }

    /// The right side: title, tabs, settings and the description at the bottom.
    fn settings_group(&mut self, ui: &mut egui::Ui, group: &Group, state: &mut SettingsState) {
        ui.label(egui::RichText::new(&group.title).heading().strong());
        ui.add_space(8.0);
        let searching = !state.search.trim().is_empty();
        let chosen = group
            .tabs
            .iter()
            .find(|t| Some(t.id) == state.tab)
            .or_else(|| group.tabs.first());
        // While searching all that was found is shown, under the titles of the tabs.
        if (group.tabs.len() > 1 || group.tabs.iter().any(|t| t.titled)) && !searching {
            ui.horizontal(|ui| {
                for tab in &group.tabs {
                    let selected = chosen.is_some_and(|c| c.id == tab.id);
                    if ui.selectable_label(selected, &tab.title).clicked() {
                        state.tab = Some(tab.id);
                        state.help = None;
                    }
                }
            });
            ui.separator();
            ui.add_space(4.0);
        }
        let line = ui.text_style_height(&egui::TextStyle::Body);
        let help_height = 2.0 * line + 4.0;
        let height = (ui.available_height() - help_height - 8.0).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt((group.id, chosen.map(|t| t.id)))
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for tab in &group.tabs {
                    if !searching && chosen.is_some_and(|c| c.id != tab.id) {
                        continue;
                    }
                    if searching && group.tabs.len() > 1 {
                        ui.label(egui::RichText::new(&tab.title).strong());
                        ui.add_space(4.0);
                    }
                    for item in &tab.items {
                        match item {
                            Item::Setting(def) => self.setting_row(ui, def, state),
                            Item::Page(page) => {
                                let mut cx = Context {
                                    queue: &mut self.queue,
                                    message: &mut self.message,
                                    user: &self.user,
                                    requests: &mut self.requests,
                                    folder: self.folder.as_deref(),
                                    keymap: self.keymap,
                                    registry: &self.registry,
                                    burger: &self.burger,
                                };
                                self.app.settings_page_ui(page, ui, &mut cx);
                            }
                        }
                        ui.add_space(8.0);
                    }
                }
            });
        ui.add_space(8.0);
        if let Some(help) = &state.help {
            ui.add(egui::Label::new(help).wrap());
        }
    }

    /// The value the dialog shows: the one changed, else the one in effect.
    fn shown_value(&self, key: &str, state: &SettingsState) -> Value {
        state
            .pending
            .get(key)
            .cloned()
            .unwrap_or_else(|| resolve_value(&[&self.user], key))
    }

    /// Label at the left, control at the right.
    fn setting_row(&self, ui: &mut egui::Ui, def: &'static SettingDef, state: &mut SettingsState) {
        let key = def.key;
        let mut value = self.shown_value(key, state);
        // With the font of the desktop the other font settings show what it uses and are locked.
        let locked = SYSTEM_FONT_SETTINGS.contains(&key)
            && self
                .shown_value("workbench.systemFont", state)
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
        let mut changed = None;
        let mut focused = false;
        let row = ui.horizontal(|ui| {
            let size = egui::vec2(LABEL_WIDTH, ui.spacing().interact_size.y);
            let right = egui::Layout::right_to_left(egui::Align::Center);
            let label = ui
                .allocate_ui_with_layout(size, right, |ui| {
                    ui.set_min_width(LABEL_WIDTH);
                    ui.add(egui::Label::new(setting_title(def)).wrap())
                })
                .inner;
            ui.add_space(8.0);
            ui.add_enabled_ui(!locked, |ui| {
                let control = self.setting_control(ui, def, value, &mut changed);
                focused = control.has_focus();
                control.labelled_by(label.id);
            });
        });
        // The whole line counts, not only the label and the control.
        let line =
            egui::Rect::from_x_y_ranges(ui.max_rect().x_range(), row.response.rect.y_range());
        if focused || ui.rect_contains_pointer(line) {
            state.help = Some(setting_description(def));
        }
        if let Some(value) = changed {
            if value == resolve_value(&[&self.user], key) {
                state.pending.remove(key);
            } else {
                state.pending.insert(key, value);
            }
        }
    }

    fn setting_control(
        &self,
        ui: &mut egui::Ui,
        def: &'static SettingDef,
        value: Value,
        changed: &mut Option<Value>,
    ) -> egui::Response {
        let key = def.key;
        if let "workbench.fontFamily" | "workbench.monospaceFontFamily" = key {
            return self.font_picker(ui, key, value.as_str().unwrap_or_default(), changed);
        }
        // The color theme is free text in the file, but the themes that exist are known.
        let options: Option<Vec<&str>> = match &def.kind {
            _ if key == "workbench.colorTheme" => Some(self.themes.names()),
            Kind::Choice(options) => Some(options.to_vec()),
            _ => None,
        };
        if let Some(options) = options {
            let selected = value.as_str().unwrap_or_default().to_owned();
            return egui::ComboBox::from_id_salt(key)
                .width(260.0)
                .selected_text(choice_title(key, &selected))
                .show_ui(ui, |ui| {
                    for option in options {
                        let label = choice_title(key, option);
                        if ui.selectable_label(option == selected, label).clicked() {
                            *changed = Some(option.into());
                        }
                    }
                })
                .response;
        }
        match &def.kind {
            Kind::Bool => {
                let mut on = value.as_bool().unwrap_or(false);
                let response = ui.checkbox(&mut on, t("common.enabled"));
                if response.changed() {
                    *changed = Some(on.into());
                }
                response
            }
            Kind::Int { min, max } => {
                let mut n = value.as_i64().unwrap_or(*min);
                let response = ui.add(egui::DragValue::new(&mut n).range(*min..=*max));
                if response.changed() {
                    *changed = Some(n.into());
                }
                response
            }
            Kind::Float { min, max } => {
                let mut n = value.as_f64().unwrap_or(*min);
                let drag = egui::DragValue::new(&mut n)
                    .range(*min..=*max)
                    .speed(0.1)
                    .max_decimals(1);
                let response = ui.add(drag);
                if response.changed() {
                    *changed = Some(((n * 10.0).round() / 10.0).into());
                }
                response
            }
            Kind::Text | Kind::Path | Kind::Choice(_) => {
                let mut text = value.as_str().unwrap_or_default().to_owned();
                let width = (ui.available_width() - 8.0).max(160.0);
                let response = ui.add(egui::TextEdit::singleline(&mut text).desired_width(width));
                if response.changed() {
                    *changed = Some(text.into());
                }
                response
            }
        }
    }

    /// The list of installed fonts; the first entry is the one of the desktop (stored as "").
    fn font_picker(
        &self,
        ui: &mut egui::Ui,
        key: &'static str,
        current: &str,
        changed: &mut Option<Value>,
    ) -> egui::Response {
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
                    *changed = Some("".into());
                }
                for family in self.fonts.installed(monospace) {
                    if ui.selectable_label(family == current, &family).clicked() {
                        *changed = Some(family.into());
                    }
                }
            })
            .response
    }
}
