//! The dialog "Properties" of an entry: what it is (General) and who may do what with it
//! (Permissions). The entry is read on a task and shown when it is there. Nothing is changed
//! while the user edits; OK and Apply hand the changes to the engine (name, permissions) and to
//! the desktop (the program that opens this type), see [`PropertiesDialog::changes`].

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kit_app::egui::{self, RichText};
use kit_app::{t, tf};
use kit_icons::{IconManager, paint_icon};
use tablion_core::properties::{Kind, Properties};

use crate::fileops::Target;
use crate::openwith::AppChoice;

/// How long after Apply the entry is read again: the engine has had time to do its work.
const RELOAD_AFTER: Duration = Duration::from_millis(700);

/// What was read of the entry and of the programs for its type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub props: Properties,
    pub mime: String,
    /// The programs for the type; the first one is the one that opens it now.
    pub apps: Vec<AppChoice>,
}

enum State {
    Loading,
    Ready(Box<Loaded>),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    General,
    Permissions,
}

/// One change the user asked for.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Mode { target: Target, mode: u32 },
    Default { mime: String, id: String },
    Rename { target: Target, new_name: String },
}

/// What the user answered.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Pending,
    Cancel,
    /// Hand the changes on; close the dialog if `close`.
    Apply {
        close: bool,
    },
}

pub struct PropertiesDialog {
    path: PathBuf,
    /// Shown, not changed (the trash).
    read_only: bool,
    state: State,
    tab: Tab,
    name: String,
    /// The permission bits being edited (`0o777`).
    mode: u32,
    /// The program chosen for the type, by its ID.
    app: Option<String>,
    /// The entry is to be read again at this time.
    reload_at: Option<Instant>,
}

fn first_id(apps: &[AppChoice]) -> Option<String> {
    apps.first().map(|a| a.id.clone())
}

impl PropertiesDialog {
    pub fn new(path: PathBuf, read_only: bool) -> Self {
        Self {
            name: String::new(),
            path,
            read_only,
            state: State::Loading,
            tab: Tab::General,
            mode: 0,
            app: None,
            reload_at: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The entry was read (or could not be). An answer for another path is old.
    pub fn loaded(&mut self, path: &Path, result: Result<Loaded, String>) {
        if path != self.path {
            return;
        }
        self.state = match result {
            Ok(loaded) => {
                self.name = loaded.props.name();
                self.mode = loaded.props.mode & 0o777;
                self.app = first_id(&loaded.apps);
                State::Ready(Box::new(loaded))
            }
            Err(e) => State::Failed(e),
        };
    }

    /// Whether the entry is to be read again now (after Apply).
    pub fn reload_due(&mut self) -> bool {
        if self.reload_at.is_some_and(|at| Instant::now() >= at) {
            self.reload_at = None;
            return true;
        }
        false
    }

    #[cfg(test)]
    pub fn edit_for_test(&mut self, name: Option<&str>, mode: Option<u32>) {
        if let Some(name) = name {
            self.name = name.to_owned();
        }
        if let Some(mode) = mode {
            self.mode = mode;
        }
    }

    fn can_change(&self) -> bool {
        !self.read_only && matches!(self.state, State::Ready(_))
    }

    /// What differs from what was read: permissions first, then the program, then the name (the
    /// path stays valid until the rename).
    pub fn changes(&self) -> Vec<Change> {
        let State::Ready(loaded) = &self.state else {
            return Vec::new();
        };
        if self.read_only {
            return Vec::new();
        }
        let props = &loaded.props;
        let target = Target {
            path: props.path.clone(),
            ident: Some(props.ident),
            is_dir: props.kind == Kind::Dir,
            name: props.name(),
        };
        let mut out = Vec::new();
        if props.kind != Kind::Link && self.mode != props.mode & 0o777 {
            out.push(Change::Mode {
                target: target.clone(),
                mode: self.mode,
            });
        }
        if let Some(id) = &self.app
            && Some(id) != first_id(&loaded.apps).as_ref()
            && props.kind != Kind::Link
        {
            out.push(Change::Default {
                mime: loaded.mime.clone(),
                id: id.clone(),
            });
        }
        let name = self.name.trim();
        if !name.is_empty() && name != props.name() {
            out.push(Change::Rename {
                target,
                new_name: name.to_owned(),
            });
        }
        out
    }

    /// After Apply: what was asked is taken as the new state, and the entry is read again soon
    /// to show what really happened.
    pub fn applied(&mut self) {
        let State::Ready(loaded) = &mut self.state else {
            return;
        };
        let new_name = self.name.trim().to_owned();
        if !new_name.is_empty()
            && let Some(parent) = loaded.props.path.parent().map(Path::to_owned)
        {
            self.path = parent.join(&new_name);
            loaded.props.path.clone_from(&self.path);
        }
        loaded.props.mode = (loaded.props.mode & !0o777) | self.mode;
        if let Some(id) = self.app.clone()
            && let Some(i) = loaded.apps.iter().position(|a| a.id == id)
        {
            let chosen = loaded.apps.remove(i);
            loaded.apps.insert(0, chosen);
        }
        self.reload_at = Some(Instant::now() + RELOAD_AFTER);
    }
}

/// The words for the three kinds of access a role can have.
fn access_text(bits: u32) -> &'static str {
    t(match bits & 7 {
        0 => "props.access.none",
        1 => "props.access.x",
        2 => "props.access.w",
        3 => "props.access.wx",
        4 => "props.access.r",
        5 => "props.access.rx",
        6 => "props.access.rw",
        _ => "props.access.rwx",
    })
}

fn kind_text(loaded: &Loaded) -> String {
    match loaded.props.kind {
        Kind::Dir => t("props.kind.folder").to_owned(),
        Kind::Link => t("props.kind.link").to_owned(),
        Kind::Other => t("props.kind.other").to_owned(),
        Kind::File => loaded.mime.clone(),
    }
}

fn when(time: Option<std::time::SystemTime>) -> String {
    time.map_or_else(
        || t("props.unavailable").to_owned(),
        kit_fileview::date_text,
    )
}

/// Width of the labels in front of the values, so that all values start in one column.
const LABEL_WIDTH: f32 = 110.0;

/// A line with a label of fixed width and what follows it.
fn labelled<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.add_sized(
            [LABEL_WIDTH, ui.spacing().interact_size.y],
            egui::Label::new(format!("{label}:")),
        );
        add(ui)
    })
    .inner
}

