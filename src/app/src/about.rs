//! The dialog "About": name and version, where Tablion keeps its files, the default file
//! manager and the license texts.

use std::path::{Path, PathBuf};

use kit_app::egui::{self, RichText, TextureHandle, TextureOptions};
use kit_app::kit_i18n::{language, lookup};
use kit_app::{t, tf};
use kit_xdg::{Catalog, Dirs};
use tablion_core::desktop::{FOLDER_TYPE, ID};

use crate::changelog::{self, Line};
use crate::identity::IDENTITY;
use crate::licenses::{COMPONENTS, Component, GROUPS};

const COPYRIGHT: &str = "2026 Antonio Cambule";
const HOMEPAGE: &str = "https://github.com/acambule/tablion";
/// The icon of the desktop theme that stands for a file manager.
const ICON_NAME: &str = "system-file-manager";
const ICON_SIZE: f32 = 190.0;
/// The icon is drawn this large once, sharp enough for a scaled screen.
const ICON_PIXELS: u32 = 384;

/// The icon at the left of the title of every dialog; drawn at twice its size.
const HEADER_ICON_PIXELS: u32 = 48;

/// Reads that icon. Runs on a task.
pub fn header_icon() -> Option<egui::ColorImage> {
    theme_icon(&Dirs::from_env(), HEADER_ICON_PIXELS)
}

/// What has to be looked up on the system.
#[derive(Debug, Default)]
pub struct Facts {
    icon: Option<egui::ColorImage>,
    /// The name of the program for folders, and whether it is Tablion.
    manager: Option<(String, bool)>,
    /// Catalog key of the label, and the file.
    files: Vec<(&'static str, PathBuf)>,
}

/// Reads the system. Call it on a task.
pub fn gather() -> Facts {
    let dirs = Dirs::from_env();
    let manager = Catalog::load(&dirs)
        .apps_for(FOLDER_TYPE)
        .first()
        .map(|app| (app.name.clone(), app.id == ID));
    let mut files = Vec::new();
    if let Some(data) = kit_settings::data_dir() {
        files.push(("about.file.places", data.join("places.json")));
    }
    let state = kit_settings::state_dir();
    if let Some(state) = &state {
        files.push(("about.file.session", state.join("workspaces.json")));
    }
    if let Some(config) = kit_settings::config_dir() {
        files.push((
            "about.file.settings",
            kit_settings::user_settings_path(&config),
        ));
    }
    if let Some(log) = state.and_then(|state| newest_log(&state.join("logs"))) {
        files.push(("about.file.log", log));
    }
    Facts {
        icon: theme_icon(&dirs, ICON_PIXELS),
        manager,
        files,
    }
}

#[allow(clippy::disallowed_methods, reason = "runs on a task")]
fn theme_icon(dirs: &Dirs, pixels: u32) -> Option<egui::ColorImage> {
    let file = kit_xdg::icon_file(dirs, &kit_xdg::icon_theme(), ICON_NAME)?;
    let svg = std::fs::read_to_string(file).ok()?;
    let raster = kit_icons::render_color(&svg, pixels).ok()?;
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [raster.size, raster.size],
        &raster.rgba,
    ))
}

/// The log of the last day; the names carry the date, so the last name is the newest.
#[allow(clippy::disallowed_methods, reason = "runs on a task")]
fn newest_log(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "log"))
        .max()
}

/// What the user clicked.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// A file or an address, to open with the program for it.
    Open(PathBuf),
    MakeDefault,
}

/// What the dialog shows.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Main,
    Licenses,
    Changelog,
}

/// The state of the dialog.
#[derive(Default)]
pub struct About {
    facts: Option<Facts>,
    icon: Option<TextureHandle>,
    page: Page,
    /// The frame the dialog was drawn last.
    drawn: Option<u64>,
}

impl About {
    /// `true` if the dialog has just been opened: the caller then has [`gather`] run again.
    pub fn opened(&mut self, ctx: &egui::Context) -> bool {
        let now = ctx.cumulative_frame_nr();
        let opened = self.drawn.is_none_or(|last| now > last + 1);
        self.drawn = Some(now);
        if opened {
            self.page = Page::Main;
        }
        opened
    }

