//! The page of the mapping: which icon stands for which function. Either the changes of the user
//! are edited, which apply on top of any pack, or the mapping of one of the user's packs. Nothing
//! is written before "OK" or "Apply".

use std::collections::BTreeMap;

use kit_app::egui::{self, Ui};
use kit_app::{t, tf};
use kit_iconpicker::{IconPicker, Outcome};

use crate::library::Mapping;
use crate::page::Page;

/// What is edited: the changes of the user (`None`) or the mapping of a pack.
type Target = Option<String>;

#[derive(Default)]
pub(crate) struct Editor {
    target: Target,
    /// The mappings that were touched, as the page has them.
    drafts: BTreeMap<Target, Mapping>,
    filter: String,
    /// The dialog for the icon of a function.
    picker: Option<(String, IconPicker)>,
}

impl Editor {
    /// The mapping of `target` as it is saved.
    fn saved<'a>(page: &'a Page, target: &Target) -> Option<&'a Mapping> {
        match target {
            None => Some(&page.user),
            Some(id) => page.packs.get(id).map(|p| &p.mapping),
        }
    }

    pub(crate) fn dirty(&self, page: &Page) -> bool {
        self.drafts
            .iter()
            .any(|(target, draft)| Self::saved(page, target).is_some_and(|saved| saved != draft))
    }

    /// The drafts that differ from what is saved; they are forgotten here.
    pub(crate) fn take_changes(&mut self, page: &Page) -> Vec<(Target, Mapping)> {
        std::mem::take(&mut self.drafts)
            .into_iter()
            .filter(|(target, draft)| Self::saved(page, target).is_some_and(|saved| saved != draft))
            .collect()
    }

    /// A pack is gone.
    pub(crate) fn forget(&mut self, id: &str) {
        let target = Some(id.to_owned());
        self.drafts.remove(&target);
        if self.target == target {
            self.target = None;
            self.picker = None;
        }
    }

    pub(crate) fn mapping(&self, page: &Page) -> Mapping {
        self.drafts
            .get(&self.target)
            .or_else(|| Self::saved(page, &self.target))
            .cloned()
            .unwrap_or_default()
    }

    /// Sets the icon of a function in what is edited; `None` takes the entry away.
    pub(crate) fn set(&mut self, page: &Page, function: &str, icon: Option<String>) {
        let mut mapping = self.mapping(page);
        match icon {
            Some(icon) => mapping.insert(function.to_owned(), icon),
            None => mapping.remove(function),
        };
        self.drafts.insert(self.target.clone(), mapping);
    }

    #[cfg(test)]
    pub(crate) fn edit_for_test(&mut self, target: Option<&str>) {
        self.target = target.map(str::to_owned);
    }
}

/// The name of a function for the user.
fn label(function: &str) -> String {
    let key = format!("iconfn.{function}");
    let text = t(&key);
    if text == key {
        function.to_owned()
    } else {
        text.to_owned()
    }
}

impl Page {
    /// The page of the mapping.
    pub fn mapping_ui(&mut self, ui: &mut Ui) {
        self.poll();
        // The editor borrows the packs while it is changed.
        let mut editor = std::mem::take(&mut self.editor);
        self.target_row(ui, &mut editor);
        ui.add_space(4.0);
        let filter = egui::TextEdit::singleline(&mut editor.filter)
            .hint_text(t("iconpacks.map.filter"))
            .desired_width(260.0);
        ui.add(filter);
        self.message_row(ui);
        ui.add_space(6.0);
        self.rows(ui, &mut editor);
        if let Some((function, mut picker)) = editor.picker.take() {
            match picker.show(ui.ctx()) {
                None => editor.picker = Some((function, picker)),
                Some(Outcome::Chosen(value)) => {
                    let icon = Some(value).filter(|v| !v.is_empty());
                    editor.set(self, &function, icon);
                }
                Some(Outcome::Cancelled) => {}
            }
        }
        self.editor = editor;
    }

    fn target_row(&mut self, ui: &mut Ui, editor: &mut Editor) {
        let name = |target: &Target| match target {
            None => t("iconpacks.map.mine").to_owned(),
            Some(id) => {
                let name = self.packs.get(id).map_or(id.as_str(), |p| &p.info.name);
                tf("iconpacks.map.pack", &[("name", name)])
            }
        };
        ui.horizontal(|ui| {
            ui.label(t("iconpacks.map.edit"));
            egui::ComboBox::from_id_salt("iconpacks.map.target")
                .selected_text(name(&editor.target))
                .width(260.0)
                .show_ui(ui, |ui| {
                    let targets = std::iter::once(None).chain(self.packs.keys().cloned().map(Some));
                    for target in targets {
                        let text = name(&target);
                        ui.selectable_value(&mut editor.target, target, text);
                    }
                });
            let some = !editor.mapping(self).is_empty();
            if ui
                .add_enabled(some, egui::Button::new(t("iconpacks.map.reset_all")))
                .clicked()
            {
                editor.drafts.insert(editor.target.clone(), Mapping::new());
            }
        });
        ui.weak(if editor.target.is_none() {
            t("iconpacks.map.mine.hint")
        } else {
            t("iconpacks.map.pack.hint")
        });
    }

    fn rows(&self, ui: &mut Ui, editor: &mut Editor) {
        let mapping = editor.mapping(self);
        let needle = editor.filter.trim().to_lowercase();
        let mut rows: Vec<(String, &str)> = kit_icons::IconManager::new()
            .names()
            .into_iter()
            // An icon registered by hand or a pack's own word is no function to map.
            .map(|f| (label(f), f))
            .filter(|(label, f)| {
                label.to_lowercase().contains(&needle) || f.to_lowercase().contains(&needle)
            })
            .collect();
        rows.sort();
        let mut change = None;
        egui::Grid::new("iconpacks.map.rows")
            .num_columns(5)
            .spacing([12.0, 6.0])
            .striped(true)
            .show(ui, |ui| {
                for (label, function) in rows {
                    let own = mapping.get(function);
                    // What shows without an entry here.
                    let below = match &editor.target {
                        None => kit_icons::chosen_target(function),
                        Some(pack) => self
                            .shipped(pack)
                            .and_then(|m| m.get(function))
                            .map(String::as_str)
                            .filter(|t| kit_icons::svg(t).is_some())
                            .or_else(|| kit_icons::standard_target(function)),
                    };
                    let there = own.filter(|t| kit_icons::svg(t).is_some());
                    let shown = there.map(String::as_str).or(below).unwrap_or(function);
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                    let color = ui.visuals().text_color();
                    kit_icons::icon_at(ui.painter(), shown, rect.center(), 18.0, color);
                    ui.label(label).on_hover_text(function);
                    match own {
                        None => ui.weak(t("iconpacks.map.standard")),
                        Some(icon) if there.is_none() => {
                            ui.weak(tf("iconpacks.map.missing", &[("icon", icon)]))
                        }
                        Some(icon) => ui.label(icon),
                    };
                    if ui.button(t("iconpacks.map.change")).clicked() {
                        let value = own.cloned().unwrap_or_default();
                        let first = editor.target.clone().unwrap_or_default();
                        let picker = IconPicker::new(value).packs_only(first);
                        editor.picker = Some((function.to_owned(), picker));
                    }
                    if ui
                        .add_enabled(own.is_some(), egui::Button::new(t("iconpacks.map.reset")))
                        .clicked()
                    {
                        change = Some(function.to_owned());
                    }
                    ui.end_row();
                }
            });
        if let Some(function) = change {
            editor.set(self, &function, None);
        }
    }
}