fn value(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(text.into()).selectable(true));
}

/// A titled box, like a group box of a form.
fn group<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.label(RichText::new(title).strong());
    egui::Frame::group(ui.style())
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            add(ui)
        })
        .inner
}

/// Width of the column with the icon.
const ICON_COLUMN: f32 = 120.0;

/// The icon of the entry, large, with its type below.
fn header_icon(ui: &mut egui::Ui, icons: &mut IconManager, loaded: &Loaded) {
    let is_dir = loaded.props.kind == Kind::Dir;
    let name = loaded.props.name();
    let icon = kit_fs::file_icon(&name, is_dir, false).icon;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ICON_COLUMN, 72.0), egui::Sense::hover());
    paint_icon(
        ui,
        icons,
        icon,
        rect.center(),
        64.0,
        ui.visuals().text_color(),
    );
    ui.add_space(6.0);
    ui.add(egui::Label::new(kind_text(loaded)).wrap().selectable(true));
}

fn general(
    ui: &mut egui::Ui,
    icons: &mut IconManager,
    d: &mut PropertiesDialog,
    loaded: &Loaded,
    enabled: bool,
) {
    let props = &loaded.props;
    ui.add_space(6.0);
    let gap = 12.0;
    let width = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(ICON_COLUMN, 0.0),
            egui::Layout::top_down(egui::Align::Center),
            |ui| header_icon(ui, icons, loaded),
        );
        ui.add_space(gap);
        let rest = (width - ICON_COLUMN - gap - ui.spacing().item_spacing.x * 2.0).max(120.0);
        ui.allocate_ui_with_layout(
            egui::vec2(rest, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(rest);
                ui.add_space(14.0);
                ui.add_enabled(
                    enabled,
                    egui::TextEdit::singleline(&mut d.name).desired_width(rest),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(props.path.display().to_string())
                            .weak()
                            .small(),
                    )
                    .selectable(true),
                );
                if let Some(target) = &props.link_target {
                    ui.label(
                        RichText::new(format!("{}: {}", t("props.link_target"), target.display()))
                            .weak()
                            .small(),
                    );
                }
            },
        );
    });
    ui.add_space(6.0);
    ui.separator();
    if props.kind != Kind::Link && props.kind != Kind::Other {
        ui.add_space(4.0);
        labelled(ui, t("props.opens_with"), |ui| {
            let chosen = d
                .app
                .as_ref()
                .and_then(|id| loaded.apps.iter().find(|a| &a.id == id));
            ui.add(egui::Label::new(chosen.map_or_else(
                || t("props.not_set").to_owned(),
                |a| a.name.clone(),
            )));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(enabled && !loaded.apps.is_empty(), |ui| {
                    ui.menu_button(t("props.change"), |ui| {
                        for app in &loaded.apps {
                            let on = d.app.as_ref() == Some(&app.id);
                            if ui.selectable_label(on, &app.name).clicked() {
                                d.app = Some(app.id.clone());
                                ui.close();
                            }
                        }
                    });
                });
            });
        });
        ui.add_space(4.0);
        ui.separator();
    }
    ui.add_space(6.0);
    ui.spacing_mut().item_spacing.y = 8.0;
    labelled(ui, t("props.size"), |ui| {
        match (props.kind, props.entries) {
            (Kind::Dir, Some(n)) => value(ui, tf("props.entries", &[("count", &n.to_string())])),
            (Kind::Dir, None) => value(ui, t("props.unavailable")),
            _ => {
                ui.add(egui::Label::new(kit_fileview::size_text(props.size)).selectable(true))
                    .on_hover_text(tf("props.bytes", &[("bytes", &props.size.to_string())]));
            }
        }
    });
    labelled(ui, t("props.created"), |ui| value(ui, when(props.created)));
    labelled(ui, t("props.modified"), |ui| {
        value(ui, when(props.modified))
    });
    labelled(ui, t("props.accessed"), |ui| {
        value(ui, when(props.accessed))
    });
}

