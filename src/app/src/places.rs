//! The sidebar: the places of the user, the favorites, the remote folders and the drives, drawn as one list. What
//! the entries are and how they are saved is in `tablion-core`; this file draws them, takes the
//! clicks and drags, and tells the application what to do (as [`SideEvent`]s).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kit_app::egui::{self, Align2, Color32, Id, Pos2, Rect, Sense, Ui, vec2};
use kit_app::{t, tf};
use kit_iconpicker::{IconPicker, Outcome, color_of};
use kit_icons::{IconManager, paint_icon};
use kit_volumes::{Kind as VolumeKind, Volume};
use tablion_core::{Entry, Group, Kind, Places, PlacesStore, Target, UserDirs, folder_title};

/// How long a change waits for further changes before it is written.
const SAVE_AFTER: Duration = Duration::from_millis(600);

/// The smallest height of a row; with larger fonts the rows grow.
const ROW: f32 = 24.0;
const ICON: f32 = 16.0;
/// Where the icons of the entries begin: below the icon of their heading.
const INDENT: f32 = 20.0;

fn row_height(ui: &Ui) -> f32 {
    (ui.text_style_height(&egui::TextStyle::Body) + 6.0).max(ROW)
}

/// What the sidebar asks of the application.
#[derive(Debug, PartialEq, Eq)]
pub enum SideEvent {
    /// Show this folder in the shown pane.
    Go(PathBuf),
    /// Show this folder in a new tab.
    NewTab(PathBuf),
    /// Write the sidebar in the background.
    Write { store: PlacesStore, json: String },
    /// Tell the user.
    Message(String),
    /// Mount this device, then show it.
    Mount(String),
    /// Unmount (and for a plugged-in disk power it off).
    Unmount { volume: Volume, eject: bool },
}

/// A change the user asked for while the list was drawn; made after it was drawn.
enum Action {
    Go(PathBuf),
    NewTab(PathBuf),
    Toggle(Kind),
    Rename(u64, String),
    BeginRename(u64),
    /// Open the dialog for the icon of an entry or a heading, with the icon and the color
    /// it has.
    ChooseIcon(Picked, String, String),
    ResetIcon(Picked),
    Hide(u64),
    Show(u64),
    HideGroup(Kind),
    ShowGroup(Kind),
    ShowAll,
    Remove(u64),
    AddFolder(Kind, PathBuf),
    AddFolders(Kind, Vec<PathBuf>),
    AddSeparator(Kind),
    Mount(String),
    Unmount {
        volume: Volume,
        eject: bool,
    },
    Move {
        id: u64,
        kind: Kind,
        index: usize,
    },
}

/// What an icon is chosen for.
#[derive(Clone, Copy)]
enum Picked {
    Entry(u64),
    Group(Kind),
}

/// The dialog for an icon while it is open.
struct Picking {
    of: Picked,
    /// The icon it was opened with: choosing it again changes only the color.
    icon: String,
    picker: Box<IconPicker>,
}

struct Renaming {
    id: u64,
    text: String,
    fresh: bool,
}

/// Where a dragged entry would land: the line to draw and the place in the model.
struct Slot {
    kind: Kind,
    index: usize,
    y: f32,
    rect: Rect,
}

pub struct Sidebar {
    places: Places,
    dirs: UserDirs,
    store: Option<PlacesStore>,
    may_save: bool,
    changed: Option<Instant>,
    renaming: Option<Renaming>,
    /// The entry that is dragged to another place in the list.
    dragging: Option<u64>,
    icons: IconManager,
    /// The entry clicked last, as long as nothing else was done: F2 renames it.
    focused: Option<u64>,
    /// Whether the list was drawn since [`Sidebar::keep_focus_if_drawn`] was called.
    drawn: bool,
    /// The entry or heading whose icon is being chosen.
    picking: Option<Picking>,
    volumes: Vec<Volume>,
}

impl Sidebar {
    pub fn new(places: Places, dirs: UserDirs, store: Option<PlacesStore>, may_save: bool) -> Self {
        Self {
            places,
            dirs,
            store,
            may_save,
            changed: None,
            renaming: None,
            dragging: None,
            icons: IconManager::new(),
            focused: None,
            drawn: false,
            picking: None,
            volumes: Vec::new(),
        }
    }

    /// Puts a whole sidebar in place of the one shown (the drives stay as they are now) and
    /// has it written.
    pub fn replace(&mut self, places: Places) {
        self.places = places;
        self.set_volumes(self.volumes.clone());
        self.mark_changed();
    }

    #[cfg(test)]
    pub fn places_for_test(&self) -> &Places {
        &self.places
    }

    /// The folder an entry leads to; none for a drive that is not mounted.
    pub fn path_of(&self, target: &Target) -> Option<PathBuf> {
        match target {
            Target::Trash => Some(kit_fs::trash::location()),
            Target::Volume { .. } => None,
            other => self.dirs.path(other),
        }
    }

    /// The drive an entry stands for.
    fn volume_of(&self, target: &Target) -> Option<&Volume> {
        match target {
            Target::Path { path } => self
                .volumes
                .iter()
                .find(|v| v.point.as_deref() == Some(path.as_path())),
            Target::Volume { device } => self
                .volumes
                .iter()
                .find(|v| v.device.as_deref() == Some(device.as_str())),
            _ => None,
        }
    }

