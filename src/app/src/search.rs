//! The name search of a pane: a bar above the list and the hits in place of the folder. The walk
//! runs in a background task (`tablion_core::search`); this module only starts it, takes in the
//! batches of hits and draws them. Hits are kept by path, never by line number (rule R2), and
//! the answers of an older search are dropped (rule R3).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use kit_app::egui::{self, Align2, Key, Sense, Ui, pos2, vec2};
use kit_app::{t, tf};
use kit_icons::{BUTTON, IconManager, icon_button, paint_icon};
use kit_tasks::{Event, Outcome, Spec, Stop, TaskHandle, TaskId, Tasks, Wake};
use tablion_core::search::{Hit, MAX_HITS, Query, Summary};

/// Batches taken in per frame.
const EVENTS_PER_FRAME: usize = 64;

/// What a search task reports.
enum Msg {
    Hits(Vec<Hit>),
    Done(Summary),
}

/// How the search stands.
enum State {
    /// Nothing started yet.
    Idle,
    Running,
    Done(Summary),
    Cancelled,
    Failed(String),
}

/// What the search asks of the pane.
#[derive(Debug, PartialEq, Eq)]
pub enum SearchEvent {
    /// Close the search.
    Close,
    /// Open these hits: a folder is entered, a file is opened with its program.
    Open(Vec<Hit>),
    /// Show this hit in its folder.
    Reveal(PathBuf),
    /// Put these paths on the clipboard.
    CopyPaths(Vec<PathBuf>),
}

pub struct SearchView {
    /// What is typed.
    pub text: String,
    tasks: Tasks<Msg>,
    handle: Option<TaskHandle>,
    current: Option<TaskId>,
    /// The folder the hits were searched in.
    root: PathBuf,
    hits: Vec<Hit>,
    selected: HashSet<PathBuf>,
    anchor: Option<PathBuf>,
    /// The hit the arrow keys move from.
    cursor: Option<PathBuf>,
    state: State,
    /// The text field is to take the keyboard.
    focus_text: bool,
    /// The list of hits has the keyboard (arrows, Enter).
    list_active: bool,
}

impl Drop for SearchView {
    fn drop(&mut self) {
        if let Some(handle) = &self.handle {
            handle.cancel();
        }
    }
}

impl SearchView {
    pub fn new(wake: Wake, root: PathBuf) -> Self {
        Self {
            text: String::new(),
            tasks: Tasks::new(wake),
            handle: None,
            current: None,
            root,
            hits: Vec::new(),
            selected: HashSet::new(),
            anchor: None,
            cursor: None,
            state: State::Idle,
            focus_text: true,
            list_active: false,
        }
    }

    /// Gives the text field the keyboard again.
    pub fn focus(&mut self) {
        self.focus_text = true;
    }

    pub fn running(&self) -> bool {
        matches!(self.state, State::Running)
    }

    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    #[cfg(test)]
    pub fn select_for_test(&mut self, path: &Path) {
        self.selected.insert(path.to_owned());
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    /// The selected hits in the order of the list.
    pub fn selected_hits(&self) -> Vec<Hit> {
        self.hits
            .iter()
            .filter(|h| self.selected.contains(&h.path))
            .cloned()
            .collect()
    }

    /// Starts searching `self.text` in `root`; a search that is running is cancelled first.
    pub fn start(&mut self, root: PathBuf, hidden: bool) {
        self.cancel();
        self.hits.clear();
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.root = root.clone();
        if self.text.trim().is_empty() {
            self.state = State::Idle;
            return;
        }
        let query = Query {
            root,
            text: self.text.clone(),
            hidden,
        };
        let handle = self.tasks.spawn(Spec::lane("search"), move |job| {
            let found = tablion_core::search::run(&query, &|| job.is_cancelled(), &mut |batch| {
                job.send(Msg::Hits(batch));
            });
            match found {
                Ok(summary) => {
                    job.send(Msg::Done(summary));
                    Ok(())
                }
                Err(_) => Err(Stop::Cancelled),
            }
        });
        self.current = Some(handle.id());
        self.handle = Some(handle);
        self.state = State::Running;
        self.list_active = false;
    }

    /// Stops a running search; the hits found so far stay.
    pub fn cancel(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.cancel();
        }
        if self.running() {
            self.state = State::Cancelled;
        }
        // Whatever the old task still reports is of no use.
        self.current = None;
    }