/// The nine letters of `ls -l` for the permission bits.
fn letters(mode: u32) -> String {
    [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ]
    .into_iter()
    .map(|(bit, c)| if mode & bit != 0 { c } else { '-' })
    .collect()
}

fn permissions(ui: &mut egui::Ui, d: &mut PropertiesDialog, loaded: &Loaded, enabled: bool) {
    let props = &loaded.props;
    // A link has no permissions of its own: the ones shown are not changed.
    let enabled = enabled && props.kind != Kind::Link;
    ui.add_space(8.0);
    group(ui, t("props.access_group"), |ui| {
        for (shift, key, id) in [
            (6, "props.owner_access", "props_owner"),
            (3, "props.group_access", "props_group"),
            (0, "props.others_access", "props_others"),
        ] {
            labelled(ui, t(key), |ui| {
                let mut bits = (d.mode >> shift) & 7;
                ui.add_enabled_ui(enabled, |ui| {
                    egui::ComboBox::from_id_salt(id)
                        .width(220.0)
                        .selected_text(access_text(bits))
                        .show_ui(ui, |ui| {
                            for value in [0, 1, 2, 3, 4, 5, 6, 7] {
                                ui.selectable_value(&mut bits, value, access_text(value));
                            }
                        });
                });
                d.mode = (d.mode & !(7 << shift)) | (bits << shift);
            });
        }
        let roles: Vec<&str> = [
            (0o100, "props.role_owner"),
            (0o010, "props.role_group"),
            (0o001, "props.role_others"),
        ]
        .into_iter()
        .filter(|(bit, _)| d.mode & bit != 0)
        .map(|(_, key)| t(key))
        .collect();
        labelled(ui, t("props.execute"), |ui| {
            value(
                ui,
                if roles.is_empty() {
                    t("props.nobody").to_owned()
                } else {
                    roles.join(", ")
                },
            );
        });
        let special: Vec<&str> = [
            (0o4000, "props.setuid"),
            (0o2000, "props.setgid"),
            (0o1000, "props.sticky"),
        ]
        .into_iter()
        .filter(|(bit, _)| props.mode & bit != 0)
        .map(|(_, key)| t(key))
        .collect();
        labelled(ui, t("props.advanced"), |ui| {
            let mut text = letters(d.mode);
            if !special.is_empty() {
                text = format!("{text} ({})", special.join(", "));
            }
            ui.add(egui::Label::new(RichText::new(text).monospace()).selectable(true));
        });
    });
    ui.add_space(10.0);
    group(ui, t("props.ownership"), |ui| {
        labelled(ui, t("props.user"), |ui| value(ui, props.owner.clone()));
        labelled(ui, t("props.group"), |ui| value(ui, props.group.clone()));
    });
}

