//! The path bar widget.

use std::path::{Path, PathBuf};

use kit_app::egui::{self, Key, Sense, Ui, vec2};
use kit_app::t;
use kit_fs::{Fs, Lists, Status};
use kit_icons::{BUTTON, IconManager, icon_button, paint_icon};
use kit_tasks::Wake;

use crate::crumbs::{self, Crumb};

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathBarEvent {
    /// Go to this folder.
    Go(PathBuf),
}

/// The place a typed text names: an absolute path, or the trash (`trash:///`, `trash:/`).
pub(crate) fn typed_path(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    if matches!(text, "trash:" | "trash:/" | "trash://" | "trash:///") {
        return Some(kit_fs::trash::location());
    }
    let path = PathBuf::from(text);
    path.is_absolute().then_some(path)
}

/// So many folders fit in a menu before it scrolls.
const MENU_HEIGHT: f32 = 320.0;
const SEPARATOR: &str = "›";
/// So many candidates are listed under the field.
const MAX_CANDIDATES: usize = 12;

pub struct PathBar {
    fs: Fs,
    lists: Lists,
    /// The text while a path is typed.
    editing: Option<String>,
    /// The text field takes the focus in the next frame.
    focus: bool,
    /// The candidate chosen with the arrow keys.
    pick: Option<usize>,
}

impl PathBar {
    pub fn new(wake: Wake) -> Self {
        Self {
            fs: Fs::new(wake),
            lists: Lists::new(),
            editing: None,
            focus: false,
            pick: None,
        }
    }

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// The text being typed, while there is one.
    pub fn text(&self) -> Option<&str> {
        self.editing.as_deref()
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

    /// Draws the bar for `folder` over the whole width of `ui`.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        icons: &mut IconManager,
        folder: &Path,
    ) -> Option<PathBarEvent> {
        self.tick();
        let width = ui.available_width();
        let visuals = ui.visuals();
        let frame = egui::Frame::new()
            .fill(visuals.extreme_bg_color)
            .stroke(visuals.widgets.noninteractive.bg_stroke)
            .corner_radius(4.0)
            .inner_margin(egui::Margin::symmetric(4, 1));
        frame
            .show(ui, |ui| {
                // The frame takes what is left of the line, less its own margins.
                ui.set_min_width((width - 10.0).max(0.0));
                ui.set_min_height(BUTTON);
                if self.editing.is_some() {
                    self.show_edit(ui, icons)
                } else {
                    self.show_crumbs(ui, icons, folder)
                }
            })
            .inner
    }

    fn show_crumbs(
        &mut self,
        ui: &mut Ui,
        icons: &mut IconManager,
        folder: &Path,
    ) -> Option<PathBarEvent> {
        // The trash is a place of its own, not a folder with parents and subfolders.
        let trash = kit_fs::trash::is_location(folder);
        let mut all = crumbs::crumbs(folder);
        if trash {
            all = vec![Crumb {
                label: t("pathbar.trash").to_owned(),
                path: folder.to_owned(),
            }];
        }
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
        let room = ui.available_width() - BUTTON - ui.spacing().item_spacing.x;
        let hidden = crumbs::hidden_count(&widths, sep_width + pad, room);

        let mut event = None;
        let mut edit = false;
        ui.horizontal(|ui| {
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
            if trash {
                let (rect, _) = ui.allocate_exact_size(vec2(BUTTON, BUTTON), Sense::hover());
                let color = ui.visuals().text_color();
                paint_icon(ui, icons, "trash", rect.center(), 14.0, color);
            }
            for crumb in all.iter().skip(hidden) {
                let button = ui.button(&crumb.label);
                if !trash {
                    drop_target(ui, &button, crumb);
                }
                if button.clicked() {
                    event = Some(PathBarEvent::Go(crumb.path.clone()));
                }
                button.on_hover_text(crumb.path.display().to_string());
                if trash {
                    continue;
                }
                if let Some(go) = self.folder_menu(ui, crumb) {
                    event = Some(go);
                }
            }
            // The room behind the crumbs: a click there starts typing.
            let rest = (ui.available_width() - BUTTON).max(0.0);
            let behind = ui.allocate_response(vec2(rest, BUTTON), Sense::click());
            edit = behind.clicked();
            if icon_button(ui, icons, "path.edit", t("pathbar.edit"), true, false).clicked() {
                edit = true;
            }
        });
        if event.is_none() && edit {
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

    fn show_edit(&mut self, ui: &mut Ui, icons: &mut IconManager) -> Option<PathBarEvent> {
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
        if self.pick.is_some_and(|p| p >= candidates.len()) {
            self.pick = None;
        }
        // The arrows choose among the candidates and do not move the cursor.
        if !candidates.is_empty() {
            let (down, up) = ui.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                )
            });
            let last = candidates.len().min(MAX_CANDIDATES) - 1;
            if down {
                self.pick = Some(self.pick.map_or(0, |p| (p + 1).min(last)));
            } else if up {
                self.pick = self.pick.and_then(|p| p.checked_sub(1));
            }
        }

