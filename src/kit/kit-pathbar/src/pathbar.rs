//! The path bar widget.

use std::path::{Path, PathBuf};

use kit_app::egui::{self, Key, Sense, Ui, vec2};
use kit_app::t;
use kit_fs::{Fs, Lists, Status};
use kit_tasks::Wake;

use crate::crumbs::{self, Crumb};

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathBarEvent {
    /// Go to this folder.
    Go(PathBuf),
}

/// So many folders fit in a menu before it scrolls.
const MENU_HEIGHT: f32 = 320.0;
const SEPARATOR: &str = "›";

pub struct PathBar {
    fs: Fs,
    lists: Lists,
    /// The text while a path is typed.
    editing: Option<String>,
    /// The text field takes the focus in the next frame.
    focus: bool,
}

impl PathBar {
    pub fn new(wake: Wake) -> Self {
        Self {
            fs: Fs::new(wake),
            lists: Lists::new(),
            editing: None,
            focus: false,
        }
    }

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Switches to typing a path, starting with `current`.
    pub fn start_editing(&mut self, current: &Path) {
        let mut text = current.display().to_string();
        if !text.ends_with('/') {
            text.push('/');
        }
        self.editing = Some(text);
        self.focus = true;
    }

    pub fn stop_editing(&mut self) {
        self.editing = None;
    }