/// Draws the dialog.
pub fn show(ctx: &egui::Context, icons: &mut IconManager, d: &mut PropertiesDialog) -> Answer {
    let mut answer = Answer::Pending;
    if d.reload_at.is_some() {
        ctx.request_repaint_after(RELOAD_AFTER);
    }
    let modal = kit_app::modal(ctx, "tablion_properties").show(ctx, |ui| {
        ui.set_width(520.0);
        if kit_app::dialog_header(ui, t("props.title")) {
            answer = Answer::Cancel;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut d.tab, Tab::General, t("props.general"));
            ui.selectable_value(&mut d.tab, Tab::Permissions, t("props.permissions"));
        });
        ui.separator();
        ui.set_min_height(330.0);
        let enabled = d.can_change();
        // The state is read out first: the tabs change the edits of the dialog.
        let loaded = match &d.state {
            State::Ready(loaded) => Some(loaded.clone()),
            State::Loading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t("props.loading"));
                });
                None
            }
            State::Failed(reason) => {
                ui.label(tf("props.failed", &[("reason", reason)]));
                None
            }
        };
        if let Some(loaded) = loaded {
            match d.tab {
                Tab::General => general(ui, icons, d, &loaded, enabled),
                Tab::Permissions => permissions(ui, d, &loaded, enabled),
            }
            if d.read_only {
                ui.add_space(6.0);
                ui.label(RichText::new(t("props.read_only")).weak());
            }
        }
        let dirty = !d.changes().is_empty();
        kit_app::action_bar(ui, |ui| {
            if ui.add(kit_app::push_button(t("dialog.cancel"))).clicked() {
                answer = Answer::Cancel;
            }
            if ui
                .add_enabled(dirty, kit_app::push_button(t("props.apply")))
                .clicked()
            {
                answer = Answer::Apply { close: false };
            }
            if ui.add(kit_app::push_button(t("dialog.ok"))).clicked() {
                answer = Answer::Apply { close: true };
            }
        });
    });
    if modal.should_close() {
        answer = Answer::Cancel;
    }
    answer
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "test fixture: it writes only into a folder of its own in the temp folder"
)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    fn loaded(path: &Path) -> Loaded {
        Loaded {
            props: tablion_core::properties::read(path).expect("readable"),
            mime: "text/plain".into(),
            apps: vec![
                AppChoice {
                    id: "a.desktop".into(),
                    name: "A".into(),
                },
                AppChoice {
                    id: "b.desktop".into(),
                    name: "B".into(),
                },
            ],
        }
    }

    fn fixture(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tablion-props-ui-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("folder");
        dir
    }

    #[test]
    fn only_what_differs_is_handed_on_and_in_an_order_that_keeps_the_path_valid() {
        let dir = fixture("changes");
        let file = dir.join("f.txt");
        std::fs::write(&file, "x").expect("file");
        let mut d = PropertiesDialog::new(file.clone(), false);
        assert!(d.changes().is_empty(), "nothing before the entry is read");
        d.loaded(&file, Ok(loaded(&file)));
        assert!(d.changes().is_empty(), "nothing is changed by looking");
        d.name = "g.txt".into();
        d.mode = 0o600;
        d.app = Some("b.desktop".into());
        let changes = d.changes();
        assert!(matches!(changes[0], Change::Mode { mode: 0o600, .. }));
        assert!(
            matches!(&changes[1], Change::Default { mime, id } if mime == "text/plain" && id == "b.desktop")
        );
        assert!(matches!(&changes[2], Change::Rename { new_name, .. } if new_name == "g.txt"));
        // The same name with blanks around it is no change; an empty one neither.
        d.name = "  f.txt ".into();
        d.mode = d.mode & !0o777 | (loaded(&file).props.mode & 0o777);
        d.app = Some("a.desktop".into());
        assert!(d.changes().is_empty());
        d.name = " ".into();
        assert!(d.changes().is_empty());
        // After Apply the new state counts, and the entry is read again soon.
        d.name = "g.txt".into();
        d.applied();
        assert!(d.changes().is_empty());
        assert_eq!(d.path(), dir.join("g.txt"));
        // An answer for the old path is ignored.
        d.loaded(&file, Err("old".into()));
        assert!(matches!(d.state, State::Ready(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_trash_and_links_get_no_changes_of_what_they_cannot_have() {
        let dir = fixture("links");
        let file = dir.join("f.txt");
        std::fs::write(&file, "x").expect("file");
        let link = dir.join("l");
        symlink("f.txt", &link).expect("link");
        // The trash only shows.
        let mut d = PropertiesDialog::new(file.clone(), true);
        d.loaded(&file, Ok(loaded(&file)));
        d.name = "other".into();
        d.mode = 0o777;
        assert!(d.changes().is_empty());
        // A link has no permissions of its own and no program for its type.
        let mut d = PropertiesDialog::new(link.clone(), false);
        d.loaded(&link, Ok(loaded(&link)));
        d.mode = 0o777;
        d.app = Some("b.desktop".into());
        assert!(d.changes().is_empty());
        d.name = "l2".into();
        assert!(matches!(d.changes().as_slice(), [Change::Rename { .. }]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