    /// The drives as the system lists them now; they replace the ones shown.
    pub fn set_volumes(&mut self, volumes: Vec<Volume>) {
        let drives = volumes
            .iter()
            .filter_map(|v| {
                let target = match (&v.point, &v.device) {
                    (Some(point), _) => Target::Path {
                        path: point.clone(),
                    },
                    (None, Some(device)) => Target::Volume {
                        device: device.clone(),
                    },
                    (None, None) => return None,
                };
                let icon = match v.kind {
                    VolumeKind::Root | VolumeKind::Fixed => "place.drive",
                    VolumeKind::Removable => "place.usb",
                    VolumeKind::Network => "place.cloud",
                };
                Some((target, icon))
            })
            .collect();
        self.volumes = volumes;
        self.places.set_drives(drives);
    }

    fn mark_changed(&mut self) {
        if self.changed.is_none() {
            self.changed = Some(Instant::now());
        }
    }

    fn set_icon(&mut self, of: Picked, icon: Option<&str>) {
        match of {
            Picked::Entry(id) => self.places.set_icon(id, icon),
            Picked::Group(kind) => self.places.set_group_icon(kind, icon),
        }
    }

    fn set_color(&mut self, of: Picked, color: Option<&str>) {
        match of {
            Picked::Entry(id) => self.places.set_color(id, color),
            Picked::Group(kind) => self.places.set_group_color(kind, color),
        }
    }

    /// Draws the dialog for an icon, if it is open.
    pub fn overlay(&mut self, ctx: &egui::Context) {
        let Some(mut open) = self.picking.take() else {
            return;
        };
        match open.picker.show(ctx) {
            Some(Outcome::Chosen(icon)) => {
                // The usual icon stays the usual one (a drive changes it with its kind).
                if icon != open.icon {
                    let icon = Some(icon.as_str()).filter(|i| !i.is_empty());
                    self.set_icon(open.of, icon);
                }
                let color = Some(open.picker.chosen_color()).filter(|c| !c.is_empty());
                self.set_color(open.of, color);
                self.mark_changed();
            }
            Some(Outcome::Cancelled) => {}
            None => self.picking = Some(open),
        }
    }