    /// Takes in what the task reported. Call it once per frame.
    pub fn tick(&mut self) {
        for event in self.tasks.poll(EVENTS_PER_FRAME) {
            match event {
                Event::Message { id, message } if Some(id) == self.current => match message {
                    Msg::Hits(batch) => self.hits.extend(batch),
                    Msg::Done(summary) => self.state = State::Done(summary),
                },
                Event::Finished { id, outcome } if Some(id) == self.current => {
                    self.handle = None;
                    match outcome {
                        Outcome::Done => {}
                        Outcome::Cancelled => self.state = State::Cancelled,
                        Outcome::Failed(reason)
                        | Outcome::Panicked(reason)
                        | Outcome::Rejected(reason) => self.state = State::Failed(reason),
                        Outcome::TimedOut => self.state = State::Failed(String::new()),
                    }
                    if self.running() {
                        self.state = State::Cancelled;
                    }
                }
                _ => {}
            }
        }
    }

    /// The line under the text field.
    fn status(&self) -> String {
        let count = self.hits.len().to_string();
        match &self.state {
            State::Idle => t("search.idle").to_owned(),
            State::Running => tf("search.running", &[("count", &count)]),
            State::Cancelled => tf("search.cancelled", &[("count", &count)]),
            State::Failed(reason) => tf("search.failed", &[("reason", reason)]),
            State::Done(summary) => {
                let mut text = if self.hits.is_empty() {
                    t("search.none").to_owned()
                } else {
                    tf(
                        "search.done",
                        &[("count", &count), ("visited", &summary.visited.to_string())],
                    )
                };
                if summary.limited {
                    text += &format!(
                        " · {}",
                        tf("search.limited", &[("max", &MAX_HITS.to_string())])
                    );
                }
                if summary.unreadable_count > 0 {
                    text += &format!(
                        " · {}",
                        tf(
                            "search.unreadable",
                            &[("count", &summary.unreadable_count.to_string())]
                        )
                    );
                }
                text
            }
        }
    }

    /// The folders that could not be read, for the tip of the status line.
    fn unreadable_tip(&self) -> Option<String> {
        let State::Done(summary) = &self.state else {
            return None;
        };
        if summary.unreadable.is_empty() {
            return None;
        }
        let lines: Vec<String> = summary
            .unreadable
            .iter()
            .map(|(path, reason)| format!("{}: {reason}", path.display()))
            .collect();
        Some(lines.join("\n"))
    }

