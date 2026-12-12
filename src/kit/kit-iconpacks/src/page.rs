//! The page of the settings: which pack draws the interface, and the packs with adding and
//! removing. Adding and removing happen at once; the choice is taken over with "OK" or "Apply".
//! All files are read and written on threads of their own.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use kit_app::egui::{self, Ui};
use kit_app::{t, tf};

use crate::catalog::{DOWNLOADS, Download};
use crate::editor::Editor;
use crate::library::{AddError, Info, Library, Loaded, Mapping};

/// The icons of each pack shown in its row.
const PREVIEW: usize = 8;

enum Report {
    Loaded(Vec<Loaded>, Option<String>, Mapping),
    Saved(Result<(), String>),
    Added(Result<Box<Loaded>, AddError>),
    Removed(String, Result<(), String>),
    /// The dialog for a source was closed without one.
    Nothing,
}

/// A pack of the user as the page keeps it.
pub(crate) struct Pack {
    pub(crate) info: Info,
    pub(crate) mapping: Mapping,
}

pub struct Page {
    library: Library,
    pub(crate) packs: BTreeMap<String, Pack>,
    /// The user's changes to the mapping, as saved.
    pub(crate) user: Mapping,
    pub(crate) editor: Editor,
    /// The mappings that come with the downloadable packs, by pack.
    shipped: BTreeMap<String, Mapping>,
    /// The packs there are with their icons, listed again after one came or went.
    listed: Option<Vec<(&'static str, Vec<&'static str>)>>,
    /// The pack that draws the interface.
    chosen: Option<String>,
    /// What the user picked on the page and has not applied yet.
    pending: Option<Option<String>>,
    message: Option<String>,
    busy: usize,
    sender: Sender<Report>,
    receiver: Receiver<Report>,
}

impl Page {
    pub fn new(library: Library) -> Self {
        let (sender, receiver) = channel();
        Self {
            library,
            packs: BTreeMap::new(),
            user: Mapping::new(),
            editor: Editor::default(),
            shipped: DOWNLOADS
                .iter()
                .map(|d| (d.id.to_owned(), parse(d.mapping)))
                .collect(),
            listed: None,
            chosen: None,
            pending: None,
            message: None,
            busy: 0,
            sender,
            receiver,
        }
    }

    /// Adds to the mapping that comes with a downloadable pack, for the functions of an
    /// application (the content of a mapping file). Call it before [`Self::load`].
    pub fn extend(&mut self, pack: &str, text: &str) {
        self.shipped
            .entry(pack.to_owned())
            .or_default()
            .extend(parse(text));
    }

    /// What the mapping of a pack says without the user's entries.
    pub(crate) fn shipped(&self, pack: &str) -> Option<&Mapping> {
        self.shipped.get(pack)
    }

    /// The mapping of a pack as it takes effect: what comes with it, and what was set up.
    fn effective(&self, id: &str) -> Mapping {
        let mut mapping = self.shipped.get(id).cloned().unwrap_or_default();
        if let Some(pack) = self.packs.get(id) {
            mapping.extend(pack.mapping.clone());
        }
        mapping
    }

    /// Runs `work` on a thread of its own and wakes the window when it is done.
    fn spawn(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce(Library) -> Report + Send + 'static,
    ) {
        let (library, sender, ctx) = (self.library.clone(), self.sender.clone(), ctx.clone());
        self.busy += 1;
        std::thread::spawn(move || {
            let _ = sender.send(work(library));
            ctx.request_repaint();
        });
    }

    /// Reads the packs and the choice; call it once at start.
    pub fn load(&mut self, ctx: &egui::Context) {
        self.spawn(ctx, |library| {
            Report::Loaded(library.load(), library.chosen(), library.user_mapping())
        });
    }