    /// Writes the changes once they have been quiet for a moment.
    pub fn tick(&mut self, ctx: &egui::Context) -> Option<SideEvent> {
        let since = self.changed?;
        let wait = SAVE_AFTER.saturating_sub(since.elapsed());
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
            return None;
        }
        self.changed = None;
        self.write_now()
    }

    /// The last write, when the window closes.
    pub fn final_write(&mut self) -> Option<SideEvent> {
        self.changed.take()?;
        self.write_now()
    }

    fn write_now(&self) -> Option<SideEvent> {
        if !self.may_save {
            return None;
        }
        let store = self.store.clone()?;
        Some(SideEvent::Write {
            store,
            json: self.places.to_json(),
        })
    }

    /// The name shown for an entry.
    pub fn name_of(&self, entry: &Entry) -> String {
        if let Some(label) = &entry.label {
            return label.clone();
        }
        match &entry.target {
            Some(target) => match target.name_key() {
                Some(key) => t(key).to_owned(),
                None => match (self.volume_of(target), self.path_of(target)) {
                    (_, Some(path)) if path == Path::new("/") => t("places.root").to_owned(),
                    (Some(volume), _) if !volume.name().is_empty() => volume.name(),
                    (_, Some(path)) => folder_title(&path),
                    _ => String::new(),
                },
            },
            None => String::new(),
        }
    }

    /// Starts to rename the entry that was clicked last; `false` if there is none.
    pub fn rename_focused(&mut self) -> bool {
        let Some(id) = self.focused else {
            return false;
        };
        self.apply(vec![Action::BeginRename(id)]);
        true
    }

    /// Whether F2 belongs to the sidebar.
    pub fn has_focus(&self) -> bool {
        self.focused.is_some()
    }

    /// Something else was done: F2 belongs to the files again.
    pub fn blur(&mut self) {
        self.focused = None;
    }

    /// A sidebar that is hidden has no entry for F2. Call it once a frame, after [`Self::show`].
    pub fn keep_focus_if_drawn(&mut self) {
        if !std::mem::take(&mut self.drawn) {
            self.blur();
        }
    }

    /// A press beside the list or a key other than F2 takes the focus away.
    fn lose_focus(&mut self, ui: &Ui) {
        let area = ui.max_rect();
        let elsewhere = ui.input(|i| {
            i.events.iter().any(|event| match event {
                egui::Event::PointerButton { pos, pressed, .. } => *pressed && !area.contains(*pos),
                egui::Event::Key { key, pressed, .. } => *pressed && *key != egui::Key::F2,
                egui::Event::Text(_) => true,
                _ => false,
            })
        });
        if elsewhere {
            self.blur();
        }
    }

    /// Draws the list. `current` is the folder of the shown pane, which is marked.
    pub fn show(&mut self, ui: &mut Ui, current: Option<&Path>) -> Vec<SideEvent> {
        self.drawn = true;
        self.lose_focus(ui);
        let mut actions = Vec::new();
        let mut slots: Vec<Slot> = Vec::new();
        let groups: Vec<Group> = self.places.groups().to_vec();
        let has_hidden = self.places.has_hidden();
        let dragging_files = kit_dnd::is_active(ui.ctx());
        let mut folder_zones: Vec<(Kind, Rect)> = Vec::new();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for group in groups.iter().filter(|g| !g.hidden) {
                    if group.kind == Kind::Drives && group.entries.iter().all(|e| e.absent) {
                        continue;
                    }
                    let header = self.header(ui, group, current, &mut actions);
                    if group.expanded {
                        let mut shown = 0usize;
                        for entry in &group.entries {
                            if entry.hidden || entry.absent {
                                continue;
                            }
                            self.entry(ui, group, entry, shown, current, &mut actions, &mut slots);
                            shown += 1;
                        }
                        if group.kind != Kind::Drives {
                            slots.push(Slot {
                                kind: group.kind,
                                index: group.entries.len(),
                                y: ui.min_rect().bottom(),
                                rect: Rect::from_min_max(
                                    Pos2::new(header.left(), ui.min_rect().bottom() - 2.0),
                                    Pos2::new(header.right(), ui.min_rect().bottom() + 2.0),
                                ),
                            });
                        }
                    }
                    if group.kind.holds_folders() {
                        // The header and, while files are dragged, a strip below the list take
                        // folders into the group; over an entry a folder goes into that one.
                        folder_zones.push((group.kind, header));
                        if dragging_files {
                            let strip =
                                ui.allocate_space(vec2(ui.available_width(), row_height(ui)));
                            folder_zones.push((group.kind, strip.1));
                        }
                    }
                    ui.add_space(6.0);
                }
                // Blank area: what is hidden can be shown again.
                let rest = ui.allocate_response(
                    vec2(ui.available_width(), ui.available_height().max(8.0)),
                    Sense::click(),
                );
                kit_app::context_menu(&rest, |ui| {
                    if has_hidden && ui.button(t("places.show_hidden")).clicked() {
                        actions.push(Action::ShowAll);
                        ui.close();
                    }
                });
            });

        self.folders_onto_groups(ui, &folder_zones, &mut actions);
        self.finish_drag(ui, &slots, &mut actions);
        self.apply(actions)
    }

    // ---- drawing ----

    fn header(
        &mut self,
        ui: &mut Ui,
        group: &Group,
        current: Option<&Path>,
        actions: &mut Vec<Action>,
    ) -> Rect {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), row_height(ui)), Sense::click());
        let visuals = ui.visuals();
        let color = visuals.strong_text_color();
        let weak = visuals.weak_text_color();
        let chevron = if group.expanded {
            "tree.chevronDown"
        } else {
            "tree.chevronRight"
        };
        paint_icon(
            ui,
            &mut self.icons,
            chevron,
            Pos2::new(rect.left() + 10.0, rect.center().y),
            12.0,
            weak,
        );
        let centre = Pos2::new(rect.left() + INDENT + ICON / 2.0, rect.center().y);
        kit_iconpicker::paint(
            ui,
            group.icon_name(),
            Rect::from_center_size(centre, vec2(ICON, ICON)),
            color_of(group.color.as_deref().unwrap_or_default(), color),
        );
        ui.painter().text(
            Pos2::new(rect.left() + INDENT + ICON + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            t(group.kind.name_key()),
            egui::TextStyle::Body.resolve(ui.style()),
            color,
        );
        if response.clicked() {
            actions.push(Action::Toggle(group.kind));
        }
        self.shown_menu(ui, rect, group, actions);
        let hidden: Vec<&Entry> = group
            .entries
            .iter()
            .filter(|e| e.hidden && !e.absent)
            .collect();
        kit_app::context_menu(&response, |ui| {
            if group.kind.holds_folders() {
                if let Some(folder) = current
                    && ui.button(t("places.add_current")).clicked()
                {
                    actions.push(Action::AddFolder(group.kind, folder.to_path_buf()));
                    ui.close();
                }
                if ui.button(t("places.add_separator")).clicked() {
                    actions.push(Action::AddSeparator(group.kind));
                    ui.close();
                }
            }
            if ui.button(t("places.icon")).clicked() {
                actions.push(Action::ChooseIcon(
                    Picked::Group(group.kind),
                    group.icon_name().to_owned(),
                    group.color.clone().unwrap_or_default(),
                ));
                ui.close();
            }
            if (group.icon.is_some() || group.color.is_some())
                && ui.button(t("places.icon_reset")).clicked()
            {
                actions.push(Action::ResetIcon(Picked::Group(group.kind)));
                ui.close();
            }
            if !hidden.is_empty() {
                ui.menu_button(t("places.hidden_entries"), |ui| {
                    for entry in &hidden {
                        if ui.button(self.name_of(entry)).clicked() {
                            actions.push(Action::Show(entry.id));
                            ui.close();
                        }
                    }
                });
            }
            if ui.button(t("places.hide_group")).clicked() {
                actions.push(Action::HideGroup(group.kind));
                ui.close();
            }
        });
        rect
    }

    /// The button at the right of a heading: which entries of the group are shown.
    fn shown_menu(&mut self, ui: &mut Ui, header: Rect, group: &Group, actions: &mut Vec<Action>) {
        let entries: Vec<&Entry> = group
            .entries
            .iter()
            .filter(|e| !e.absent && !e.is_separator())
            .collect();
        if entries.is_empty() {
            return;
        }
        let rect = Rect::from_center_size(
            Pos2::new(header.right() - 12.0, header.center().y),
            vec2(20.0, 20.0),
        );
        // Over the heading, which is why it comes after it: a click here does not fold.
        let button = ui.interact(rect, ui.id().with(("shown", group.id)), Sense::click());
        let visuals = ui.visuals();
        let color = if button.hovered() {
            ui.painter()
                .rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
            visuals.strong_text_color()
        } else {
            visuals.weak_text_color()
        };
        paint_icon(
            ui,
            &mut self.icons,
            "activity.settings",
            rect.center(),
            14.0,
            color,
        );
        let tip = t("places.group_options");
        button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
        let button = button.on_hover_text(tip);
        let hidden_groups: Vec<Kind> = self
            .places
            .groups()
            .iter()
            .filter(|g| g.hidden)
            .map(|g| g.kind)
            .collect();
        egui::Popup::menu(&button)
            .style(kit_app::menu_style)
            // It stays open while entries are switched on and off.
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(180.0);
                let all = entries.iter().all(|e| !e.hidden);
                let label = if all {
                    t("places.hide_all")
                } else {
                    t("places.show_group_all")
                };
                let icon = Some("view.hidden");
                if ui.add(kit_app::menu_button_of(ui, icon, label)).clicked() {
                    for entry in &entries {
                        actions.push(if all {
                            Action::Hide(entry.id)
                        } else {
                            Action::Show(entry.id)
                        });
                    }
                }
                ui.separator();
                for entry in &entries {
                    let mut shown = !entry.hidden;
                    if ui.checkbox(&mut shown, self.name_of(entry)).changed() {
                        actions.push(if shown {
                            Action::Show(entry.id)
                        } else {
                            Action::Hide(entry.id)
                        });
                    }
                }
                if !hidden_groups.is_empty() {
                    ui.separator();
                }
                for kind in hidden_groups {
                    let label = tf("places.show_one_group", &[("name", t(kind.name_key()))]);
                    if ui.button(label).clicked() {
                        actions.push(Action::ShowGroup(kind));
                        ui.close();
                    }
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn entry(
        &mut self,
        ui: &mut Ui,
        group: &Group,
        entry: &Entry,
        position: usize,
        current: Option<&Path>,
        actions: &mut Vec<Action>,
        slots: &mut Vec<Slot>,
    ) -> Rect {
        let can_move = group.kind != Kind::Drives;
        if entry.is_separator() {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::click_and_drag());
            ui.painter().hline(
                rect.left() + 10.0..=rect.right() - 10.0,
                rect.center().y,
                egui::Stroke::new(1.0, ui.visuals().weak_text_color().gamma_multiply(0.5)),
            );
            self.drag_source(&response, entry.id, can_move);
            slots.push(Slot {
                kind: group.kind,
                index: self.index_of(group.kind, entry.id).unwrap_or(position),
                y: rect.top(),
                rect,
            });
            kit_app::context_menu(&response, |ui| {
                if ui.button(t("places.remove")).clicked() {
                    actions.push(Action::Remove(entry.id));
                    ui.close();
                }
            });
            return rect;
        }

        let target = entry.target.clone();
        let path = target.as_ref().and_then(|t| self.path_of(t));
        let volume = target.as_ref().and_then(|t| self.volume_of(t)).cloned();
        let (rect, response) = ui.allocate_exact_size(
            vec2(ui.available_width(), row_height(ui)),
            Sense::click_and_drag(),
        );
        let here = path.as_deref().zip(current).is_some_and(|(p, c)| p == c);
        let is_trash = target == Some(Target::Trash);

        // Files dragged from a pane: a folder takes them. The trash is not a folder.
        let mut drop_ok = None;
        if kit_dnd::is_active(ui.ctx()) && !is_trash {
            let over = kit_dnd::pointer(ui.ctx()).is_some_and(|p| rect.contains(p));
            if over && let Some(folder) = &path {
                drop_ok = Some(kit_dnd::offer(
                    ui.ctx(),
                    kit_dnd::Offer {
                        folder: folder.clone(),
                        label: self.name_of(entry),
                        device: None,
                    },
                ));
            }
        }

        let visuals = ui.visuals();
        if let Some(ok) = drop_ok {
            let accent = if ok {
                visuals.selection.bg_fill
            } else {
                Color32::from_rgb(0xd9, 0x53, 0x4f)
            };
            ui.painter().rect_filled(
                rect.shrink2(vec2(4.0, 1.0)),
                4.0,
                accent.gamma_multiply(0.35),
            );
            ui.painter().rect_stroke(
                rect.shrink2(vec2(4.0, 1.0)),
                4.0,
                egui::Stroke::new(1.5, accent),
                egui::StrokeKind::Inside,
            );
        } else if here {
            ui.painter()
                .rect_filled(rect.shrink2(vec2(4.0, 1.0)), 4.0, visuals.selection.bg_fill);
        } else if response.hovered() && self.dragging.is_none() {
            ui.painter().rect_filled(
                rect.shrink2(vec2(4.0, 1.0)),
                4.0,
                visuals.widgets.hovered.weak_bg_fill,
            );
        }
        let text_color = if here {
            visuals.selection.stroke.color
        } else {
            visuals.text_color()
        };
        let centre = Pos2::new(rect.left() + INDENT + ICON / 2.0, rect.center().y);
        kit_iconpicker::paint(
            ui,
            entry.icon_name(),
            Rect::from_center_size(centre, vec2(ICON, ICON)),
            color_of(entry.color.as_deref().unwrap_or_default(), text_color),
        );
        let text_left = rect.left() + INDENT + ICON + 8.0;

        let renaming_here = self.renaming.as_ref().is_some_and(|r| r.id == entry.id);
        if renaming_here {
            self.rename_field(
                ui,
                Rect::from_min_max(
                    Pos2::new(text_left - 2.0, rect.top() + 2.0),
                    Pos2::new(rect.right() - 4.0, rect.bottom() - 2.0),
                ),
                actions,
            );
        } else {
            ui.painter().text(
                Pos2::new(text_left, rect.center().y),
                Align2::LEFT_CENTER,
                self.name_of(entry),
                egui::TextStyle::Body.resolve(ui.style()),
                text_color,
            );
        }

        if let (None, Some(Target::Volume { device })) = (&path, &target) {
            response
                .clone()
                .on_hover_text(tf("places.mount_tip", &[("device", device)]));
        }
        if let Some(path) = &path {
            let tip = if is_trash {
                t("places.trash_tip").to_owned()
            } else {
                path.display().to_string()
            };
            response.clone().on_hover_text(tip);
        }
        if !renaming_here {
            if response.clicked()
                && let Some(path) = &path
            {
                actions.push(Action::Go(path.clone()));
            }
            if response.clicked()
                && let Some(Target::Volume { device }) = &target
            {
                actions.push(Action::Mount(device.clone()));
            }
            if response.middle_clicked()
                && let Some(path) = &path
            {
                actions.push(Action::NewTab(path.clone()));
            }
        }
        if response.clicked() || response.secondary_clicked() || response.middle_clicked() {
            self.focused = Some(entry.id);
        }
        self.drag_source(&response, entry.id, can_move && !renaming_here);
        if can_move {
            slots.push(Slot {
                kind: group.kind,
                index: self.index_of(group.kind, entry.id).unwrap_or(position),
                y: rect.top(),
                rect,
            });
        }
        self.entry_menu(
            &response,
            entry,
            path.as_deref(),
            volume,
            group.kind,
            actions,
        );
        rect
    }

    /// The place of an entry in its group, counting the hidden ones.
    fn index_of(&self, kind: Kind, id: u64) -> Option<usize> {
        self.places
            .groups()
            .iter()
            .find(|g| g.kind == kind)?
            .entries
            .iter()
            .position(|e| e.id == id)
    }

    fn drag_source(&mut self, response: &egui::Response, id: u64, allowed: bool) {
        if allowed && response.drag_started() {
            self.dragging = Some(id);
        }
    }

    fn entry_menu(
        &mut self,
        response: &egui::Response,
        entry: &Entry,
        path: Option<&Path>,
        volume: Option<Volume>,
        kind: Kind,
        actions: &mut Vec<Action>,
    ) {
        let is_trash = entry.target == Some(Target::Trash);
        kit_app::context_menu(response, |ui| {
            if let Some(path) = path {
                if ui.button(t("places.open")).clicked() {
                    actions.push(Action::Go(path.to_path_buf()));
                    ui.close();
                }
                if !is_trash && ui.button(t("places.open_tab")).clicked() {
                    actions.push(Action::NewTab(path.to_path_buf()));
                    ui.close();
                }
                ui.separator();
            }
            if ui.button(t("places.rename")).clicked() {
                actions.push(Action::BeginRename(entry.id));
                ui.close();
            }
            if ui.button(t("places.icon")).clicked() {
                actions.push(Action::ChooseIcon(
                    Picked::Entry(entry.id),
                    entry.icon_name().to_owned(),
                    entry.color.clone().unwrap_or_default(),
                ));
                ui.close();
            }
            if (entry.icon.is_some() || entry.color.is_some())
                && ui.button(t("places.icon_reset")).clicked()
            {
                actions.push(Action::ResetIcon(Picked::Entry(entry.id)));
                ui.close();
            }
            if let Some(volume) = &volume {
                if volume.can_unmount() {
                    if ui.button(t("places.unmount")).clicked() {
                        actions.push(Action::Unmount {
                            volume: volume.clone(),
                            eject: false,
                        });
                        ui.close();
                    }
                    if volume.kind == VolumeKind::Removable
                        && ui.button(t("places.eject")).clicked()
                    {
                        actions.push(Action::Unmount {
                            volume: volume.clone(),
                            eject: true,
                        });
                        ui.close();
                    }
                } else if let Some(device) = &volume.device
                    && !volume.is_mounted()
                    && ui.button(t("places.mount")).clicked()
                {
                    actions.push(Action::Mount(device.clone()));
                    ui.close();
                }
            }
            ui.separator();
            if entry.is_custom() && kind != Kind::Drives {
                if ui.button(t("places.remove")).clicked() {
                    actions.push(Action::Remove(entry.id));
                    ui.close();
                }
            } else if ui.button(t("places.hide")).clicked() {
                actions.push(Action::Hide(entry.id));
                ui.close();
            }
        });
    }

    fn rename_field(&mut self, ui: &mut Ui, rect: Rect, actions: &mut Vec<Action>) {
        let Some(state) = self.renaming.as_mut() else {
            return;
        };
        let id = Id::new(("places-rename", state.id));
        let edit = egui::TextEdit::singleline(&mut state.text).id(id);
        let response = ui.put(rect, edit);
        if state.fresh {
            response.request_focus();
            // The old name is selected, so typing replaces it.
            let mut text = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(state.text.chars().count()),
            );
            text.cursor.set_char_range(Some(all));
            text.store(ui.ctx(), id);
            state.fresh = false;
        }
        let (enter, escape) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if escape {
            self.renaming = None;
        } else if enter || response.lost_focus() {
            actions.push(Action::Rename(state.id, state.text.clone()));
            self.renaming = None;
        }
    }

    // ---- drags ----

    /// Folders dragged from a pane onto a group of the user's folders go into it.
    fn folders_onto_groups(&mut self, ui: &Ui, zones: &[(Kind, Rect)], actions: &mut Vec<Action>) {
        let ctx = ui.ctx();
        let Some(payload) = kit_dnd::payload(ctx) else {
            return;
        };
        let pointer = kit_dnd::pointer(ctx);
        let Some(&(kind, zone)) = zones
            .iter()
            .find(|(_, z)| pointer.is_some_and(|p| z.contains(p)))
        else {
            return;
        };
        let folders: Vec<PathBuf> = payload
            .items
            .iter()
            .filter(|i| i.is_dir)
            .map(|i| i.path.clone())
            .collect();
        if folders.is_empty() {
            return;
        }
        let accent = ui.visuals().selection.bg_fill;
        ui.painter().rect_filled(
            zone.shrink2(vec2(4.0, 1.0)),
            4.0,
            accent.gamma_multiply(0.35),
        );
        ui.painter().rect_stroke(
            zone.shrink2(vec2(4.0, 1.0)),
            4.0,
            egui::Stroke::new(1.5, accent),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            zone.center(),
            Align2::CENTER_CENTER,
            tf(
                if kind == Kind::Remote {
                    "places.drop_remote"
                } else {
                    "places.drop_favorite"
                },
                &[("count", &folders.len().to_string())],
            ),
            egui::TextStyle::Small.resolve(ui.style()),
            ui.visuals().text_color(),
        );
        if !ctx.input(|i| i.pointer.any_down()) {
            actions.push(Action::AddFolders(kind, folders));
            kit_dnd::cancel(ctx);
        }
    }

    /// Draws the line where a dragged entry would land and, on release, moves it.
    fn finish_drag(&mut self, ui: &Ui, slots: &[Slot], actions: &mut Vec<Action>) {
        let Some(id) = self.dragging else {
            return;
        };
        let ctx = ui.ctx();
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        let best = pointer.and_then(|p| {
            slots
                .iter()
                .filter(|s| s.rect.x_range().contains(p.x))
                .min_by(|a, b| (a.y - p.y).abs().total_cmp(&(b.y - p.y).abs()))
        });
        if let Some(slot) = best {
            let accent = ui.visuals().selection.bg_fill;
            ui.painter().hline(
                slot.rect.left() + 6.0..=slot.rect.right() - 6.0,
                slot.y,
                egui::Stroke::new(2.0, accent),
            );
        }
        if ctx.input(|i| i.pointer.any_down()) {
            ctx.request_repaint();
            return;
        }
        self.dragging = None;
        if let Some(slot) = best {
            actions.push(Action::Move {
                id,
                kind: slot.kind,
                index: slot.index,
            });
        }
    }

    // ---- changes ----

    fn apply(&mut self, actions: Vec<Action>) -> Vec<SideEvent> {
        let mut events = Vec::new();
        let mut changed = false;
        for action in actions {
            match action {
                Action::Go(path) => events.push(SideEvent::Go(path)),
                Action::NewTab(path) => events.push(SideEvent::NewTab(path)),
                Action::Toggle(kind) => {
                    self.places.toggle_group(kind);
                    changed = true;
                }
                Action::BeginRename(id) => {
                    if let Some(entry) = self.places.find(id) {
                        let text = self.name_of(entry);
                        self.renaming = Some(Renaming {
                            id,
                            text,
                            fresh: true,
                        });
                    }
                }
                Action::Rename(id, text) => {
                    // The name of the place itself is the same as none: keep it unset.
                    let unchanged = self
                        .places
                        .find(id)
                        .is_some_and(|e| e.label.is_none() && self.name_of(e) == text);
                    if !unchanged {
                        self.places.rename(id, &text);
                        changed = true;
                    }
                }
                Action::ChooseIcon(of, icon, color) => {
                    let picker = IconPicker::new(icon.clone())
                        .own_folder("tablion")
                        .with_color(color)
                        .reset_label(t("places.icon_reset"));
                    self.picking = Some(Picking {
                        of,
                        icon,
                        picker: Box::new(picker),
                    });
                }
                Action::ResetIcon(of) => {
                    self.set_icon(of, None);
                    self.set_color(of, None);
                    changed = true;
                }
                Action::Hide(id) => {
                    self.places.set_hidden(id, true);
                    changed = true;
                }
                Action::Show(id) => {
                    self.places.set_hidden(id, false);
                    changed = true;
                }
                Action::HideGroup(kind) => {
                    self.places.set_group_hidden(kind, true);
                    changed = true;
                }
                Action::ShowGroup(kind) => {
                    self.places.set_group_hidden(kind, false);
                    changed = true;
                }
                Action::ShowAll => {
                    self.places.show_all();
                    changed = true;
                }
                Action::Remove(id) => changed |= self.places.remove(id),
                Action::AddFolder(kind, path) => {
                    changed |= self.add_folder(kind, path, &mut events);
                }
                Action::AddFolders(kind, paths) => {
                    for path in paths {
                        changed |= self.add_folder(kind, path, &mut events);
                    }
                }
                Action::Mount(device) => events.push(SideEvent::Mount(device)),
                Action::Unmount { volume, eject } => {
                    events.push(SideEvent::Unmount { volume, eject });
                }
                Action::AddSeparator(kind) => {
                    self.places.add_separator(kind);
                    changed = true;
                }
                Action::Move { id, kind, index } => {
                    // The index counts the entry itself if it is in the same group and before.
                    let before = self.index_of(kind, id).is_some_and(|from| from < index);
                    let index = if before { index - 1 } else { index };
                    changed |= self.places.move_entry(id, kind, index);
                }
            }
        }
        if changed {
            self.mark_changed();
        }
        events
    }

    fn add_folder(&mut self, kind: Kind, path: PathBuf, events: &mut Vec<SideEvent>) -> bool {
        if self.places.add_folder(kind, path.clone(), None) {
            return true;
        }
        events.push(SideEvent::Message(tf(
            "places.already",
            &[("name", &folder_title(&path))],
        )));
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sidebar() -> Sidebar {
        Sidebar::new(
            Places::default(),
            UserDirs::parse(Path::new("/home/x"), ""),
            None,
            false,
        )
    }

    fn favorites(s: &Sidebar) -> Vec<(u64, PathBuf)> {
        s.places
            .groups()
            .iter()
            .filter(|g| g.kind == Kind::Favorites)
            .flat_map(|g| g.entries.iter())
            .filter_map(|e| match &e.target {
                Some(Target::Path { path }) => Some((e.id, path.clone())),
                _ => None,
            })
            .collect()
    }

    /// Runs one frame with the sidebar in it and some input.
    fn frame(s: &mut Sidebar, ctx: &egui::Context, events: Vec<egui::Event>) -> Vec<SideEvent> {
        let mut out = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(240.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            out = s.show(ui, Some(Path::new("/home/x/Documents")));
        });
        output.textures_delta.clear();
        out
    }

    fn click(at: Pos2, button: egui::PointerButton) -> Vec<egui::Event> {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![egui::Event::PointerMoved(at), press(true), press(false)]
    }

    #[test]
    fn entries_are_named_by_the_system_unless_the_user_renamed_them() {
        let mut s = sidebar();
        let home = s.places.groups()[0].entries[0].clone();
        assert_eq!(s.name_of(&home), t("place.home"));
        s.apply(vec![Action::Rename(home.id, "Mine".into())]);
        let home = s.places.find(home.id).cloned().unwrap();
        assert_eq!(s.name_of(&home), "Mine");
        // The same text as the place's own name is no name of the user's.
        let docs = s.places.groups()[0].entries[2].clone();
        s.apply(vec![Action::Rename(
            docs.id,
            t("place.documents").to_owned(),
        )]);
        assert_eq!(s.places.find(docs.id).unwrap().label, None);
    }

    #[test]
    fn a_folder_is_a_favorite_once_and_the_user_is_told_otherwise() {
        let mut s = sidebar();
        let events = s.apply(vec![Action::AddFolder(Kind::Favorites, "/data/a".into())]);
        assert!(events.is_empty());
        let events = s.apply(vec![Action::AddFolders(
            Kind::Favorites,
            vec!["/data/a".into(), "/data/b".into()],
        )]);
        assert!(matches!(events.as_slice(), [SideEvent::Message(_)]));
        let paths: Vec<_> = favorites(&s).into_iter().map(|(_, p)| p).collect();
        assert_eq!(paths, [PathBuf::from("/data/a"), PathBuf::from("/data/b")]);
    }

    #[test]
    fn moving_down_in_the_same_group_lands_before_the_wanted_place() {
        let mut s = sidebar();
        s.apply(vec![Action::AddFolders(
            Kind::Favorites,
            vec!["/a".into(), "/b".into(), "/c".into()],
        )]);
        let ids: Vec<u64> = favorites(&s).iter().map(|(id, _)| *id).collect();
        // "a" dropped on the line before the end of the list: after "c".
        s.apply(vec![Action::Move {
            id: ids[0],
            kind: Kind::Favorites,
            index: 3,
        }]);
        let order: Vec<u64> = favorites(&s).iter().map(|(id, _)| *id).collect();
        assert_eq!(order, [ids[1], ids[2], ids[0]]);
        s.apply(vec![Action::Move {
            id: ids[0],
            kind: Kind::Favorites,
            index: 0,
        }]);
        let order: Vec<u64> = favorites(&s).iter().map(|(id, _)| *id).collect();
        assert_eq!(order, ids);
    }

    #[test]
    fn a_click_on_an_entry_goes_there_and_the_middle_button_opens_a_tab() {
        let mut s = sidebar();
        let ctx = egui::Context::default();
        // The first row is the header of the places, the second the home folder.
        let at = Pos2::new(80.0, 8.0 + ROW + ROW / 2.0);
        frame(&mut s, &ctx, Vec::new());
        let mut events = frame(&mut s, &ctx, click(at, egui::PointerButton::Primary));
        events.extend(frame(&mut s, &ctx, Vec::new()));
        assert_eq!(events, [SideEvent::Go(PathBuf::from("/home/x"))]);

        let events = frame(&mut s, &ctx, click(at, egui::PointerButton::Middle));
        assert_eq!(events, [SideEvent::NewTab(PathBuf::from("/home/x"))]);
    }

    #[test]
    fn the_entry_clicked_last_is_renamed_until_something_else_is_done() {
        let mut s = sidebar();
        let ctx = egui::Context::default();
        let at = Pos2::new(80.0, 8.0 + ROW + ROW / 2.0);
        frame(&mut s, &ctx, Vec::new());
        assert!(!s.rename_focused(), "nothing was clicked yet");
        frame(&mut s, &ctx, click(at, egui::PointerButton::Primary));
        assert!(s.rename_focused());
        let home = s.places.groups()[0].entries[0].id;
        assert_eq!(s.renaming.as_ref().map(|r| r.id), Some(home));
        // The old name is selected: what is typed takes its place.
        frame(&mut s, &ctx, Vec::new());
        frame(&mut s, &ctx, vec![egui::Event::Text("Mine".into())]);
        assert_eq!(s.renaming.as_ref().map(|r| r.text.as_str()), Some("Mine"));

        let arrow = egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut s, &ctx, vec![arrow]);
        assert!(!s.has_focus(), "a key of the list takes it away");
        s.renaming = None;

        frame(&mut s, &ctx, click(at, egui::PointerButton::Primary));
        frame(
            &mut s,
            &ctx,
            click(Pos2::new(900.0, 10.0), egui::PointerButton::Primary),
        );
        assert!(!s.has_focus(), "so does a press beside the sidebar");
    }

    #[test]
    fn a_click_on_a_header_folds_the_group_and_that_is_saved_after_a_pause() {
        let dir = std::env::temp_dir().join(format!("tablion-sidebar-{}", std::process::id()));
        #[allow(
            clippy::disallowed_methods,
            reason = "test fixture in a folder of its own in the temp folder"
        )]
        {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
        }
        let mut s = Sidebar::new(
            Places::default(),
            UserDirs::parse(Path::new("/home/x"), ""),
            Some(PlacesStore::new(&dir)),
            true,
        );
        let ctx = egui::Context::default();
        frame(&mut s, &ctx, Vec::new());
        frame(
            &mut s,
            &ctx,
            click(
                Pos2::new(60.0, 8.0 + ROW / 2.0),
                egui::PointerButton::Primary,
            ),
        );
        frame(&mut s, &ctx, Vec::new());
        assert!(!s.places.groups()[0].expanded);
        assert!(s.tick(&ctx).is_none(), "a change waits for more changes");
        std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
        let Some(SideEvent::Write { store, json }) = s.tick(&ctx) else {
            panic!("the change is written");
        };
        store.write(&json).unwrap();
        let (back, _) = store.load();
        assert!(!back.groups()[0].expanded);
        assert!(s.tick(&ctx).is_none());
    }

    #[test]
    fn the_button_of_a_heading_opens_its_menu_and_does_not_fold_the_group() {
        let mut s = sidebar();
        let ctx = egui::Context::default();
        frame(&mut s, &ctx, Vec::new());
        let at = Pos2::new(224.0, 8.0 + ROW / 2.0);
        frame(&mut s, &ctx, click(at, egui::PointerButton::Primary));
        frame(&mut s, &ctx, Vec::new());
        assert!(egui::Popup::is_any_open(&ctx));
        assert!(s.places.groups()[0].expanded);
    }

    #[test]
    fn a_hidden_group_is_shown_again_and_a_heading_takes_an_icon_of_its_own() {
        let mut s = sidebar();
        s.apply(vec![Action::HideGroup(Kind::Places)]);
        assert!(s.places.groups()[0].hidden);
        s.apply(vec![Action::ShowGroup(Kind::Places)]);
        assert!(!s.places.groups()[0].hidden);

        s.set_icon(Picked::Group(Kind::Places), Some("place.home"));
        assert_eq!(s.places.groups()[0].icon_name(), "place.home");
        s.apply(vec![Action::ResetIcon(Picked::Group(Kind::Places))]);
        assert_eq!(s.places.groups()[0].icon_name(), "place.star");
    }

    #[test]
    fn a_sidebar_that_may_not_save_never_writes() {
        let mut s = sidebar();
        s.apply(vec![Action::Toggle(Kind::Places)]);
        assert!(s.final_write().is_none());
    }

    fn volume(point: Option<&str>, device: &str, label: &str, kind: VolumeKind) -> Volume {
        Volume {
            device: Some(device.into()),
            disk: Some("/dev/sdx".into()),
            point: point.map(PathBuf::from),
            label: Some(label.into()),
            fs: "vfat".into(),
            kind,
            size: None,
        }
    }

    fn drives(s: &Sidebar) -> Vec<(String, String, bool)> {
        s.places
            .groups()
            .iter()
            .filter(|g| g.kind == Kind::Drives)
            .flat_map(|g| g.entries.iter())
            .filter(|e| !e.absent)
            .map(|e| (s.name_of(e), e.icon_name().to_owned(), e.target.is_some()))
            .collect()
    }

    #[test]
    fn drives_are_named_by_label_and_get_the_icon_of_their_kind() {
        let mut s = sidebar();
        s.set_volumes(vec![
            volume(Some("/"), "/dev/nvme0n1p2", "", VolumeKind::Root),
            volume(
                Some("/run/media/me/STICK"),
                "/dev/sdb1",
                "STICK",
                VolumeKind::Removable,
            ),
            volume(None, "/dev/sdc1", "CARD", VolumeKind::Removable),
        ]);
        assert_eq!(
            drives(&s),
            [
                (t("places.root").to_owned(), "place.drive".to_owned(), true),
                ("STICK".to_owned(), "place.usb".to_owned(), true),
                ("CARD".to_owned(), "place.usb".to_owned(), true),
            ]
        );
        // A drive is never a favorite, and cannot be removed from the list.
        let id = s.places.groups()[3].entries[1].id;
        s.apply(vec![Action::Remove(id)]);
        assert_eq!(drives(&s).len(), 3);
        s.apply(vec![Action::AddFolder(
            Kind::Favorites,
            "/run/media/me/STICK".into(),
        )]);
        assert_eq!(favorites(&s).len(), 1);
    }

    #[test]
    fn a_click_on_a_drive_that_is_not_mounted_asks_to_mount_it() {
        let mut s = sidebar();
        s.set_volumes(vec![
            volume(Some("/"), "/dev/nvme0n1p2", "", VolumeKind::Root),
            volume(None, "/dev/sdc1", "CARD", VolumeKind::Removable),
        ]);
        s.apply(vec![Action::Toggle(Kind::Places)]);
        let ctx = egui::Context::default();
        // Headers of the four groups, then the root and the card.
        let card = Pos2::new(80.0, 8.0 + 4.0 * ROW + 3.0 * 6.0 + ROW + ROW / 2.0);
        frame(&mut s, &ctx, Vec::new());
        let mut events = frame(&mut s, &ctx, click(card, egui::PointerButton::Primary));
        events.extend(frame(&mut s, &ctx, Vec::new()));
        assert_eq!(events, [SideEvent::Mount("/dev/sdc1".into())]);
    }

    #[test]
    fn a_hidden_drive_stays_hidden_when_the_list_is_made_again() {
        let mut s = sidebar();
        let list = || {
            vec![
                volume(Some("/"), "/dev/nvme0n1p2", "", VolumeKind::Root),
                volume(Some("/mnt/x"), "/dev/sdb1", "X", VolumeKind::Fixed),
            ]
        };
        s.set_volumes(list());
        let id = s.places.groups()[3].entries[1].id;
        s.apply(vec![Action::Hide(id)]);
        s.set_volumes(list());
        assert!(s.places.groups()[3].entries[1].hidden);
        s.set_volumes(vec![]);
        s.set_volumes(list());
        assert!(s.places.groups()[3].entries.iter().any(|e| e.hidden));
    }
}
