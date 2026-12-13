//! The dialog.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, PoisonError};
use std::thread;

use kit_app::egui::{
    self, Align, Context, CornerRadius, Key, Layout, Rect, Sense, Stroke, StrokeKind, Ui, vec2,
};
use kit_app::{action_bar, dialog_header, modal, push_button, t, tf};

use crate::color::{color_of, color_row};
use crate::source::{Entry, Listing, Query};
use crate::store::{Store, paint};

const WIDTH: f32 = 680.0;
const GRID_HEIGHT: f32 = 340.0;
/// The space around an icon in its cell.
const PADDING: f32 = 16.0;
const SIZES: std::ops::RangeInclusive<f32> = 16.0..=96.0;

/// How the dialog was left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The chosen value; empty if the button for no icon (see [`IconPicker::reset_label`])
    /// was used.
    Chosen(String),
    Cancelled,
}

/// Where the icons shown come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Theme,
    Application,
    /// The icons of the packs, see [`kit_icons`].
    Packs,
    Own,
}

/// The state of the dialog. Keep it while the dialog is open and call
/// [`show`](IconPicker::show) every frame.
pub struct IconPicker {
    value: String,
    search: String,
    tab: Tab,
    query: Query,
    /// The kind of theme icons shown; empty for all.
    category: String,
    /// The pack shown; empty for all.
    pack: String,
    /// The icons of that pack, listed when the dialog is opened and when the pack changes.
    packed: Arc<Vec<Entry>>,
    size: f32,
    reset: Option<String>,
    /// The color chosen for the icon; `None` if no color is offered.
    color: Option<String>,
    /// Only icons of packs can be chosen.
    packs_only: bool,
    browse: Option<Receiver<Option<PathBuf>>>,
    /// Bring the current value into view once it is listed.
    reveal: bool,
    opened: bool,
}

