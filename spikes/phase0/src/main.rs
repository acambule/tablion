//! Phase 0: can an egui window exchange files with other programs?
//!
//! Throwaway code. Nothing that is received is ever copied, moved or deleted.

mod shared;
mod uri;
mod wayland;

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};

use shared::{Shared, Update};
use wayland::{Payload, Wayland};

const FOLDERS: [&str; 6] = [
    "Dokumente",
    "Bilder",
    "Projekte",
    "Musik",
    "Videos",
    "Archiv",
];
const ROWS: usize = 100_000;

/// Evdev codes of C, V and X.
const KEYS: [(u32, &str); 3] = [(46, "C"), (47, "V"), (45, "X")];

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Exchange,
    Rows,
}

struct App {
    shared: Shared,
    wayland: Option<Wayland>,
    files: Vec<PathBuf>,
    page: Page,
    native_on_leave: bool,
    dragging: Option<usize>,
    last_drop: String,
}

fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("tablion-phase0")
}

/// Fresh files to drag around, on a file system that knows symbolic links.
fn sample_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir.join("Ordner"))?;
    let report = dir.join("bericht.txt");
    let spaced = dir.join("Übersicht mit Leerzeichen #1.txt");
    let inside = dir.join("Ordner/inhalt.txt");
    for file in [&report, &spaced, &inside] {
        std::fs::write(file, "Testdatei für Tablion, Phase 0\n")?;
    }
    let link = dir.join("link-zu-bericht.txt");
    if std::fs::symlink_metadata(&link).is_err() {
        std::os::unix::fs::symlink("bericht.txt", &link)?;
    }
    Ok(vec![report, spaced, link, dir.join("Ordner")])
}

/// The formats file managers on KDE and GNOME understand.
fn payload(paths: &[PathBuf], cut: Option<bool>) -> Payload {
    let uris: Vec<String> = paths.iter().map(|p| uri::to_uri(p)).collect();
    let list: String = uris.iter().map(|u| format!("{u}\r\n")).collect();
    let plain: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    let plain = plain.join("\n").into_bytes();
    let mut formats = vec![
        ("text/uri-list".to_owned(), list.into_bytes()),
        ("text/plain;charset=utf-8".to_owned(), plain.clone()),
        ("text/plain".to_owned(), plain),
    ];
    if let Some(cut) = cut {
        let verb = if cut { "cut" } else { "copy" };
        formats.push((
            "x-special/gnome-copied-files".to_owned(),
            format!("{verb}\n{}", uris.join("\n")).into_bytes(),
        ));
        formats.push((
            "application/x-kde-cutselection".to_owned(),
            if cut { b"1".to_vec() } else { b"0".to_vec() },
        ));
    }
    Arc::new(formats)
}

fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(cache_dir)
        .join("tablion-phase0.sock")
}

/// Tells a running prototype to come to the front. True if there is one.
fn knock() -> bool {
    let Ok(mut stream) = UnixStream::connect(socket_path()) else {
        return false;
    };
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    let _ = stream.write_all(token.as_bytes());
    println!(
        "Eine Instanz läuft schon; Aktivierung weitergereicht (Token vorhanden: {}).",
        !token.is_empty()
    );
    true
}