    /// Draws the bar and the hits. `folder` and `hidden` say where and how a new search looks.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        icons: &mut IconManager,
        folder: &Path,
        hidden: bool,
    ) -> Vec<SearchEvent> {
        let mut out = Vec::new();
        let mut start = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = (ui.available_width() - 2.0 * (BUTTON + 70.0)).max(120.0);
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.text)
                    .hint_text(t("search.hint"))
                    .desired_width(width),
            );
            if std::mem::take(&mut self.focus_text) {
                field.request_focus();
            }
            if field.has_focus() {
                self.list_active = false;
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                start = true;
            }
            if (field.has_focus() || field.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape))
            {
                out.push(SearchEvent::Close);
            }
            if self.running() {
                if ui.button(t("search.stop")).clicked() {
                    self.cancel();
                }
            } else if ui.button(t("search.start")).clicked() {
                start = true;
            }
            if icon_button(ui, icons, "tab.close", t("search.close"), true, false).clicked() {
                out.push(SearchEvent::Close);
            }
        });
        if start {
            self.start(folder.to_owned(), hidden);
            self.list_active = false;
        }
        ui.horizontal(|ui| {
            if self.running() {
                ui.spinner();
            }
            let label = ui.label(egui::RichText::new(self.status()).weak());
            if let Some(tip) = self.unreadable_tip() {
                label.on_hover_text(tip);
            }
        });
        ui.separator();
        self.list(ui, icons, &mut out);
        out
    }

    fn list(&mut self, ui: &mut Ui, icons: &mut IconManager, out: &mut Vec<SearchEvent>) {
        let row_height = ui.text_style_height(&egui::TextStyle::Body) + 8.0;
        let full = ui.available_rect_before_wrap();
        let modifiers = ui.input(|i| i.modifiers);
        // A press outside of the hits gives the keyboard back.
        let pressed = ui.input(|i| i.pointer.any_pressed());
        if pressed
            && ui
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !full.contains(p))
        {
            self.list_active = false;
        }
        // What a click did in this frame: which hit, and with which keys.
        let mut clicked: Option<(PathBuf, bool)> = None;
        let mut opened: Option<Hit> = None;
        let mut touched = false;
        let count = self.hits.len();
        let name_width = (full.width() * 0.4).clamp(120.0, 420.0);
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, row_height, count, |ui, range| {
                for hit in self.hits.get(range).unwrap_or_default() {
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(ui.available_width(), row_height),
                        Sense::click(),
                    );
                    let selected = self.selected.contains(&hit.path);
                    let visuals = ui.visuals();
                    let color = if selected {
                        visuals.selection.bg_fill
                    } else if response.hovered() {
                        visuals.widgets.hovered.weak_bg_fill
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let (text_color, weak) = if selected {
                        (
                            visuals.selection.stroke.color,
                            visuals.selection.stroke.color,
                        )
                    } else {
                        (visuals.text_color(), visuals.weak_text_color())
                    };
                    let painter = ui.painter();
                    painter.rect_filled(rect, 2.0, color);
                    let name = hit
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let icon = kit_fs::file_icon(&name, hit.is_dir, false);
                    let cy = rect.center().y;
                    paint_icon(
                        ui,
                        icons,
                        icon.icon,
                        pos2(rect.min.x + 14.0, cy),
                        16.0,
                        text_color,
                    );
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let name_rect = egui::Rect::from_min_max(
                        pos2(rect.min.x + 28.0, rect.min.y),
                        pos2(rect.min.x + name_width, rect.max.y),
                    );
                    ui.painter().with_clip_rect(name_rect).text(
                        pos2(name_rect.min.x, cy),
                        Align2::LEFT_CENTER,
                        &name,
                        font.clone(),
                        text_color,
                    );
                    let place_rect = egui::Rect::from_min_max(
                        pos2(rect.min.x + name_width + 8.0, rect.min.y),
                        rect.max,
                    );
                    ui.painter().with_clip_rect(place_rect).text(
                        pos2(place_rect.min.x, cy),
                        Align2::LEFT_CENTER,
                        place_of(&self.root, &hit.path),
                        font,
                        weak,
                    );
                    if response.clicked() || response.secondary_clicked() {
                        touched = true;
                        let keep = response.secondary_clicked() && selected;
                        if !keep {
                            clicked = Some((hit.path.clone(), response.secondary_clicked()));
                        }
                    }
                    if response.double_clicked() {
                        opened = Some(hit.clone());
                    }
                    response.context_menu(|ui| {
                        if ui.button(t("search.open")).clicked() {
                            out.push(SearchEvent::Open(self.selected_hits_or(hit)));
                            ui.close();
                        }
                        if ui.button(t("search.reveal")).clicked() {
                            out.push(SearchEvent::Reveal(hit.path.clone()));
                            ui.close();
                        }
                        if ui.button(t("command.file.copyPath")).clicked() {
                            let paths = self
                                .selected_hits_or(hit)
                                .into_iter()
                                .map(|h| h.path)
                                .collect();
                            out.push(SearchEvent::CopyPaths(paths));
                            ui.close();
                        }
                    });
                }
            });
        if touched {
            self.list_active = true;
        }
        if let Some((path, secondary)) = clicked {
            self.click(path, modifiers, secondary);
        }
        if let Some(hit) = opened {
            out.push(SearchEvent::Open(vec![hit]));
        }
        self.keys(ui, out);
    }

    /// The selection if the hit is in it, else the hit alone.
    fn selected_hits_or(&self, hit: &Hit) -> Vec<Hit> {
        if self.selected.contains(&hit.path) {
            self.selected_hits()
        } else {
            vec![hit.clone()]
        }
    }

    /// A click on a hit: plain selects it alone, Ctrl toggles, Shift selects the way from the
    /// anchor. A right click on a hit outside of the selection selects it alone.
    fn click(&mut self, path: PathBuf, modifiers: egui::Modifiers, secondary: bool) {
        self.cursor = Some(path.clone());
        if secondary || !(modifiers.command || modifiers.shift) {
            self.selected.clear();
            self.selected.insert(path.clone());
            self.anchor = Some(path);
        } else if modifiers.shift {
            let find = |p: &PathBuf| self.hits.iter().position(|h| &h.path == p);
            let from = self.anchor.as_ref().and_then(find).or_else(|| find(&path));
            let to = find(&path);
            if let (Some(from), Some(to)) = (from, to) {
                let (low, high) = (from.min(to), from.max(to));
                self.selected = self
                    .hits
                    .get(low..=high)
                    .unwrap_or_default()
                    .iter()
                    .map(|h| h.path.clone())
                    .collect();
            }
        } else {
            if !self.selected.remove(&path) {
                self.selected.insert(path.clone());
            }
            self.anchor = Some(path);
        }
    }

    /// Arrows, Home, End, Enter and Ctrl+A in the list; Escape closes the search.
    fn keys(&mut self, ui: &Ui, out: &mut Vec<SearchEvent>) {
        if !self.list_active {
            return;
        }
        let (up, down, home, end, enter, all, escape, shift) = ui.input(|i| {
            (
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
                i.key_pressed(Key::Enter),
                i.modifiers.command && i.key_pressed(Key::A),
                i.key_pressed(Key::Escape),
                i.modifiers.shift,
            )
        });
        if escape {
            out.push(SearchEvent::Close);
        }
        if all {
            self.selected = self.hits.iter().map(|h| h.path.clone()).collect();
        }
        if enter {
            let hits = self.selected_hits();
            if !hits.is_empty() {
                out.push(SearchEvent::Open(hits));
            }
        }
        let last = self.hits.len().saturating_sub(1);
        let here = self
            .cursor
            .as_ref()
            .and_then(|a| self.hits.iter().position(|h| &h.path == a));
        let target = match (up, down, home, end) {
            (true, ..) => Some(here.map_or(0, |i| i.saturating_sub(1))),
            (_, true, ..) => Some(here.map_or(0, |i| (i + 1).min(last))),
            (_, _, true, _) => Some(0),
            (.., true) => Some(last),
            _ => None,
        };
        if let Some(path) = target
            .and_then(|i| self.hits.get(i))
            .map(|h| h.path.clone())
        {
            let modifiers = egui::Modifiers {
                shift,
                ..egui::Modifiers::NONE
            };
            if shift && self.anchor.is_none() {
                self.anchor = self.cursor.clone();
            }
            self.click(path, modifiers, false);
        }
    }
}

/// The folder of a hit as the user knows it: relative to where the search began.
fn place_of(root: &Path, path: &Path) -> String {
    let parent = path.parent().unwrap_or(path);
    match parent.strip_prefix(root) {
        Ok(rel) if rel.as_os_str().is_empty() => "./".to_owned(),
        Ok(rel) => format!("./{}", rel.display()),
        Err(_) => parent.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_shown_relative_to_the_start() {
        let root = Path::new("/a/b");
        assert_eq!(place_of(root, Path::new("/a/b/x.txt")), "./");
        assert_eq!(place_of(root, Path::new("/a/b/c/d/x.txt")), "./c/d");
        assert_eq!(place_of(root, Path::new("/z/x.txt")), "/z");
    }
}