impl IconPicker {
    /// The dialog with `value` chosen (empty for none).
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        // "pack:icon" is an icon of a pack, any other name the icon of a function.
        let pack = pack_of(&value).unwrap_or_default();
        let tab = if !pack.is_empty() {
            Tab::Packs
        } else if kit_icons::svg(&value).is_some() {
            Tab::Application
        } else {
            Tab::Theme
        };
        Self {
            value,
            search: String::new(),
            tab,
            query: Query::default(),
            category: String::new(),
            pack,
            packed: Arc::default(),
            size: 24.0,
            reset: None,
            color: None,
            packs_only: false,
            browse: None,
            reveal: true,
            opened: false,
        }
    }

    /// Also shows the pictures below `<data>/icons/<folder>`, usually the name of the
    /// application.
    #[must_use]
    pub fn own_folder(mut self, folder: impl Into<String>) -> Self {
        self.query.folders.push(folder.into());
        self
    }

    /// Offers the icons of the packs only, so that the value is always `"pack:icon"`. `pack` is
    /// shown first when the value names no pack of its own (empty: all packs).
    #[must_use]
    pub fn packs_only(mut self, pack: impl Into<String>) -> Self {
        self.packs_only = true;
        self.tab = Tab::Packs;
        if self.pack.is_empty() {
            self.pack = pack.into();
        }
        self
    }

    /// Also offers a color for the icon, with `color` chosen (empty for none). Read it with
    /// [`chosen_color`](IconPicker::chosen_color) once the dialog gives [`Outcome::Chosen`].
    #[must_use]
    pub fn with_color(mut self, color: impl Into<String>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// The chosen color as `"#rrggbb"`; empty for none.
    pub fn chosen_color(&self) -> &str {
        self.color.as_deref().unwrap_or_default()
    }

    /// Adds a button that chooses no icon, with this label.
    #[must_use]
    pub fn reset_label(mut self, label: impl Into<String>) -> Self {
        self.reset = Some(label.into());
        self
    }

    #[cfg(test)]
    pub(crate) fn shows_pack(&self, pack: &str) -> bool {
        self.tab == Tab::Packs && self.pack == pack && !self.packed.is_empty()
    }

    /// Draws the dialog. `Some` once it is left.
    pub fn show(&mut self, ctx: &Context) -> Option<Outcome> {
        let shared = Store::of(ctx);
        let listing = {
            let mut store = shared.lock().unwrap_or_else(PoisonError::into_inner);
            // The files may have changed since the dialog was last open.
            if !self.opened {
                self.opened = true;
                store.forget_listing();
                self.packed = Arc::new(pack_entries(&self.pack));
            }
            store.listing(ctx, &self.query)
        };
        self.take_browsed();
        let mut outcome = None;
        let room = ctx.content_rect().size() - vec2(72.0, 72.0);
        let response = modal(ctx, "kit_iconpicker").show(ctx, |ui| {
            ui.set_width(WIDTH.min(room.x));
            if dialog_header(ui, t("iconpicker.title")) {
                outcome = Some(Outcome::Cancelled);
            }
            ui.add_space(4.0);
            self.value_row(ui, listing.as_deref());
            ui.add_space(4.0);
            if let Some(color) = &mut self.color {
                color_row(ui, color);
                ui.add_space(4.0);
            }
            let search = egui::TextEdit::singleline(&mut self.search)
                .hint_text(t("iconpicker.search"))
                .desired_width(f32::INFINITY);
            ui.add(search);
            ui.add_space(4.0);
            self.tab_row(ui, listing.as_deref());
            let taken = if self.color.is_some() { 280.0 } else { 250.0 };
            let height = GRID_HEIGHT.min(room.y - taken).max(120.0);
            if self.grid(ui, listing.as_ref(), height) {
                outcome = Some(Outcome::Chosen(self.value.clone()));
            }
            action_bar(ui, |ui| {
                // From right to left.
                if ui.add(push_button(t("common.cancel"))).clicked() {
                    outcome = Some(Outcome::Cancelled);
                }
                if ui.add(push_button(t("common.ok"))).clicked() {
                    outcome = Some(Outcome::Chosen(self.value.trim().to_owned()));
                }
                if let Some(label) = &self.reset
                    && ui.add(push_button(label.as_str())).clicked()
                {
                    outcome = Some(Outcome::Chosen(String::new()));
                }
            });
        });
        if outcome.is_none() {
            if response.should_close() {
                outcome = Some(Outcome::Cancelled);
            } else if response.is_top_modal && ctx.input(|i| i.key_pressed(Key::Enter)) {
                outcome = Some(Outcome::Chosen(self.value.trim().to_owned()));
            }
        }
        outcome
    }

    /// The chosen value: its picture, the text and the button for a file.
    fn value_row(&mut self, ui: &mut Ui, listing: Option<&Listing>) {
        ui.horizontal(|ui| {
            let (preview, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
            let color = color_of(self.chosen_color(), ui.visuals().text_color());
            paint(ui, &self.value, preview.shrink(4.0), color);
            if self.packs_only {
                // Nothing to type or to browse for: the grid is the only way.
                ui.label(&self.value);
                return;
            }
            let layout = Layout::right_to_left(Align::Center);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), layout, |ui| {
                let browse =
                    ui.add_enabled(self.browse.is_none(), push_button(t("iconpicker.browse")));
                if browse.clicked() {
                    let start = listing.and_then(|l| l.own_folder.clone());
                    self.open_file_dialog(ui.ctx(), start);
                }
                let field = egui::TextEdit::singleline(&mut self.value)
                    .hint_text(t("iconpicker.value"))
                    .desired_width(f32::INFINITY);
                ui.add(field);
            });
        });
    }

    fn open_file_dialog(&mut self, ctx: &Context, start: Option<PathBuf>) {
        let (send, receive) = mpsc::channel();
        let title = t("iconpicker.title").to_owned();
        let filter = t("iconpicker.pictures").to_owned();
        let ctx = ctx.clone();
        // The dialog blocks, so it gets a thread of its own.
        thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new()
                .set_title(title)
                .add_filter(filter, &["svg", "png"]);
            if let Some(start) = start {
                dialog = dialog.set_directory(start);
            }
            let _ = send.send(dialog.pick_file());
            ctx.request_repaint();
        });
        self.browse = Some(receive);
    }

    fn take_browsed(&mut self) {
        let Some(receive) = &self.browse else {
            return;
        };
        match receive.try_recv() {
            Ok(file) => {
                self.browse = None;
                if let Some(file) = file {
                    self.value = file.to_string_lossy().into_owned();
                }
            }
            Err(TryRecvError::Disconnected) => self.browse = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    /// The sources with the number of icons found in each, and what narrows the shown one.
    fn tab_row(&mut self, ui: &mut Ui, listing: Option<&Listing>) {
        let application = self.application();
        let needle = self.search.trim().to_lowercase();
        let count = |entries: &[Entry]| {
            entries
                .iter()
                .filter(|e| e.needle.contains(&needle))
                .count()
        };
        let counts = [
            (
                Tab::Theme,
                "iconpicker.tab.theme",
                listing.map(|l| count(&l.theme)),
            ),
            (
                Tab::Application,
                "iconpicker.tab.application",
                Some(count(&application)),
            ),
            (
                Tab::Packs,
                "iconpicker.tab.packs",
                Some(count(&self.packed)),
            ),
            (
                Tab::Own,
                "iconpicker.tab.own",
                listing.map(|l| count(&l.own)),
            ),
        ];
        ui.horizontal(|ui| {
            let offered = counts
                .into_iter()
                .filter(|(tab, _, _)| !self.packs_only || *tab == Tab::Packs);
            for (tab, key, found) in offered {
                let label = match found {
                    Some(found) => format!("{} ({found})", t(key)),
                    None => t(key).to_owned(),
                };
                if ui.selectable_label(self.tab == tab, label).clicked() {
                    self.tab = tab;
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            // One height for all controls of the row.
            ui.spacing_mut().interact_size.y = 26.0;
            if self.tab == Tab::Theme {
                self.theme_controls(ui, listing);
            }
            if self.tab == Tab::Packs {
                self.pack_controls(ui);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(tf(
                    "iconpicker.pixels",
                    &[("size", &format!("{}", self.size as u32))],
                ));
                ui.add(egui::Slider::new(&mut self.size, SIZES).show_value(false));
                ui.label(t("iconpicker.size"));
            });
        });
    }

    fn theme_controls(&mut self, ui: &mut Ui, listing: Option<&Listing>) {
        let current = t("iconpicker.theme.current");
        let shown = self.query.theme.as_deref().unwrap_or(current);
        egui::ComboBox::from_id_salt("kit_iconpicker_theme")
            .selected_text(shown)
            .width(170.0)
            .show_ui(ui, |ui| {
                let listed = listing.iter().flat_map(|l| &l.themes);
                let choices = std::iter::once(None).chain(listed.map(Some));
                for name in choices {
                    let label = name.map_or(current, String::as_str);
                    let on = self.query.theme.as_ref() == name && !self.query.all_themes;
                    // Choosing one theme ends the list of all of them.
                    if ui.selectable_label(on, label).clicked() {
                        self.query.theme = name.cloned();
                        self.query.all_themes = false;
                    }
                }
            });
        ui.checkbox(&mut self.query.all_themes, t("iconpicker.theme.all"));
        let mut categories: Vec<&str> = listing
            .iter()
            .flat_map(|l| &l.theme)
            .map(|e| e.category.as_str())
            .filter(|c| !c.is_empty())
            .collect();
        categories.sort_unstable();
        categories.dedup();
        egui::ComboBox::from_id_salt("kit_iconpicker_category")
            .selected_text(category_name(&self.category))
            .width(130.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.category, String::new(), category_name(""));
                for category in categories {
                    let name = category_name(category);
                    ui.selectable_value(&mut self.category, category.to_owned(), name);
                }
            });
    }

    fn pack_controls(&mut self, ui: &mut Ui) {
        let all = t("iconpicker.packs.all");
        let shown = if self.pack.is_empty() {
            all
        } else {
            &self.pack
        };
        let before = self.pack.clone();
        let mut pack = self.pack.clone();
        egui::ComboBox::from_id_salt("kit_iconpicker_pack")
            .selected_text(shown)
            .width(170.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut pack, String::new(), all);
                for (name, _) in kit_icons::packs() {
                    ui.selectable_value(&mut pack, name.to_owned(), name);
                }
            });
        if pack != before {
            self.packed = Arc::new(pack_entries(&pack));
            self.pack = pack;
        }
    }

    fn application(&self) -> Vec<Entry> {
        kit_icons::IconManager::new()
            .names()
            .into_iter()
            .map(|n| Entry::new(n.to_owned(), n.to_owned(), String::new()))
            .collect()
    }

    /// The icons as a grid; only the rows in view are drawn (and so loaded). `true` on a
    /// double click.
    fn grid(&mut self, ui: &mut Ui, listing: Option<&Arc<Listing>>, height: f32) -> bool {
        let application = self.application();
        let packed = Arc::clone(&self.packed);
        let entries: &[Entry] = match (self.tab, listing) {
            (Tab::Application, _) => &application,
            (Tab::Packs, _) => &packed,
            (Tab::Theme, Some(listing)) => &listing.theme,
            (Tab::Own, Some(listing)) => &listing.own,
            (_, None) => &[],
        };
        let needle = self.search.trim().to_lowercase();
        let by_category = self.tab == Tab::Theme && !self.category.is_empty();
        let mut found: Vec<&Entry> = entries
            .iter()
            .filter(|e| e.needle.contains(&needle))
            .filter(|e| !by_category || e.category == self.category)
            .collect();
        // The name itself first, then names beginning like it.
        if !needle.is_empty() {
            found.sort_by_key(|e| (e.needle != needle, !e.needle.starts_with(&needle)));
        }
        let cell = self.size + PADDING;
        let loading = listing.is_none() && matches!(self.tab, Tab::Theme | Tab::Own);
        let columns = ((ui.available_width() / cell).floor() as usize).max(1);
        let mut twice = false;
        let mut under_pointer = None;
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("kit_iconpicker_grid", self.tab as u8))
            .max_height(height)
            .auto_shrink([false, false]);
        if self.reveal
            && !loading
            && let Some(at) = found.iter().position(|e| e.value == self.value)
        {
            self.reveal = false;
            let above = (at / columns) as f32 * cell;
            area = area.vertical_scroll_offset((above - (height - cell) / 2.0).max(0.0));
        }
        if loading || found.is_empty() {
            let size = vec2(ui.available_width(), height);
            let text = if loading {
                t("iconpicker.loading")
            } else {
                t("iconpicker.nothing")
            };
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Center), |ui| {
                ui.set_min_size(size);
                ui.add_space(24.0);
                ui.weak(text);
            });
        } else {
            let rows = found.len().div_ceil(columns);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                area.show_rows(ui, cell, rows, |ui, range| {
                    for row in found.chunks(columns).skip(range.start).take(range.len()) {
                        ui.horizontal(|ui| {
                            for entry in row {
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                                self.cell(ui, rect, &response, entry);
                                if response.hovered() {
                                    under_pointer = Some(entry.name.clone());
                                }
                                if response.clicked() {
                                    self.value = entry.value.clone();
                                }
                                twice |= response.double_clicked();
                                response.on_hover_text(&entry.name);
                            }
                        });
                    }
                });
            });
        }
        // The name of what the pointer is on, else of what is chosen.
        let chosen = entries.iter().find(|e| e.value == self.value);
        let name = under_pointer.or_else(|| chosen.map(|e| e.name.clone()));
        ui.add(egui::Label::new(egui::RichText::new(name.unwrap_or_default()).weak()).truncate());
        twice
    }

    fn cell(&self, ui: &Ui, rect: Rect, response: &egui::Response, entry: &Entry) {
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &entry.name));
        if !ui.is_rect_visible(rect) {
            return;
        }
        let visuals = ui.visuals();
        let inner = rect.shrink(2.0);
        let round = CornerRadius::same(4);
        if entry.value == self.value {
            let stroke = Stroke::new(1.0, visuals.selection.stroke.color);
            ui.painter().rect(
                inner,
                round,
                visuals.selection.bg_fill,
                stroke,
                StrokeKind::Inside,
            );
        } else if response.hovered() {
            ui.painter()
                .rect_filled(inner, round, visuals.widgets.hovered.weak_bg_fill);
        }
        let color = color_of(self.chosen_color(), visuals.text_color());
        let square = Rect::from_center_size(rect.center(), vec2(self.size, self.size));
        paint(ui, &entry.value, square, color);
    }
}