        let id = ui.id().with("pathbar-edit");
        // Tab and Escape belong to the field, not to the focus change.
        let filter = egui::EventFilter {
            tab: true,
            escape: true,
            horizontal_arrows: true,
            vertical_arrows: true,
        };
        let mut field = None;
        ui.horizontal(|ui| {
            let width =
                (ui.available_width() - 2.0 * BUTTON - 2.0 * ui.spacing().item_spacing.x).max(40.0);
            let output = egui::TextEdit::singleline(&mut text)
                .id(id)
                .hint_text(t("pathbar.hint"))
                .desired_width(width)
                .frame(egui::Frame::NONE)
                .event_filter(filter)
                .show(ui);
            field = Some(output.response);
            if icon_button(ui, icons, "path.accept", t("pathbar.accept"), true, false).clicked() {
                if let Some(path) = typed_path(&text) {
                    event = Some(PathBarEvent::Go(path));
                }
                keep = false;
            }
            if icon_button(ui, icons, "close", t("pathbar.cancel"), true, false).clicked() {
                keep = false;
            }
        });
        let Some(response) = field else {
            return event;
        };
        if self.focus {
            response.request_focus();
            self.focus = false;
        }

        let chosen = self
            .pick
            .and_then(|p| candidates.get(p))
            .zip(typed.as_ref());
        // A single-line field gives up the focus on Enter, so Enter is seen as the loss of it.
        let (tab, enter, escape) = ui.input(|i| {
            (
                i.key_pressed(Key::Tab),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::Escape),
            )
        });
        if response.lost_focus() && enter {
            if let Some((name, (dir, _))) = chosen {
                // Enter on a candidate takes it and keeps typing.
                text = format!("{}{}/", dir.display(), name);
                self.pick = None;
                self.focus = true;
            } else {
                if let Some(path) = typed_path(&text) {
                    event = Some(PathBarEvent::Go(path));
                }
                keep = false;
            }
        } else if response.has_focus() && tab {
            if let Some((name, (dir, _))) = chosen {
                text = format!("{}{}/", dir.display(), name);
                self.pick = None;
                self.focus = true;
            } else if let Some((dir, _)) = &typed {
                let names: Vec<&str> = candidates.iter().map(String::as_str).collect();
                text = match names.as_slice() {
                    [only] => format!("{}{}/", dir.display(), only),
                    _ => format!("{}{}", dir.display(), crumbs::common_prefix(&names)),
                };
                self.focus = true;
            }
        } else if (response.has_focus() && escape) || (response.lost_focus() && !keep_focus(ui)) {
            keep = false;
        }

        // The candidates float under the field; a click takes one.
        if let (true, Some((dir, _))) = (keep, &typed)
            && !candidates.is_empty()
        {
            let at = response.rect.left_bottom() + vec2(0.0, 2.0);
            let width = response.rect.width().max(200.0);
            egui::Area::new(id.with("candidates"))
                .order(egui::Order::Foreground)
                .fixed_pos(at)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(width);
                        for (i, name) in candidates.iter().take(MAX_CANDIDATES).enumerate() {
                            if ui.selectable_label(self.pick == Some(i), name).clicked() {
                                text = format!("{}{}/", dir.display(), name);
                                self.pick = None;
                                self.focus = true;
                            }
                        }
                    });
                });
        }

        if keep {
            self.editing = Some(text);
        } else {
            self.pick = None;
        }
        event
    }
}

/// Whether the pointer is pressed on something that is not the field, so that clicking a
/// candidate does not end the typing before the click is seen.
/// While files are dragged, a crumb takes them into its folder.
fn drop_target(ui: &Ui, button: &egui::Response, crumb: &Crumb) {
    let ctx = ui.ctx();
    if !kit_dnd::is_active(ctx) {
        return;
    }
    let over = kit_dnd::pointer(ctx).is_some_and(|p| button.rect.contains(p));
    if !over {
        return;
    }
    let ok = kit_dnd::offer(
        ctx,
        kit_dnd::Offer {
            folder: crumb.path.clone(),
            label: crumb.label.clone(),
            device: None,
        },
    );
    let accent = if ok {
        ui.visuals().selection.bg_fill
    } else {
        egui::Color32::from_rgb(0xd9, 0x53, 0x4f)
    };
    ui.painter()
        .rect_filled(button.rect, 4.0, accent.gamma_multiply(0.35));
    ui.painter().rect_stroke(
        button.rect,
        4.0,
        egui::Stroke::new(1.5, accent),
        egui::StrokeKind::Inside,
    );
}

fn keep_focus(ui: &Ui) -> bool {
    ui.input(|i| i.pointer.any_down())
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
                event = event
                    .take()
                    .or(bar.show(ui, &mut IconManager::new(), folder));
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

    #[test]
    fn the_arrows_choose_a_candidate_and_enter_takes_it() {
        let dir = std::env::temp_dir().join(format!("kit-pathbar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("alpha")).unwrap();
        std::fs::create_dir_all(dir.join("beta")).unwrap();
        let ctx = egui::Context::default();
        let mut bar = PathBar::new(Arc::new(|| {}));
        bar.start_editing(&dir);
        // Until the folder has been read and the field has the focus.
        for n in 0..200 {
            frame(&ctx, &mut bar, &dir, &[]);
            assert!(bar.is_editing(), "ended at frame {n}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        frame(&ctx, &mut bar, &dir, &[Key::ArrowDown]);
        frame(&ctx, &mut bar, &dir, &[Key::ArrowDown]);
        let event = frame(&ctx, &mut bar, &dir, &[Key::Enter]);
        let expected = format!("{}/beta/", dir.display());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(event, None, "Enter on a candidate does not leave");
        assert_eq!(bar.text(), Some(expected.as_str()));
    }

    #[test]
    fn typed_text_names_a_path_or_the_trash() {
        assert_eq!(typed_path(" /home/a "), Some(PathBuf::from("/home/a")));
        assert_eq!(typed_path("relative/path"), None);
        assert_eq!(typed_path(""), None);
        for spelling in ["trash:", "trash:/", "trash:///", " trash:/// "] {
            assert_eq!(typed_path(spelling), Some(kit_fs::trash::location()));
        }
    }
}