fn listen(shared: Shared) {
    let path = socket_path();
    // Nobody answered on it, so it is left over.
    let _ = std::fs::remove_file(&path);
    match UnixListener::bind(&path) {
        Ok(listener) => {
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let mut token = String::new();
                    if stream.read_to_string(&mut token).is_ok() {
                        shared.update(Update::Activation(token));
                    }
                }
            });
        }
        Err(error) => shared.log(format!("Einzelinstanz: {error}")),
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let wayland_session = matches!(
            cc.display_handle().map(|h| h.as_raw()),
            Ok(RawDisplayHandle::Wayland(_))
        );
        let name = if wayland_session {
            "phase0-wayland.log"
        } else {
            "phase0-x11.log"
        };
        let log = std::fs::File::create(Path::new(env!("CARGO_MANIFEST_DIR")).join(name)).ok();
        let shared = Shared::new(cc.egui_ctx.clone(), log);

        let handles = (
            cc.display_handle().map(|h| h.as_raw()),
            cc.window_handle().map(|h| h.as_raw()),
        );
        let wayland = match handles {
            (Ok(RawDisplayHandle::Wayland(d)), Ok(RawWindowHandle::Wayland(w))) => {
                // SAFETY: both come from the live window; shut down in `on_exit`.
                let made =
                    unsafe { Wayland::new(d.display.as_ptr(), w.surface.as_ptr(), shared.clone()) };
                made.map_err(|e| shared.log(format!("Wayland: {e}"))).ok()
            }
            _ => {
                shared.log("Kein Wayland: es wirkt nur, was winit selbst liefert");
                None
            }
        };
        let files = sample_files(&cache_dir().join("testdateien")).unwrap_or_else(|e| {
            shared.log(format!("Testdateien: {e}"));
            Vec::new()
        });
        listen(shared.clone());
        Self {
            shared,
            wayland,
            files,
            page: Page::Exchange,
            native_on_leave: true,
            dragging: None,
            last_drop: String::new(),
        }
    }

    fn exchange(&mut self, ui: &mut egui::Ui) {
        let zoom = ui.ctx().zoom_factor();
        let to_ui = |(x, y): (f32, f32)| egui::pos2(x / zoom, y / zoom);
        let hover = self.shared.read(|d| d.hover).map(to_ui);
        let dropped = self.shared.read(|d| d.dropped.take());

        ui.columns(2, |columns| {
            let ui = &mut columns[0];
            ui.heading("Ablageziele");
            ui.label("Dateien von außen auf eine Zeile ziehen.");
            for folder in FOLDERS {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 34.0),
                    egui::Sense::hover(),
                );
                let target = hover.is_some_and(|p| rect.contains(p));
                let fill = if target {
                    ui.visuals().selection.bg_fill
                } else {
                    ui.visuals().faint_bg_color
                };
                ui.painter().rect_filled(rect, 4.0, fill);
                ui.painter().text(
                    rect.left_center() + egui::vec2(10.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    folder,
                    egui::FontId::proportional(15.0),
                    ui.visuals().text_color(),
                );
                if let Some((at, action)) = &dropped
                    && rect.contains(to_ui(*at))
                {
                    self.last_drop = format!("Zuletzt abgelegt auf \"{folder}\" ({action})");
                    self.shared.log(self.last_drop.clone());
                }
            }
            ui.strong(&self.last_drop);

            let ui = &mut columns[1];
            ui.heading("Testdateien");
            ui.label("Nach außen ziehen (Browser, Desktop, Dateimanager).");
            ui.checkbox(
                &mut self.native_on_leave,
                "erst beim Verlassen des Fensters an das System übergeben",
            );
            let outside = ui
                .input(|i| i.pointer.latest_pos())
                .is_some_and(|p| !ui.ctx().content_rect().contains(p));
            for (index, file) in self.files.iter().enumerate() {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                let response = ui.add(
                    egui::Button::new(name)
                        .sense(egui::Sense::click_and_drag())
                        .min_size(egui::vec2(ui.available_width(), 28.0)),
                );
                if response.drag_started() {
                    self.dragging = Some(index);
                }
            }
            if let Some(index) = self.dragging {
                if !ui.input(|i| i.pointer.primary_down()) {
                    self.dragging = None;
                } else if (outside || !self.native_on_leave)
                    && let (Some(wayland), Some(file)) = (&self.wayland, self.files.get(index))
                {
                    wayland.start_drag(payload(std::slice::from_ref(file), None));
                    self.dragging = None;
                }
            }

            ui.separator();
            ui.heading("Zwischenablage");
            ui.horizontal(|ui| {
                let copy = ui.button("Alle kopieren").clicked();
                let cut = ui.button("Alle ausschneiden").clicked();
                if (copy || cut)
                    && let Some(wayland) = &self.wayland
                {
                    wayland.set_clipboard(payload(&self.files, Some(cut)));
                }
                if ui.button("Inhalt anzeigen").clicked()
                    && let Some(wayland) = &self.wayland
                {
                    wayland.read_clipboard();
                }
            });
            ui.label("Strg+C / Strg+X kopiert bzw. schneidet aus, Strg+V zeigt den Inhalt.");
        });
    }

    fn rows(&mut self, ui: &mut egui::Ui) {
        ui.label(
            "Schriften: 日本語のファイル.txt · 中文文件 · 한글 · العربية · עברית · Ελληνικά · 📁",
        );
        ui.label(format!("{ROWS} Zeilen:"));
        let height = ui.text_style_height(&egui::TextStyle::Body);
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show_rows(ui, height, ROWS, |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        ui.label(format!("Datei {row:06}.txt"));
                        ui.label(format!("{} KB", row % 977));
                        ui.label("05.12.2026 12:00");
                    });
                }
            });
    }

    /// Reacts to Ctrl+C/X/V as seen by our own keyboard, which egui cannot swallow.
    fn shortcuts(&mut self) {
        let keys = self.shared.read(|d| std::mem::take(&mut d.ctrl_keys));
        let Some(wayland) = &self.wayland else { return };
        for key in keys {
            let Some((_, name)) = KEYS.iter().find(|(code, _)| *code == key) else {
                continue;
            };
            self.shared.log(format!("Eigene Tastatur: Strg+{name}"));
            match *name {
                "V" => wayland.read_clipboard(),
                other => wayland.set_clipboard(payload(&self.files, Some(other == "X"))),
            }
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        // The compositor took the pointer for the drag; the window never sees the release.
        if self.shared.read(|d| std::mem::take(&mut d.release_button)) {
            input.events.push(egui::Event::PointerButton {
                pos: egui::pos2(-1.0, -1.0),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            input.events.push(egui::Event::PointerGone);
        }
        for event in &input.events {
            match event {
                egui::Event::Copy => self.shared.log("egui: Event::Copy"),
                egui::Event::Cut => self.shared.log("egui: Event::Cut"),
                egui::Event::Paste(text) => self.shared.log(format!("egui: Event::Paste {text:?}")),
                _ => {}
            }
        }
        for file in &input.dropped_files {
            self.shared
                .log(format!("winit selbst: abgelegt {:?}", file.path()));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(token) = self.shared.read(|d| d.activation.take()) {
            self.shared.log(format!(
                "Zweite Instanz (Token vorhanden: {})",
                !token.is_empty()
            ));
            if let Some(wayland) = &self.wayland {
                wayland.activate(token);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // For a start check without a person: close after PHASE0_SECONDS.
        if let Some(limit) = std::env::var("PHASE0_SECONDS")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
        {
            if ctx.input(|i| i.time) > limit {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
        self.shortcuts();
        egui::Panel::top("pages").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.page, Page::Exchange, "Austausch");
                ui.selectable_value(&mut self.page, Page::Rows, "100 000 Zeilen und Schriften");
            });
        });
        egui::Panel::bottom("log")
            .resizable(true)
            .default_size(220.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let from = self.shared.read(|d| d.lines.len().saturating_sub(200));
                        for line in self.shared.read(|d| {
                            d.lines
                                .get(from..)
                                .map(<[String]>::to_vec)
                                .unwrap_or_default()
                        }) {
                            ui.monospace(line);
                        }
                    });
            });
        egui::CentralPanel::default().show(ui, |ui| match self.page {
            Page::Exchange => self.exchange(ui),
            Page::Rows => self.rows(ui),
        });
    }

    fn on_exit(&mut self) {
        if let Some(mut wayland) = self.wayland.take() {
            wayland.shutdown();
        }
        let _ = std::fs::remove_file(socket_path());
    }
}

fn main() -> eframe::Result {
    if knock() {
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Tablion – Phase 0")
            .with_app_id("tablion-phase0")
            .with_inner_size([900.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(
        "tablion-phase0",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