    /// Takes in what the threads have done; call it once a frame.
    pub fn poll(&mut self) {
        while let Ok(report) = self.receiver.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            match report {
                Report::Loaded(loaded, chosen, user) => {
                    self.user = user;
                    for pack in loaded {
                        self.keep(pack);
                    }
                    self.activate(chosen);
                }
                Report::Added(Ok(pack)) => {
                    let name = pack.info.name.clone();
                    self.keep(*pack);
                    self.message = Some(tf("iconpacks.added", &[("name", &name)]));
                }
                Report::Added(Err(e)) => self.message = Some(error_text(&e)),
                Report::Removed(id, Ok(())) => {
                    kit_icons::remove_pack(&id);
                    self.listed = None;
                    self.packs.remove(&id);
                    self.editor.forget(&id);
                    if self.chosen.as_deref() == Some(&id) {
                        self.activate(None);
                        self.save_choice();
                    }
                    self.message = Some(tf("iconpacks.removed", &[("name", &id)]));
                }
                Report::Removed(_, Err(reason)) => {
                    self.message = Some(tf("iconpacks.failed", &[("reason", &reason)]));
                }
                Report::Saved(Ok(())) | Report::Nothing => {}
                Report::Saved(Err(reason)) => {
                    self.message = Some(tf("iconpacks.failed", &[("reason", &reason)]));
                }
            }
        }
    }

    /// Whether a thread is still at work.
    pub fn busy(&self) -> bool {
        self.busy > 0
    }

    /// The ids of the packs of the user.
    pub fn ids(&self) -> Vec<String> {
        self.packs.keys().cloned().collect()
    }

    /// The pack that draws the interface.
    pub fn chosen(&self) -> Option<&str> {
        self.chosen.as_deref()
    }

    fn keep(&mut self, pack: Loaded) {
        let id = pack.info.id.clone();
        // An application may have a pack of this name: it stays.
        if kit_icons::packs().iter().any(|(p, _)| *p == id) {
            return;
        }
        kit_icons::add_pack(&id, &pack.icons);
        let kept = Pack {
            info: pack.info,
            mapping: pack
                .mapping
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default(),
        };
        self.packs.insert(id.clone(), kept);
        self.listed = None;
        let mapped = !self.effective(&id).is_empty();
        if let Some(pack) = self.packs.get_mut(&id) {
            pack.info.mapped = mapped;
        }
    }

    /// Lets the pack `id` draw the interface (`None`: the standard icons).
    fn activate(&mut self, id: Option<String>) {
        let text = id
            .as_ref()
            .filter(|id| self.packs.contains_key(*id))
            .map(|id| self.effective(id))
            .filter(|m| !m.is_empty())
            .and_then(|m| serde_json::to_string(&m).ok());
        // What the mapping names and the pack does not have comes from the standard icons.
        let _ = kit_icons::set_chosen_mapping(text.as_deref());
        self.chosen = id.filter(|_| text.is_some());
    }

    fn save_choice(&mut self) {
        let (library, chosen) = (self.library.clone(), self.chosen.clone());
        std::thread::spawn(move || {
            let _ = library.choose(chosen.as_deref());
        });
    }

    /// Whether the pages hold something that is not applied yet.
    pub fn dirty(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| *p != self.chosen) || self.editor.dirty(self)
    }

    /// "OK" or "Apply" in the settings; `ctx` wakes the window if writing fails.
    pub fn apply(&mut self, ctx: &egui::Context) {
        self.apply_mappings(ctx);
        if let Some(choice) = self.pending.take()
            && choice != self.chosen
        {
            self.activate(choice);
            self.save_choice();
        }
    }

    /// Takes over the mappings that were edited and writes them.
    fn apply_mappings(&mut self, ctx: &egui::Context) {
        let mut editor = std::mem::take(&mut self.editor);
        let changed = editor.take_changes(self);
        self.editor = editor;
        if changed.is_empty() {
            return;
        }
        for (target, mapping) in &changed {
            match target {
                None => {
                    let text = serde_json::to_string(mapping).ok();
                    let _ = kit_icons::set_user_mapping(text.as_deref());
                    self.user = mapping.clone();
                }
                Some(id) => {
                    if let Some(pack) = self.packs.get_mut(id) {
                        pack.mapping = mapping.clone();
                    }
                    let mapped = !self.effective(id).is_empty();
                    if let Some(pack) = self.packs.get_mut(id) {
                        pack.info.mapped = mapped;
                    }
                }
            }
        }
        // The pack in use may be one of the edited ones.
        if self.chosen.is_some() {
            let chosen = self.chosen.clone();
            self.activate(chosen.clone());
            if self.chosen != chosen {
                self.save_choice();
            }
        }
        self.spawn(ctx, move |library| {
            let written = changed
                .iter()
                .try_for_each(|(target, mapping)| match target {
                    None => library.save_user_mapping(mapping),
                    Some(id) => library.save_pack_mapping(id, mapping),
                });
            Report::Saved(written.map_err(|e| e.to_string()))
        });
    }

    /// The dialog is gone: what was not applied is forgotten.
    pub fn closed(&mut self) {
        self.pending = None;
        self.message = None;
        self.editor = Editor::default();
    }

    /// Adds the pack in this folder or ZIP file.
    pub fn add(&mut self, ctx: &egui::Context, source: PathBuf) {
        let taken = taken();
        self.spawn(ctx, move |library| {
            Report::Added(library.add(&source, &taken).map(Box::new))
        });
    }

    /// Asks for a source with the dialog of the system, then adds it.
    fn browse(&mut self, ctx: &egui::Context, folder: bool) {
        let taken = taken();
        self.spawn(ctx, move |library| {
            let dialog = rfd::FileDialog::new();
            let source = if folder {
                dialog.pick_folder()
            } else {
                dialog.add_filter("ZIP", &["zip"]).pick_file()
            };
            match source {
                Some(source) => Report::Added(library.add(&source, &taken).map(Box::new)),
                None => Report::Nothing,
            }
        });
    }

    /// Gets a pack of the list from the net.
    fn download(&mut self, ctx: &egui::Context, pack: &'static Download) {
        let taken = taken();
        self.message = Some(tf("iconpacks.downloading", &[("name", pack.name)]));
        self.spawn(ctx, move |library| {
            Report::Added(library.download(pack, &taken).map(Box::new))
        });
    }

    fn remove(&mut self, ctx: &egui::Context, id: String) {
        self.spawn(ctx, move |library| {
            let done = library.remove(&id).map_err(|e| e.to_string());
            Report::Removed(id, done)
        });
    }

    #[cfg(test)]
    pub(crate) fn pending_for_test(&mut self, id: &str) {
        self.pending = Some(Some(id.to_owned()));
    }

    #[cfg(test)]
    pub(crate) fn edit_for_test(
        &mut self,
        target: Option<&str>,
        function: &str,
        icon: Option<&str>,
    ) {
        let mut editor = std::mem::take(&mut self.editor);
        editor.edit_for_test(target);
        editor.set(self, function, icon.map(str::to_owned));
        self.editor = editor;
    }

    #[cfg(test)]
    pub(crate) fn remove_for_test(&mut self, ctx: &egui::Context, id: &str) {
        self.remove(ctx, id.to_owned());
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll();
        self.choice_row(ui);
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(4.0);
        self.list(ui);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let ctx = ui.ctx().clone();
            ui.add_enabled_ui(!self.busy(), |ui| {
                if ui.button(t("iconpacks.add_folder")).clicked() {
                    self.browse(&ctx, true);
                }
                if ui.button(t("iconpacks.add_zip")).clicked() {
                    self.browse(&ctx, false);
                }
            });
            if self.busy() {
                ui.spinner();
            }
        });
        self.message_row(ui);
        ui.add_space(4.0);
        ui.weak(t("iconpacks.hint"));
        self.offers(ui);
    }

    pub(crate) fn message_row(&self, ui: &mut Ui) {
        if let Some(message) = &self.message {
            ui.label(message);
        }
    }

    fn choice_row(&mut self, ui: &mut Ui) {
        let shown = self.pending.clone().unwrap_or_else(|| self.chosen.clone());
        let name = |id: &Option<String>| {
            id.as_ref().and_then(|id| self.packs.get(id)).map_or_else(
                || t("iconpacks.standard").to_owned(),
                |p| p.info.name.clone(),
            )
        };
        let mut picked = shown.clone();
        ui.horizontal(|ui| {
            ui.label(t("iconpacks.interface"));
            egui::ComboBox::from_id_salt("iconpacks.choice")
                .selected_text(name(&shown))
                .width(220.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut picked, None, t("iconpacks.standard"));
                    for (id, pack) in &self.packs {
                        if pack.info.mapped {
                            ui.selectable_value(&mut picked, Some(id.clone()), &pack.info.name);
                        }
                    }
                });
        });
        if picked != shown {
            self.pending = Some(picked);
        }
        if !self.packs.values().any(|p| p.info.mapped) {
            ui.weak(t("iconpacks.none_mapped"));
        }
    }

    /// The packs that can be downloaded and are not there yet.
    fn offers(&mut self, ui: &mut Ui) {
        let missing: Vec<&'static Download> = DOWNLOADS
            .iter()
            .filter(|d| !self.packs.contains_key(d.id))
            .collect();
        if missing.is_empty() {
            return;
        }
        ui.add_space(12.0);
        ui.strong(t("iconpacks.download.title"));
        ui.weak(t("iconpacks.download.hint"));
        ui.add_space(4.0);
        let mut wanted = None;
        egui::Grid::new("iconpacks.offers")
            .num_columns(4)
            .spacing([16.0, 8.0])
            .striped(true)
            .show(ui, |ui| {
                for pack in missing {
                    ui.strong(pack.name).on_hover_text(pack.url);
                    ui.weak(pack.version);
                    ui.weak(pack.license);
                    let button = egui::Button::new(t("iconpacks.download"));
                    if ui.add_enabled(!self.busy(), button).clicked() {
                        wanted = Some(pack);
                    }
                    ui.end_row();
                }
            });
        if let Some(pack) = wanted {
            self.download(&ui.ctx().clone(), pack);
        }
    }

    fn list(&mut self, ui: &mut Ui) {
        let mut remove = None;
        let listed = self.listed.take().unwrap_or_else(kit_icons::packs);
        egui::Grid::new("iconpacks.list")
            .num_columns(4)
            .spacing([16.0, 8.0])
            .striped(true)
            .show(ui, |ui| {
                for (pack, names) in &listed {
                    let pack = *pack;
                    let own = self.packs.get(pack);
                    let title = own.map_or(pack, |p| p.info.name.as_str());
                    let label = ui.strong(title);
                    if let Some(license) = own.and_then(|p| p.info.license.as_deref()) {
                        label.on_hover_text(license);
                    }
                    let count = tf("iconpacks.count", &[("count", &names.len().to_string())]);
                    let mapped = own.is_some_and(|p| p.info.mapped);
                    ui.weak(if mapped {
                        format!("{count} · {}", t("iconpacks.mapped"))
                    } else {
                        count
                    });
                    preview(ui, pack, names);
                    if own.is_some() {
                        if ui
                            .add_enabled(!self.busy(), egui::Button::new(t("iconpacks.remove")))
                            .clicked()
                        {
                            remove = Some(pack.to_owned());
                        }
                    } else {
                        ui.weak(t("iconpacks.built_in"));
                    }
                    ui.end_row();
                }
            });
        self.listed = Some(listed);
        if let Some(id) = remove {
            self.remove(&ui.ctx().clone(), id);
        }
    }
}