/// The pack of a value `"pack:icon"`, if there is such an icon.
fn pack_of(value: &str) -> Option<String> {
    let (pack, name) = value.split_once(':')?;
    kit_icons::packs()
        .iter()
        .any(|(p, names)| *p == pack && names.contains(&name))
        .then(|| pack.to_owned())
}

/// The icons of `pack`, or of all packs if it is empty.
fn pack_entries(pack: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    for (own, names) in kit_icons::packs() {
        if !pack.is_empty() && own != pack {
            continue;
        }
        for name in names {
            // With all packs, the pack is part of what is shown.
            let value = format!("{own}:{name}");
            let shown = if pack.is_empty() {
                value.clone()
            } else {
                name.to_owned()
            };
            entries.push(Entry::new(shown, value, String::new()));
        }
    }
    entries
}

fn category_name(category: &str) -> String {
    let key = match category {
        "" => "iconpicker.category.all",
        "actions" => "iconpicker.category.actions",
        "apps" | "applications" => "iconpicker.category.apps",
        "categories" => "iconpicker.category.categories",
        "devices" => "iconpicker.category.devices",
        "emblems" => "iconpicker.category.emblems",
        "emotes" => "iconpicker.category.emotes",
        "mimetypes" | "mimes" => "iconpicker.category.mimetypes",
        "places" => "iconpicker.category.places",
        "status" => "iconpicker.category.status",
        other => return other.to_owned(),
    };
    t(key).to_owned()
}