    /// Takes in what the background threads read; `true` if the bar has to be drawn again.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        for event in self.fs.poll(256) {
            changed |= self.lists.apply(event);
        }
        changed
    }

    /// Forgets what is known of the folders, so the menus read them again.
    pub fn refresh(&mut self) {
        self.lists = Lists::new();
    }

    /// Draws the bar for `folder` in the room of `ui`.
    pub fn show(&mut self, ui: &mut Ui, folder: &Path) -> Option<PathBarEvent> {
        self.tick();
        if self.editing.is_some() {
            return self.show_edit(ui);
        }
        self.show_crumbs(ui, folder)
    }

    fn show_crumbs(&mut self, ui: &mut Ui, folder: &Path) -> Option<PathBarEvent> {
        let all = crumbs::crumbs(folder);
        let font = egui::TextStyle::Button.resolve(ui.style());
        let color = ui.visuals().text_color();
        let pad = ui.spacing().button_padding.x * 2.0 + ui.spacing().item_spacing.x;
        let measure = |text: &str| {
            ui.painter()
                .layout_no_wrap(text.to_owned(), font.clone(), color)
                .size()
                .x
        };
        let sep_width = measure(SEPARATOR) + pad;
        let widths: Vec<f32> = all
            .iter()
            .map(|c| measure(&c.label) + pad + sep_width)
            .collect();
        let hidden = crumbs::hidden_count(&widths, sep_width + pad, ui.available_width());

        let mut event = None;
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if hidden > 0 {
                let (earlier, _) = all.split_at(hidden);
                ui.menu_button("…", |ui| {
                    ui.label(t("pathbar.more"));
                    ui.separator();
                    for c in earlier {
                        if ui.button(&c.label).clicked() {
                            event = Some(PathBarEvent::Go(c.path.clone()));
                            ui.close();
                        }
                    }
                });
            }
            for crumb in all.iter().skip(hidden) {
                if ui.button(&crumb.label).clicked() {
                    event = Some(PathBarEvent::Go(crumb.path.clone()));
                }
                if let Some(go) = self.folder_menu(ui, crumb) {
                    event = Some(go);
                }
            }
            // The room behind the crumbs: a click there starts typing.
            let rest = ui.available_size_before_wrap();
            ui.allocate_response(vec2(rest.x.max(0.0), rest.y), Sense::click())
        });
        if event.is_none() && row.inner.clicked() {
            self.start_editing(folder);
        }
        event
    }

    /// The `›` after a crumb, with the subfolders of that crumb's folder in its menu.
    fn folder_menu(&mut self, ui: &mut Ui, crumb: &Crumb) -> Option<PathBarEvent> {
        let mut event = None;
        let Self { fs, lists, .. } = self;
        ui.menu_button(SEPARATOR, |ui| {
            lists.request(fs, &crumb.path);
            let Some(slot) = lists.get(&crumb.path) else {
                return;
            };
            let mut shown = 0;
            egui::ScrollArea::vertical()
                .max_height(MENU_HEIGHT)
                .show(ui, |ui| {
                    for entry in slot.folders() {
                        shown += 1;
                        if ui.button(&entry.label).clicked() {
                            event = Some(PathBarEvent::Go(crumb.path.join(&entry.name)));
                            ui.close();
                        }
                    }
                });
            if shown == 0 {
                let text = match slot.status {
                    Status::Loading => "pathbar.loading",
                    Status::Failed => "pathbar.failed",
                    _ => "pathbar.no_folders",
                };
                ui.weak(t(text));
            }
        });
        event
    }

    fn show_edit(&mut self, ui: &mut Ui) -> Option<PathBarEvent> {
        let mut text = self.editing.take()?;
        let mut keep = true;
        let mut event = None;

        // Look at the folder that is being typed in, so there is something to complete.
        let typed = crumbs::split_typed(&text);
        if let Some((dir, _)) = &typed {
            self.lists.request(&mut self.fs, dir);
        }
        let candidates: Vec<String> = typed
            .as_ref()
            .and_then(|(dir, prefix)| {
                let slot = self.lists.get(dir)?;
                let names = slot.folders().map(|e| e.label.as_str());
                Some(crumbs::matching(names, prefix))
            })
            .map(|names| names.into_iter().map(str::to_owned).collect())
            .unwrap_or_default();

        let id = ui.id().with("pathbar-edit");
        // Tab and Escape belong to the field, not to the focus change.
        let filter = egui::EventFilter {
            tab: true,
            escape: true,
            ..Default::default()
        };
        let output = egui::TextEdit::singleline(&mut text)
            .id(id)
            .hint_text(t("pathbar.hint"))
            .desired_width(f32::INFINITY)
            .event_filter(filter)
            .show(ui);
        let response = output.response;
        if self.focus {
            response.request_focus();
            self.focus = false;
        }

        // A single-line field gives up the focus on Enter, so Enter is seen as the loss of it.
        let (tab, enter, escape) = ui.input(|i| {
            (
                i.key_pressed(Key::Tab),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::Escape),
            )
        });
        if response.lost_focus() && enter {
            let path = PathBuf::from(text.trim());
            if path.is_absolute() {
                event = Some(PathBarEvent::Go(path));
            }
            keep = false;
        } else if response.has_focus() && tab {
            if let Some((dir, _)) = &typed {
                let names: Vec<&str> = candidates.iter().map(String::as_str).collect();
                text = match names.as_slice() {
                    [only] => format!("{}{}/", dir.display(), only),
                    _ => format!("{}{}", dir.display(), crumbs::common_prefix(&names)),
                };
                self.focus = true;
            }
        } else if (response.has_focus() && escape) || response.lost_focus() {
            keep = false;
        }

        // The candidates under the field; a click takes one.
        if let (true, Some((dir, _))) = (keep, &typed) {
            for name in candidates.iter().take(12) {
                if ui.selectable_label(false, name).clicked() {
                    text = format!("{}{}/", dir.display(), name);
                    self.focus = true;
                }
            }
        }

        if keep {
            self.editing = Some(text);
        }
        event
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use kit_app::egui::{Event, Modifiers, RawInput, Rect, pos2};

    use super::*;

    fn frame(
        ctx: &egui::Context,
        bar: &mut PathBar,
        folder: &Path,
        keys: &[Key],
    ) -> Option<PathBarEvent> {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 200.0))),
            ..Default::default()
        };
        for key in keys {
            input.events.push(Event::Key {
                key: *key,
                physical_key: Some(*key),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
        let mut event = None;
        let mut out = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                event = event.take().or(bar.show(ui, folder));
            });
        });
        out.textures_delta.clear();
        event
    }

    #[test]
    fn typing_a_path_and_pressing_enter_goes_there() {
        let ctx = egui::Context::default();
        let mut bar = PathBar::new(Arc::new(|| {}));
        let folder = Path::new("/usr/share");
        assert!(!bar.is_editing());
        bar.start_editing(folder);
        assert!(bar.is_editing());
        frame(&ctx, &mut bar, folder, &[]);
        frame(&ctx, &mut bar, folder, &[]);
        let event = frame(&ctx, &mut bar, folder, &[Key::Enter]);
        assert_eq!(event, Some(PathBarEvent::Go(PathBuf::from("/usr/share/"))));
        assert!(!bar.is_editing());
    }

    #[test]
    fn escape_stops_typing_without_going_anywhere() {
        let ctx = egui::Context::default();
        let mut bar = PathBar::new(Arc::new(|| {}));
        let folder = Path::new("/usr");
        bar.start_editing(folder);
        frame(&ctx, &mut bar, folder, &[]);
        frame(&ctx, &mut bar, folder, &[]);
        assert_eq!(frame(&ctx, &mut bar, folder, &[Key::Escape]), None);
        assert!(!bar.is_editing());
        // The crumbs are drawn again without trouble.
        assert_eq!(frame(&ctx, &mut bar, folder, &[]), None);
    }
}