/// A few icons of a pack, to see what it looks like.
fn preview(ui: &mut Ui, pack: &str, names: &[&str]) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(PREVIEW as f32 * 20.0, 18.0),
        egui::Sense::hover(),
    );
    let color = ui.visuals().text_color();
    // Spread over the pack, so that the row does not show eight arrows.
    let step = (names.len() / PREVIEW).max(1);
    for (i, name) in names.iter().step_by(step).take(PREVIEW).enumerate() {
        let center = egui::pos2(rect.min.x + 10.0 + i as f32 * 20.0, rect.center().y);
        kit_icons::icon_at(ui.painter(), &format!("{pack}:{name}"), center, 16.0, color);
    }
}

/// A mapping file as it is read; one that cannot be read says nothing.
fn parse(text: &str) -> Mapping {
    serde_json::from_str(&kit_jsonc::to_json(text)).unwrap_or_default()
}

/// The ids in use: a new pack must not take one of them.
fn taken() -> Vec<String> {
    kit_icons::packs()
        .iter()
        .map(|(p, _)| (*p).to_owned())
        .collect()
}

fn error_text(error: &AddError) -> String {
    match error {
        AddError::NotASource => t("iconpacks.error.source").to_owned(),
        AddError::NoIcons => t("iconpacks.error.empty").to_owned(),
        AddError::Exists(id) => tf("iconpacks.error.exists", &[("name", id)]),
        AddError::Unzip(reason) => tf("iconpacks.error.unzip", &[("reason", reason)]),
        AddError::Download(reason) => tf("iconpacks.error.download", &[("reason", reason)]),
        AddError::Checksum => t("iconpacks.error.checksum").to_owned(),
        AddError::Io(e) => tf("iconpacks.failed", &[("reason", &e.to_string())]),
    }
}