    pub fn set_facts(&mut self, facts: Facts) {
        self.icon = None;
        self.facts = Some(facts);
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        match self.page {
            Page::Main => {}
            Page::Licenses => return self.license_view(ui),
            Page::Changelog => {
                changelog_view(ui);
                return None;
            }
        }
        let mut action = None;
        if self.icon.is_none()
            && let Some(image) = self.facts.as_ref().and_then(|f| f.icon.clone())
        {
            let texture = ui
                .ctx()
                .load_texture("about.icon", image, TextureOptions::LINEAR);
            self.icon = Some(texture);
        }

        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width(ICON_SIZE + 60.0);
                ui.vertical_centered(|ui| {
                    let size = ui.text_style_height(&egui::TextStyle::Heading) * 1.4;
                    ui.label(RichText::new(IDENTITY.name).size(size).strong());
                    ui.label(tf("welcome.version", &[("version", IDENTITY.version)]));
                    ui.add_space(16.0);
                    // The room stays free until the icon has been read.
                    let size = egui::vec2(ICON_SIZE, ICON_SIZE);
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    if let Some(icon) = &self.icon {
                        egui::Image::new((icon.id(), size)).paint_at(ui, rect);
                    }
                });
            });
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.add_space(70.0);
                ui.label(t("about.description"));
                ui.add_space(12.0);
                ui.label(RichText::new(t("about.copyright")).strong());
                ui.label(COPYRIGHT);
                ui.add_space(12.0);
                ui.label(RichText::new(t("about.links")).strong());
                if ui.link(HOMEPAGE).clicked() {
                    action = Some(Action::Open(PathBuf::from(HOMEPAGE)));
                }
                ui.add_space(12.0);
                ui.label(t("about.license"));
                ui.horizontal(|ui| {
                    if ui.add(kit_app::push_button(t("about.licenses"))).clicked() {
                        self.page = Page::Licenses;
                    }
                    if ui.add(kit_app::push_button(t("about.changelog"))).clicked() {
                        self.page = Page::Changelog;
                    }
                });
            });
        });
        ui.add_space(24.0);

        let Some(facts) = &self.facts else {
            ui.spinner();
            return action;
        };
        egui::Grid::new("about.files")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                for (label, file) in &facts.files {
                    ui.label(RichText::new(t(label)).strong());
                    if ui.link(file.display().to_string()).clicked() {
                        action = Some(Action::Open(file.clone()));
                    }
                    ui.end_row();
                }
            });
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        let (name, is_tablion) = match &facts.manager {
            Some((name, ours)) => (name.as_str(), *ours),
            None => (t("about.manager.unknown"), false),
        };
        ui.horizontal(|ui| {
            ui.label(tf("about.manager", &[("name", name)]));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = kit_app::push_button(t("about.manager.make"));
                if ui.add_enabled(!is_tablion, button).clicked() {
                    action = Some(Action::MakeDefault);
                }
            });
        });
        action
    }

    /// The buttons left of "Close": back from the license texts or the change log.
    pub fn actions(&mut self, ui: &mut egui::Ui) {
        if self.page != Page::Main && ui.add(kit_app::push_button(t("about.back"))).clicked() {
            self.page = Page::Main;
            ui.ctx().request_repaint();
        }
    }

    /// One heading per theme; it opens to its components, and each of those to its license
    /// texts.
    fn license_view(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label(RichText::new(t("about.licenses")).heading());
        ui.label(t("about.licenses.intro"));
        ui.add_space(12.0);
        let mut action = None;
        let height = list_height(ui);
        egui::ScrollArea::both()
            .id_salt("about.licenses")
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (group, (key, _)) in GROUPS.iter().enumerate() {
                    let members = || COMPONENTS.iter().filter(move |c| c.group() == group);
                    let title = format!("{} ({})", t(key), members().count());
                    egui::CollapsingHeader::new(RichText::new(title).strong())
                        .id_salt(key)
                        .show(ui, |ui| {
                            for component in members() {
                                action = component_entry(ui, component).or(action.take());
                            }
                        });
                    ui.add_space(4.0);
                }
            });
        action
    }
}

/// The room of a list below its heading.
fn list_height(ui: &egui::Ui) -> f32 {
    (ui.ctx().content_rect().height() - 260.0).clamp(120.0, 450.0)
}

/// One heading per version; the newest is open.
fn changelog_view(ui: &mut egui::Ui) {
    ui.label(RichText::new(t("about.changelog")).heading());
    ui.add_space(12.0);
    let height = list_height(ui);
    egui::ScrollArea::vertical()
        .id_salt("about.changelog")
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (n, version) in changelog::versions().iter().enumerate() {
                let title = tf("welcome.version", &[("version", version.title)]);
                egui::CollapsingHeader::new(RichText::new(title).strong())
                    .id_salt(version.title)
                    .default_open(n == 0)
                    .show(ui, |ui| {
                        for line in &version.lines {
                            match line {
                                Line::Heading(text) => {
                                    ui.add_space(8.0);
                                    ui.label(RichText::new(*text).strong());
                                }
                                Line::Change(text) => {
                                    ui.horizontal_top(|ui| {
                                        ui.label("\u{2022}");
                                        ui.add(egui::Label::new(*text).wrap());
                                    });
                                }
                                Line::Text(text) => {
                                    ui.label(*text);
                                }
                            }
                        }
                    });
                ui.add_space(4.0);
            }
        });
}

/// A component with its license, what it is for, and its texts.
fn component_entry(ui: &mut egui::Ui, component: &Component) -> Option<Action> {
    let mut action = None;
    let title = format!("{} \u{2013} {}", component.name, component.license);
    let header = egui::CollapsingHeader::new(title).id_salt(&component.name);
    let key = component.description_key();
    let description = lookup(language(), &key);
    header.show(ui, |ui| {
        if let Some(repository) = &component.repository {
            ui.label(t("about.licenses.no_text"));
            if ui.link(repository).clicked() {
                action = Some(Action::Open(PathBuf::from(repository)));
            }
        }
        for (n, text) in component.texts.iter().enumerate() {
            if n > 0 {
                ui.separator();
            }
            let text = RichText::new(text).monospace();
            ui.add(egui::Label::new(text).extend().selectable(true));
        }
    });
    if let Some(description) = description {
        ui.indent(&component.name, |ui| {
            ui.label(RichText::new(description).weak());
        });
    }
    ui.add_space(4.0);
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(
        clippy::disallowed_methods,
        reason = "test fixture in a folder of its own"
    )]
    fn the_newest_log_is_the_one_of_the_last_day() {
        let dir = std::env::temp_dir().join(format!("tablion-about-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp folder");
        for name in ["tablion.2026-12-09.log", "tablion.2026-12-11.log", "z.txt"] {
            std::fs::write(dir.join(name), "").expect("file");
        }
        assert_eq!(newest_log(&dir), Some(dir.join("tablion.2026-12-11.log")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
