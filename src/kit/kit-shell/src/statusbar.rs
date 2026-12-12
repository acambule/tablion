//! The status bar at the bottom edge of the window. Parts of the application register items
//! (a message, a switch, a counter); the bar knows no feature. An item with a command is a button:
//! a click reports the command id, the application runs it.

use std::collections::BTreeSet;

use egui::{Color32, Frame, Id, Panel, Rect, Sense, TextStyle, Ui, Visuals, pos2, vec2};

/// Height of the bar in points.
pub const HEIGHT: f32 = 28.0;
/// Space at the ends of the bar and around the text of an item.
const PAD: f32 = 8.0;
const ITEM_PAD: f32 = 8.0;

/// Which end of the bar an item belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusSide {
    Left,
    Right,
}

/// One entry of the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusItem {
    pub id: String,
    pub side: StatusSide,
    /// Items of a side are shown from left to right by this number (then by registration).
    pub order: i32,
    pub text: String,
    pub tooltip: Option<String>,
    /// The command that a click runs; without one the item is plain text.
    pub command: Option<String>,
    /// Highlighted (a switch that is on).
    pub active: bool,
    /// Stays visible even if the user hid the item.
    pub important: bool,
}

impl StatusItem {
    pub fn new(id: &str, side: StatusSide) -> Self {
        Self {
            id: id.to_owned(),
            side,
            order: 0,
            text: String::new(),
            tooltip: None,
            command: None,
            active: false,
            important: false,
        }
    }

    pub fn order(mut self, order: i32) -> Self {
        self.order = order;
        self
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn command(mut self, command: &str) -> Self {
        self.command = Some(command.to_owned());
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn important(mut self, important: bool) -> Self {
        self.important = important;
        self
    }
}

/// The items of the bar and which ones the user hid.
#[derive(Clone, Debug, Default)]
pub struct StatusItems {
    items: Vec<StatusItem>,
    hidden: BTreeSet<String>,
}

impl StatusItems {
    /// Adds an item; one with the same id is replaced and keeps its place in the registration
    /// order.
    pub fn set(&mut self, item: StatusItem) {
        match self.items.iter_mut().find(|i| i.id == item.id) {
            Some(existing) => *existing = item,
            None => self.items.push(item),
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.items.retain(|i| i.id != id);
    }

    pub fn get(&self, id: &str) -> Option<&StatusItem> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Hides or shows an item for the user. An important item cannot be hidden.
    pub fn set_hidden(&mut self, id: &str, hidden: bool) {
        if hidden {
            self.hidden.insert(id.to_owned());
        } else {
            self.hidden.remove(id);
        }
    }

    /// Replaces the set of hidden items.
    pub fn set_hidden_ids(&mut self, ids: impl IntoIterator<Item = String>) {
        self.hidden = ids.into_iter().collect();
    }

    pub fn is_shown(&self, item: &StatusItem) -> bool {
        item.important || !self.hidden.contains(&item.id)
    }

    /// The shown items of a side, from left to right.
    pub fn side(&self, side: StatusSide) -> Vec<&StatusItem> {
        let mut shown: Vec<&StatusItem> = self
            .items
            .iter()
            .filter(|i| i.side == side && self.is_shown(i))
            .collect();
        // A stable sort keeps the registration order among equal numbers.
        shown.sort_by_key(|i| i.order);
        shown
    }
}

/// The colors of the bar.
#[derive(Clone, Copy, Debug)]
pub struct StatusColors {
    pub background: Color32,
    pub text: Color32,
    pub text_active: Color32,
    pub hover: Color32,
}

impl StatusColors {
    /// Colors derived from the egui visuals, until a theme sets its own.
    pub fn from_visuals(v: &Visuals) -> Self {
        Self {
            background: v.extreme_bg_color,
            text: v.weak_text_color(),
            text_active: v.strong_text_color(),
            hover: v.widgets.hovered.weak_bg_fill,
        }
    }
}

/// What happened in the bar.
#[derive(Clone, Debug, Default)]
pub struct StatusOutput {
    /// The command of the item that was clicked.
    pub clicked: Option<String>,
    /// Where the items were (for tests).
    pub rects: Vec<(String, Rect)>,
}

/// The bar to draw.
pub struct StatusBar<'a> {
    pub items: &'a StatusItems,
    pub colors: StatusColors,
}

impl StatusBar<'_> {
    /// Draws the bar as a bottom panel of [`HEIGHT`] spanning the window. Call it before the
    /// other panels so that it stays outermost.
    pub fn show_panel(&self, ui: &mut Ui) -> StatusOutput {
        let frame = Frame::new().fill(self.colors.background);
        Panel::bottom("kit_status_bar")
            .exact_size((ui.text_style_height(&TextStyle::Body) + 8.0).max(HEIGHT))
            .frame(frame)
            .show(ui, |ui| self.show(ui))
            .inner
    }

    fn show(&self, ui: &mut Ui) -> StatusOutput {
        let mut out = StatusOutput::default();
        let rect = ui.available_rect_before_wrap();
        let font = TextStyle::Body.resolve(ui.style());
        let painter = ui.painter().clone();
        let measure = |item: &StatusItem| {
            let galley = painter.layout_no_wrap(item.text.clone(), font.clone(), self.colors.text);
            galley.size().x + 2.0 * ITEM_PAD
        };

        let left = self.items.side(StatusSide::Left);
        let right = self.items.side(StatusSide::Right);
        let right_width: f32 = right.iter().map(|i| measure(i)).sum();
        let placed = [
            (left, rect.min.x + PAD),
            (right, rect.max.x - PAD - right_width),
        ];
        for (items, mut x) in placed {
            for item in items {
                let width = measure(item);
                let cell = Rect::from_min_size(pos2(x, rect.min.y), vec2(width, rect.height()));
                x += width;
                self.item(ui, item, cell, &font, &mut out);
            }
        }
        out
    }

    fn item(
        &self,
        ui: &mut Ui,
        item: &StatusItem,
        cell: Rect,
        font: &egui::FontId,
        out: &mut StatusOutput,
    ) {
        let sense = if item.command.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        };
        let mut response = ui.interact(cell, Id::new(("kit_status", &item.id)), sense);
        if let Some(tip) = &item.tooltip {
            response = response.on_hover_text(tip);
        }
        let clickable = item.command.is_some();
        if clickable {
            response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.hovered() {
                ui.painter().rect_filled(cell, 0.0, self.colors.hover);
            }
        }
        let color = if item.active {
            self.colors.text_active
        } else {
            self.colors.text
        };
        ui.painter().text(
            cell.center(),
            egui::Align2::CENTER_CENTER,
            &item.text,
            font.clone(),
            color,
        );
        if response.clicked() {
            out.clicked = item.command.clone();
        }
        out.rects.push((item.id.clone(), cell));
    }
}
