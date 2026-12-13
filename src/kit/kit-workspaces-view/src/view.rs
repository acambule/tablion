use kit_app::egui::{
    self, Align2, Color32, CornerRadius, Id, Key, LayerId, Order, Rect, Response, Sense, Stroke,
    TextStyle, Ui, UiBuilder, pos2, vec2,
};
use kit_app::{egui::Visuals, t};
use kit_workspaces::{Place, Slot, Split, Tab, TabId, Workspace, WorkspaceId, Workspaces};

use crate::bars;
use crate::event::{Event, GroupAction, TabAction};
use crate::layout::{pane_rects, plan_tabs};

/// The smallest height of a tab of a group; it grows with the font.
pub const GROUP_TAB_HEIGHT: f32 = 32.0;
/// Room above the tabs of the groups.
const GROUP_TOP: f32 = 6.0;
/// The line the tabs of the groups stand on.
const GROUP_LINE: f32 = 2.0;
/// Room below that line, so that what follows does not touch it.
const GROUP_GAP: f32 = 6.0;
/// Room at both sides of the name of a group.
const GROUP_PAD: f32 = 18.0;
/// The top corners of the tab of a group.
const GROUP_CORNERS: CornerRadius = CornerRadius {
    nw: 6,
    ne: 6,
    sw: 0,
    se: 0,
};
pub const TAB_BAR_HEIGHT: f32 = 30.0;
/// A bar with tabs is at least `smallest` high and grows with the font.
fn bar_height(ui: &Ui, smallest: f32) -> f32 {
    (ui.text_style_height(&egui::TextStyle::Body) + 12.0).max(smallest)
}

/// The height of the whole bar of groups.
fn group_bar_height(ui: &Ui) -> f32 {
    let tab = (ui.text_style_height(&egui::TextStyle::Body) + 16.0).max(GROUP_TAB_HEIGHT);
    GROUP_TOP + tab + GROUP_LINE + GROUP_GAP
}

/// The part of the bar of groups the tabs stand in.
fn group_tabs_area(bar: Rect) -> Rect {
    Rect::from_min_max(
        pos2(bar.min.x, bar.min.y + GROUP_TOP),
        pos2(bar.max.x, bar.max.y - GROUP_GAP - GROUP_LINE),
    )
}

const PAD: f32 = 10.0;
const CLOSE: f32 = 16.0;
const BUTTON: f32 = 22.0;
const PIN_WIDTH: f32 = 14.0;

/// The colors of the view.
#[derive(Clone, Copy, Debug)]
pub struct ViewColors {
    pub bar: Color32,
    pub tab_active: Color32,
    pub tab_hovered: Color32,
    pub text_active: Color32,
    pub text_inactive: Color32,
    pub body: Color32,
    pub line: Color32,
    pub accent: Color32,
    /// Laid over the body of a pane that has not the focus, in a split.
    pub dim: Color32,
}

impl ViewColors {
    pub fn from_visuals(v: &Visuals) -> Self {
        Self {
            bar: v.extreme_bg_color,
            tab_active: v.panel_fill,
            tab_hovered: v.widgets.hovered.weak_bg_fill,
            text_active: v.strong_text_color(),
            text_inactive: v.weak_text_color(),
            body: v.panel_fill,
            line: v.widgets.noninteractive.bg_stroke.color,
            accent: v.selection.bg_fill,
            dim: Color32::from_black_alpha(70),
        }
    }
}

/// What the application provides: the texts and the content.
pub trait ViewHost<T> {
    fn tab_title(&self, tab: &Tab<T>) -> String;

    fn tab_tooltip(&self, _tab: &Tab<T>) -> Option<String> {
        None
    }

    /// The folder a tab shows and the name to show for it, if files can be dropped on the tab.
    fn tab_folder(&self, _tab: &Tab<T>) -> Option<(std::path::PathBuf, String)> {
        None
    }

    /// Paints the icon of a group into `rect` (about 16 points). The name is the one the group
    /// was given; an unknown name is to be left unpainted.
    fn paint_group_icon(&mut self, _ui: &Ui, _name: &str, _rect: Rect, _color: Color32) {}

    /// The room the application wants at the left of the bar of groups, for a button of its own
    /// (a burger menu). With room wanted the bar is there also for a single group.
    fn group_bar_lead(&self) -> f32 {
        0.0
    }

    /// Draws into that room.
    fn group_bar_lead_ui(&mut self, _ui: &mut Ui) {}

    /// Draws the body of a pane for its shown tab.
    fn pane_ui(&mut self, ui: &mut Ui, group: WorkspaceId, slot: Slot, tab: &Tab<T>, focused: bool);

    /// Draws a shown pane that has no tab.
    fn empty_pane_ui(&mut self, _ui: &mut Ui, _group: WorkspaceId, _slot: Slot) {}
}

/// Where things were drawn in the last frame; for tests and for hit tests of the application.
#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub group_bar: Option<Rect>,
    pub chips: Vec<(WorkspaceId, Rect)>,
    pub new_group: Option<Rect>,
    pub splits: Vec<(Split, Rect)>,
    pub panes: Vec<PaneGeo>,
}

/// Where a pane and its parts were drawn.
#[derive(Clone, Debug)]
pub struct PaneGeo {
    pub group: WorkspaceId,
    pub slot: Slot,
    pub rect: Rect,
    pub bar: Rect,
    pub body: Rect,
    /// The tabs that were drawn (not the ones behind the overflow menu), with their rectangles.
    pub tabs: Vec<(TabId, Rect)>,
    pub closes: Vec<(TabId, Rect)>,
    pub plus: Rect,
    pub overflow: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Tab(TabId),
    Group(WorkspaceId),
}

/// The drawing state: what is being dragged and where things were.
#[derive(Default)]
pub struct WorkspacesView {
    /// The bar of groups of this frame was drawn by `show_group_bar`.
    bar_outside: bool,
    drag: Option<Drag>,
    /// What files are dragged over and since when (egui time), for bringing it to the front.
    pub(crate) dwell: Option<((u8, u64), f64)>,
    pub geometry: Geometry,
    /// The close sign of a tab is always drawn, not only on the active tab and on hover.
    pub tab_close_always: bool,
    /// Groups get a close sign too (drawn on the active group and on hover).
    pub group_close: bool,
    /// What the context menu of a tab offers.
    pub tab_menu: TabMenu,
    /// Which entries the menu of a group offers.
    pub group_menu: GroupMenu,
}

/// Which entries the menu of a group offers. All of them unless the application hides some.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupMenu {
    /// Ask for a new name and icon.
    pub edit: bool,
    pub duplicate: bool,
    /// Offered only while there is another group.
    pub close: bool,
}

impl Default for GroupMenu {
    fn default() -> Self {
        Self {
            edit: true,
            duplicate: true,
            close: true,
        }
    }
}

/// The context menu of the chip of a group; `groups` is how many there are.
fn group_menu(
    response: &Response,
    wanted: GroupMenu,
    group: WorkspaceId,
    groups: usize,
    events: &mut Vec<Event>,
) {
    let close = wanted.close && groups > 1;
    if !(wanted.edit || wanted.duplicate || close) {
        return;
    }
    kit_icons::context_menu(response, |ui| {
        let mut ask = |ui: &mut Ui, icon: &str, key: &str, action: GroupAction| {
            if kit_icons::menu_item(ui, Some(icon), t(key)).clicked() {
                events.push(Event::Group(group, action));
                ui.close();
            }
        };
        if wanted.edit {
            ask(ui, "path.edit", "ws.group.rename", GroupAction::Rename);
        }
        if wanted.duplicate {
            ask(ui, "copy", "ws.group.duplicate", GroupAction::Duplicate);
        }
        if close {
            if wanted.edit || wanted.duplicate {
                ui.separator();
            }
            ask(ui, "tab.close", "ws.group.close", GroupAction::Close);
        }
    });
}

/// The entries of the context menu of a tab; an application can leave some out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabMenu {
    pub close: bool,
    pub close_left: bool,
    pub close_right: bool,
    pub close_others: bool,
    pub pin: bool,
    pub duplicate: bool,
    pub move_to_group: bool,
}

impl Default for TabMenu {
    fn default() -> Self {
        Self {
            close: true,
            close_left: true,
            close_right: true,
            close_others: true,
            pin: true,
            duplicate: true,
            move_to_group: true,
        }
    }
}

impl WorkspacesView {
    /// Whether a tab or a group is being dragged.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Draws all groups into the free space of `ui` and returns what the user asked for.
    pub fn show<T>(
        &mut self,
        ui: &mut Ui,
        ws: &Workspaces<T>,
        host: &mut dyn ViewHost<T>,
        colors: &ViewColors,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        // The bar may have been drawn elsewhere in this frame (`show_group_bar`); its places
        // are then still the ones a drag is about.
        let outside = std::mem::take(&mut self.bar_outside);
        if !outside {
            self.begin(ws);
        }
        let area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(area, 0.0, colors.body);
        let mut top = area.min.y;
        if !outside && Self::has_group_bar(ws, host) {
            let bar = Rect::from_min_size(area.min, vec2(area.width(), group_bar_height(ui)));
            self.group_bar(ui, ws, host, colors, bar, &mut events);
            top = bar.max.y;
        }
        let panes = Rect::from_min_max(pos2(area.min.x, top), area.max);
        if let Some(group) = ws.active() {
            let rects = pane_rects(panes, group.split);
            for (i, rect) in rects.into_iter().enumerate() {
                self.pane(
                    ui,
                    ws,
                    group,
                    Slot(i as u8),
                    rect,
                    host,
                    colors,
                    &mut events,
                );
            }
        }
        self.finish_drag(ui, ws, colors, &mut events);
        ui.allocate_rect(area, Sense::hover());
        events
    }

    /// What a new frame forgets: the places of the last one, and a drag of what is gone.
    fn begin<T>(&mut self, ws: &Workspaces<T>) {
        self.geometry = Geometry::default();
        match self.drag {
            Some(Drag::Tab(t)) if ws.tab(t).is_none() => self.drag = None,
            Some(Drag::Group(g)) if ws.group(g).is_none() => self.drag = None,
            _ => {}
        }
    }

    // ---- bar of groups ----

    /// There is a bar with more than one group, or when the application wants room in it.
    fn has_group_bar<T>(ws: &Workspaces<T>, host: &dyn ViewHost<T>) -> bool {
        ws.groups().len() > 1 || host.group_bar_lead() > 0.0
    }

    /// Draws the bar of groups on its own, at the top of `ui`, for a window where it spans more
    /// than the panes (above a side bar). Call it before [`WorkspacesView::show`] in the same
    /// frame, which then draws the panes only.
    pub fn show_group_bar<T>(
        &mut self,
        ui: &mut Ui,
        ws: &Workspaces<T>,
        host: &mut dyn ViewHost<T>,
        colors: &ViewColors,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        self.begin(ws);
        self.bar_outside = true;
        if Self::has_group_bar(ws, host) {
            let area = ui.available_rect_before_wrap();
            let height = group_bar_height(ui);
            let bar = Rect::from_min_size(area.min, vec2(area.width(), height));
            self.group_bar(ui, ws, host, colors, bar, &mut events);
            ui.allocate_rect(bar, Sense::hover());
        }
        events
    }

    fn group_bar<T>(
        &mut self,
        ui: &mut Ui,
        ws: &Workspaces<T>,
        host: &mut dyn ViewHost<T>,
        colors: &ViewColors,
        bar: Rect,
        events: &mut Vec<Event>,
    ) {
        self.geometry.group_bar = Some(bar);
        let painter = ui.painter_at(bar);
        let tabs = group_tabs_area(bar);
        painter.rect_filled(bar, 0.0, colors.body);
        painter.rect_filled(
            Rect::from_min_max(bar.min, pos2(bar.max.x, tabs.max.y)),
            0.0,
            colors.bar,
        );
        let font = TextStyle::Body.resolve(ui.style());
        let mut x = bar.min.x + 4.0;
        let lead = host.group_bar_lead();
        if lead > 0.0 {
            let room = Rect::from_min_size(pos2(x, tabs.min.y), vec2(lead, tabs.height()));
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.scope_builder(egui::UiBuilder::new().max_rect(room).layout(layout), |ui| {
                host.group_bar_lead_ui(ui)
            });
            x += lead + 4.0;
        }
        for g in ws.groups() {
            let active = g.id == ws.active_id();
            let has_icon = !g.icon.is_empty();
            let color = if active {
                colors.text_active
            } else {
                colors.text_inactive
            };
            let galley = painter.layout_no_wrap(g.name.clone(), font.clone(), color);
            let width = galley.size().x
                + 2.0 * GROUP_PAD
                + if has_icon { 20.0 } else { 0.0 }
                + if self.group_close { CLOSE } else { 0.0 };
            let chip = Rect::from_min_size(pos2(x, tabs.min.y), vec2(width, tabs.height()));
            x += width + 2.0;
            self.geometry.chips.push((g.id, chip));
            let response = ui.interact(chip, Id::new(("ws_chip", g.id.0)), Sense::click_and_drag());
            if response.clicked() {
                events.push(Event::ActivateGroup(g.id));
            }
            if response.double_clicked() {
                events.push(Event::Group(g.id, GroupAction::Rename));
            }
            if response.drag_started() {
                self.drag = Some(Drag::Group(g.id));
            }
            if self.drag.is_none() {
                let target = g
                    .pane(g.active)
                    .and_then(|p| p.active.and_then(|id| p.tab(id)))
                    .and_then(|tab| host.tab_folder(tab));
                if self.file_drop(ui, chip, (1, g.id.0), target, !active) {
                    events.push(Event::ActivateGroup(g.id));
                }
            }
            // Every group is a tab: the shown one stands out with a frame and a mark on top,
            // the others are only hinted at.
            let fill = if active {
                colors.tab_active
            } else if response.hovered() {
                colors.tab_hovered
            } else {
                colors.tab_hovered.gamma_multiply(0.45)
            };
            painter.rect_filled(chip, GROUP_CORNERS, fill);
            if active {
                painter.rect_stroke(
                    chip,
                    GROUP_CORNERS,
                    Stroke::new(1.0, colors.line),
                    egui::StrokeKind::Inside,
                );
                // The mark follows the round corners: the tab again, cut to its upper edge.
                let edge = Rect::from_min_size(chip.min, vec2(chip.width(), 3.0));
                painter
                    .with_clip_rect(edge)
                    .rect_filled(chip, GROUP_CORNERS, colors.accent);
            }
            let mut text_x = chip.min.x + GROUP_PAD;
            if has_icon {
                let icon =
                    Rect::from_center_size(pos2(text_x + 8.0, chip.center().y), vec2(16.0, 16.0));
                let own = Color32::from_hex(&g.color).unwrap_or(color);
                host.paint_group_icon(ui, &g.icon, icon, own);
                text_x += 20.0;
            }
            painter.galley(
                pos2(text_x, chip.center().y - galley.size().y / 2.0),
                galley,
                color,
            );
            if self.group_close {
                let close = Rect::from_center_size(
                    pos2(chip.max.x - 6.0 - CLOSE / 2.0, chip.center().y),
                    vec2(CLOSE, CLOSE),
                );
                let button =
                    ui.interact(close, Id::new(("ws_group_close", g.id.0)), Sense::click());
                if button.clicked() {
                    events.push(Event::Group(g.id, GroupAction::Close));
                }
                if active || response.hovered() || button.hovered() {
                    bars::cross(&painter, close, button.hovered(), color, colors.tab_hovered);
                }
            }
            group_menu(&response, self.group_menu, g.id, ws.groups().len(), events);
        }
        let plus = Rect::from_min_size(
            pos2(x + 4.0, tabs.center().y - BUTTON / 2.0),
            vec2(BUTTON, BUTTON),
        );
        self.geometry.new_group = Some(plus);
        let response = ui
            .interact(plus, Id::new("ws_new_group"), Sense::click())
            .on_hover_text(t("ws.group.new"));
        if response.clicked() {
            events.push(Event::NewGroup);
        }
        bars::plus(
            &painter,
            plus,
            response.hovered(),
            colors.text_inactive,
            colors.tab_hovered,
        );
        painter.hline(
            bar.x_range(),
            tabs.max.y + GROUP_LINE / 2.0,
            Stroke::new(GROUP_LINE, colors.line),
        );
    }

    // ---- panes ----

    #[allow(clippy::too_many_arguments)]
    fn pane<T>(
        &mut self,
        ui: &mut Ui,
        ws: &Workspaces<T>,
        group: &Workspace<T>,
        slot: Slot,
        rect: Rect,
        host: &mut dyn ViewHost<T>,
        colors: &ViewColors,
        events: &mut Vec<Event>,
    ) {
        let Some(pane) = group.pane(slot) else { return };
        let focused = group.active == slot;
        let bar = Rect::from_min_size(
            rect.min,
            vec2(
                rect.width(),
                bar_height(ui, TAB_BAR_HEIGHT).min(rect.height()),
            ),
        );
        let body = Rect::from_min_max(pos2(rect.min.x, bar.max.y), rect.max);
        let painter = ui.painter_at(bar);
        painter.rect_filled(bar, 0.0, colors.bar);
        painter.rect_filled(body, 0.0, colors.body);

        // The buttons at the end of the bar: the switch of the split sits on the top right pane.
        let split_here = slot == Slot(if group.split == Split::One { 0 } else { 1 });
        let mut right = bar.max.x - 4.0;
        if split_here {
            for kind in [Split::Four, Split::Two, Split::One] {
                let r = Rect::from_min_size(
                    pos2(right - BUTTON, bar.min.y + (bar.height() - BUTTON) / 2.0),
                    vec2(BUTTON, BUTTON),
                );
                right = r.min.x - 2.0;
                self.geometry.splits.push((kind, r));
                let key = match kind {
                    Split::One => "ws.split.one",
                    Split::Two => "ws.split.two",
                    Split::Four => "ws.split.four",
                };
                let response = ui
                    .interact(
                        r,
                        Id::new(("ws_split", group.id.0, kind.count())),
                        Sense::click(),
                    )
                    .on_hover_text(t(key));
                if response.clicked() && group.split != kind {
                    events.push(Event::SetSplit(group.id, kind));
                }
                let color = if group.split == kind {
                    colors.text_active
                } else {
                    colors.text_inactive
                };
                let fill = if group.split == kind {
                    colors.tab_active
                } else {
                    colors.tab_hovered
                };
                bars::split(
                    &painter,
                    r,
                    kind,
                    group.split == kind || response.hovered(),
                    color,
                    fill,
                );
            }
            right -= 4.0;
        }
        let plus = Rect::from_min_size(
            pos2(right - BUTTON, bar.min.y + (bar.height() - BUTTON) / 2.0),
            vec2(BUTTON, BUTTON),
        );
        right = plus.min.x - 2.0;

        // The tabs.
        let font = TextStyle::Body.resolve(ui.style());
        let active_index = pane.active.and_then(|a| pane.index_of(a));
        let galleys: Vec<_> = pane
            .tabs
            .iter()
            .map(|tab| {
                let active = Some(tab.id) == pane.active;
                let color = if active {
                    colors.text_active
                } else {
                    colors.text_inactive
                };
                painter.layout_no_wrap(host.tab_title(tab), font.clone(), color)
            })
            .collect();
        let wanted: Vec<f32> = pane
            .tabs
            .iter()
            .zip(&galleys)
            .map(|(tab, g)| g.size().x + 2.0 * PAD + if tab.pinned { PIN_WIDTH } else { CLOSE })
            .collect();
        let mut available = right - bar.min.x;
        let mut plan = plan_tabs(&wanted, active_index, available);
        let overflowing = plan.len() < pane.tabs.len();
        let overflow = overflowing.then(|| {
            available -= BUTTON + 2.0;
            plan = plan_tabs(&wanted, active_index, available);
            Rect::from_min_size(
                pos2(right - BUTTON, bar.min.y + (bar.height() - BUTTON) / 2.0),
                vec2(BUTTON, BUTTON),
            )
        });
        // The plus follows the last tab when there is room, else it stays at the end.
        let mut x = bar.min.x;
        let mut tabs = Vec::new();
        let mut closes = Vec::new();
        for (i, width) in plan {
            let Some(tab) = pane.tabs.get(i) else {
                continue;
            };
            let Some(galley) = galleys.get(i).cloned() else {
                continue;
            };
            let active = Some(tab.id) == pane.active;
            let dragged = self.drag == Some(Drag::Tab(tab.id));
            let rect_tab = Rect::from_min_size(pos2(x, bar.min.y), vec2(width, bar.height()));
            x += width;
            tabs.push((tab.id, rect_tab));
            let response = ui.interact(
                rect_tab,
                Id::new(("ws_tab", tab.id.0)),
                Sense::click_and_drag(),
            );
            if response.clicked() {
                events.push(Event::ActivateTab(tab.id));
            }
            if response.middle_clicked() && !tab.pinned {
                events.push(Event::Tab(tab.id, TabAction::Close));
            }
            if response.drag_started() {
                self.drag = Some(Drag::Tab(tab.id));
                events.push(Event::ActivateTab(tab.id));
            }
            if self.drag.is_none()
                && self.file_drop(ui, rect_tab, (2, tab.id.0), host.tab_folder(tab), !active)
            {
                events.push(Event::ActivateTab(tab.id));
            }
            let fill = if active {
                colors.tab_active
            } else if response.hovered() {
                colors.tab_hovered
            } else {
                colors.bar
            };
            painter.rect_filled(rect_tab, 0.0, fill);
            if active {
                let line = if focused && group.id == ws.active_id() {
                    colors.accent
                } else {
                    colors.line
                };
                painter.rect_filled(
                    Rect::from_min_size(rect_tab.min, vec2(rect_tab.width(), 2.0)),
                    0.0,
                    line,
                );
            }
            let text_color = if dragged {
                colors.text_inactive.gamma_multiply(0.5)
            } else if active {
                colors.text_active
            } else {
                colors.text_inactive
            };
            let mut text_x = rect_tab.min.x + PAD;
            if tab.pinned {
                bars::pin(
                    &painter,
                    Rect::from_center_size(
                        pos2(text_x + 3.0, rect_tab.center().y),
                        vec2(PIN_WIDTH, PIN_WIDTH),
                    ),
                    text_color,
                );
                text_x += PIN_WIDTH - 2.0;
            }
            let clip_right = rect_tab.max.x - if tab.pinned { 4.0 } else { CLOSE + 4.0 };
            ui.painter_at(Rect::from_min_max(
                rect_tab.min,
                pos2(clip_right, rect_tab.max.y),
            ))
            .galley(
                pos2(text_x, rect_tab.center().y - galley.size().y / 2.0),
                galley,
                text_color,
            );
            if !tab.pinned {
                let close = Rect::from_center_size(
                    pos2(
                        rect_tab.max.x - PAD / 2.0 - CLOSE / 2.0,
                        rect_tab.center().y,
                    ),
                    vec2(CLOSE, CLOSE),
                );
                closes.push((tab.id, close));
                let button =
                    ui.interact(close, Id::new(("ws_tab_close", tab.id.0)), Sense::click());
                if button.clicked() {
                    events.push(Event::Tab(tab.id, TabAction::Close));
                }
                if self.tab_close_always || active || response.hovered() || button.hovered() {
                    bars::cross(
                        &painter,
                        close,
                        button.hovered(),
                        text_color,
                        colors.tab_hovered,
                    );
                }
            }
            let response = if self.drag.is_none() {
                match host.tab_tooltip(tab) {
                    Some(text) => response.on_hover_text(text),
                    None => response,
                }
            } else {
                response
            };
            if response.double_clicked() {
                events.push(Event::Tab(tab.id, TabAction::TogglePin));
            }
            let offer = Offer::of(self.tab_menu, group, tab.id);
            if offer.anything() {
                kit_icons::context_menu(&response, |ui| {
                    tab_menu(ui, ws, group, tab, &offer, host, events);
                });
            }
        }

        // The plus behind the last tab, or at the end of the bar when the tabs fill it.
        let plus = if x + 2.0 + BUTTON <= right {
            Rect::from_min_size(pos2(x + 2.0, plus.min.y), plus.size())
        } else {
            plus
        };
        let response = ui
            .interact(
                plus,
                Id::new(("ws_plus", group.id.0, slot.0)),
                Sense::click(),
            )
            .on_hover_text(t("ws.tab.new"));
        if response.clicked() {
            events.push(Event::NewTab(group.id, slot));
        }
        bars::plus(
            &painter,
            plus,
            response.hovered(),
            colors.text_inactive,
            colors.tab_hovered,
        );

        if let Some(rect_overflow) = overflow {
            let response = ui
                .interact(
                    rect_overflow,
                    Id::new(("ws_overflow", group.id.0, slot.0)),
                    Sense::click(),
                )
                .on_hover_text(t("ws.tab.more"));
            bars::chevron(
                &painter,
                rect_overflow,
                response.hovered(),
                colors.text_inactive,
                colors.tab_hovered,
            );
            egui::Popup::menu(&response).show(|ui| {
                for tab in &pane.tabs {
                    let selected = Some(tab.id) == pane.active;
                    if ui.selectable_label(selected, host.tab_title(tab)).clicked() {
                        events.push(Event::ActivateTab(tab.id));
                        ui.close();
                    }
                }
            });
        }

        // A double click on the free bar asks for a new tab.
        let free_from = (x + 2.0 + BUTTON + 2.0).min(right);
        let free = Rect::from_min_max(
            pos2(free_from, bar.min.y),
            pos2(right.max(free_from), bar.max.y),
        );
        if free.width() > 0.0 {
            let response = ui.interact(
                free,
                Id::new(("ws_free", group.id.0, slot.0)),
                Sense::click(),
            );
            if response.double_clicked() {
                events.push(Event::NewTab(group.id, slot));
            }
        }
        painter.hline(
            bar.x_range(),
            bar.max.y - 0.5,
            Stroke::new(1.0, colors.line),
        );
        if focused && group.id == ws.active_id() && group.split != Split::One {
            painter.rect_filled(
                Rect::from_min_size(bar.min, vec2(bar.width(), 2.0)),
                0.0,
                colors.accent,
            );
        }

        // The body.
        // The body has an identity of its own that follows the tab, so that panes side by side do
        // not share the state of their widgets, and a tab keeps its state when it moves.
        let salt = match pane.active {
            Some(tab) => Id::new(("ws_body", tab.0)),
            None => Id::new(("ws_body_empty", group.id.0, slot.0)),
        };
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt(salt));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        match pane.active_tab() {
            Some(tab) => host.pane_ui(&mut child, group.id, slot, tab, focused),
            None => host.empty_pane_ui(&mut child, group.id, slot),
        }
        let pressed_in =
            ui.input(|i| i.pointer.primary_pressed()) && ui.rect_contains_pointer(rect);
        if pressed_in && !(focused && group.id == ws.active_id()) {
            events.push(Event::FocusPane(group.id, slot));
        }
        if group.split != Split::One && !(focused && group.id == ws.active_id()) {
            ui.painter_at(body).rect_filled(body, 0.0, colors.dim);
        }
        self.geometry.panes.push(PaneGeo {
            group: group.id,
            slot,
            rect,
            bar,
            body,
            tabs,
            closes,
            plus,
            overflow,
        });
    }

    // ---- dragging ----

    fn finish_drag<T>(
        &mut self,
        ui: &Ui,
        ws: &Workspaces<T>,
        colors: &ViewColors,
        events: &mut Vec<Event>,
    ) {
        let Some(drag) = self.drag else { return };
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.drag = None;
            return;
        }
        let Some(pointer) = ui.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        let target = self.target(ws, drag, pointer);
        let painter = ui
            .ctx()
            .layer_painter(LayerId::new(Order::Foreground, Id::new("ws_drag")));
        // A mark where the drop would go.
        match &target {
            Some(Target::Tab(place)) => self.mark_tab_place(&painter, ws, drag, place, colors),
            Some(Target::GroupChip(g)) => {
                if let Some((_, r)) = self.geometry.chips.iter().find(|(id, _)| id == g) {
                    painter.rect_stroke(
                        *r,
                        4.0,
                        Stroke::new(2.0, colors.accent),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            Some(Target::GroupIndex(i)) => {
                let others: Vec<_> = self
                    .geometry
                    .chips
                    .iter()
                    .filter(|(id, _)| Drag::Group(*id) != drag)
                    .collect();
                let x = match others.get(*i) {
                    Some((_, r)) => Some(r.min.x - 1.0),
                    None => others.last().map(|(_, r)| r.max.x + 1.0),
                };
                if let (Some(x), Some(bar)) = (x, self.geometry.group_bar) {
                    painter.vline(
                        x,
                        group_tabs_area(bar).y_range(),
                        Stroke::new(2.0, colors.accent),
                    );
                }
            }
            None => {}
        }
        // The ghost.
        let label = match drag {
            Drag::Tab(_) => None,
            Drag::Group(g) => ws.group(g).map(|g| g.name.clone()),
        };
        if let Some(text) = label {
            painter.text(
                pointer + vec2(12.0, 12.0),
                Align2::LEFT_TOP,
                text,
                TextStyle::Body.resolve(ui.style()),
                colors.text_active,
            );
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if ui.input(|i| i.pointer.any_released()) {
            self.drag = None;
            match (drag, target) {
                (Drag::Tab(tab), Some(Target::Tab(to))) => {
                    if !is_noop(ws, tab, &to) {
                        events.push(Event::MoveTab { tab, to });
                    }
                }
                (Drag::Tab(tab), Some(Target::GroupChip(g))) => {
                    if let Some(group) = ws.group(g) {
                        let slot = group.active;
                        let index = group.pane(slot).map_or(0, |p| p.tabs.len());
                        let to = Place {
                            group: g,
                            slot,
                            index,
                        };
                        if !is_noop(ws, tab, &to) {
                            events.push(Event::MoveTab { tab, to });
                        }
                    }
                }
                (Drag::Group(group), Some(Target::GroupIndex(index))) => {
                    let before = ws.groups().iter().position(|g| g.id == group);
                    if before != Some(index) {
                        events.push(Event::MoveGroup { group, index });
                    }
                }
                _ => {}
            }
        }
    }

    fn target<T>(&self, ws: &Workspaces<T>, drag: Drag, p: egui::Pos2) -> Option<Target> {
        match drag {
            Drag::Group(g) => {
                let bar = self.geometry.group_bar?;
                if !bar.contains(p) {
                    return None;
                }
                let index = self
                    .geometry
                    .chips
                    .iter()
                    .filter(|(id, r)| *id != g && r.center().x < p.x)
                    .count();
                Some(Target::GroupIndex(index))
            }
            Drag::Tab(tab) => {
                if let Some((g, _)) = self.geometry.chips.iter().find(|(_, r)| r.contains(p)) {
                    return Some(Target::GroupChip(*g));
                }
                let pane = self.geometry.panes.iter().find(|pg| pg.rect.contains(p))?;
                let group = ws.group(pane.group)?;
                let data = group.pane(pane.slot)?;
                let others: Vec<TabId> = data
                    .tabs
                    .iter()
                    .map(|t| t.id)
                    .filter(|t| *t != tab)
                    .collect();
                let index = if pane.bar.contains(p) {
                    // Before the first drawn tab whose middle lies right of the pointer.
                    pane.tabs
                        .iter()
                        .filter(|(id, _)| *id != tab)
                        .find(|(_, r)| r.center().x > p.x)
                        .and_then(|(id, _)| others.iter().position(|o| o == id))
                        .unwrap_or(others.len())
                } else {
                    others.len()
                };
                Some(Target::Tab(Place {
                    group: pane.group,
                    slot: pane.slot,
                    index,
                }))
            }
        }
    }

    fn mark_tab_place<T>(
        &self,
        painter: &egui::Painter,
        ws: &Workspaces<T>,
        drag: Drag,
        place: &Place,
        colors: &ViewColors,
    ) {
        let Some(pane) = self
            .geometry
            .panes
            .iter()
            .find(|pg| pg.group == place.group && pg.slot == place.slot)
        else {
            return;
        };
        let Drag::Tab(tab) = drag else { return };
        let Some(data) = ws.group(place.group).and_then(|g| g.pane(place.slot)) else {
            return;
        };
        let others: Vec<TabId> = data
            .tabs
            .iter()
            .map(|t| t.id)
            .filter(|t| *t != tab)
            .collect();
        let shown: Vec<&(TabId, Rect)> = pane.tabs.iter().filter(|(id, _)| *id != tab).collect();
        let before = others.get(place.index);
        let x = match before.and_then(|b| shown.iter().find(|(id, _)| id == b)) {
            Some((_, r)) => Some(r.min.x),
            None => shown
                .last()
                .map(|(_, r)| r.max.x)
                .or(Some(pane.bar.min.x + 1.0)),
        };
        match x {
            Some(x)
                if pane.bar.contains(egui::pos2(
                    x.clamp(pane.bar.min.x, pane.bar.max.x),
                    pane.bar.center().y,
                )) =>
            {
                painter.vline(x, pane.bar.y_range(), Stroke::new(2.0, colors.accent));
            }
            _ => {}
        }
        painter.rect_stroke(
            pane.rect,
            0.0,
            Stroke::new(1.5, colors.accent),
            egui::StrokeKind::Inside,
        );
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Tab(Place),
    GroupChip(WorkspaceId),
    GroupIndex(usize),
}

/// Dropping a tab where it already is changes nothing.
fn is_noop<T>(ws: &Workspaces<T>, tab: TabId, to: &Place) -> bool {
    let Some((g, s)) = ws.find(tab) else {
        return true;
    };
    if g != to.group || s != to.slot {
        return false;
    }
    ws.group(g)
        .and_then(|g| g.pane(s))
        .and_then(|p| p.index_of(tab))
        .is_some_and(|i| i == to.index)
}

/// The entries that are wanted and have something to do for one tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) close: bool,
    pub(crate) left: bool,
    pub(crate) right: bool,
    pub(crate) others: bool,
    pin: bool,
    duplicate: bool,
    move_to_group: bool,
}

impl Offer {
    pub(crate) fn of<T>(wanted: TabMenu, group: &Workspace<T>, tab: TabId) -> Self {
        // Pinned tabs are not closed by these entries, so they do not count.
        let (mut left, mut right) = (false, false);
        for slot in 0..4 {
            let Some(pane) = group.pane(Slot(slot)) else {
                continue;
            };
            let Some(at) = pane.index_of(tab) else {
                continue;
            };
            for (i, other) in pane.tabs.iter().enumerate() {
                if !other.pinned {
                    left |= i < at;
                    right |= i > at;
                }
            }
        }
        Self {
            close: wanted.close,
            left: wanted.close_left && left,
            right: wanted.close_right && right,
            others: wanted.close_others && (left || right),
            pin: wanted.pin,
            duplicate: wanted.duplicate,
            move_to_group: wanted.move_to_group,
        }
    }

    fn closing(&self) -> bool {
        self.close || self.left || self.right || self.others
    }

    fn anything(&self) -> bool {
        self.closing() || self.pin || self.duplicate || self.move_to_group
    }
}

fn tab_menu<T>(
    ui: &mut Ui,
    ws: &Workspaces<T>,
    group: &Workspace<T>,
    tab: &Tab<T>,
    offer: &Offer,
    host: &mut dyn ViewHost<T>,
    events: &mut Vec<Event>,
) {
    let chosen = std::cell::Cell::new(None);
    let item = |ui: &mut Ui, icon: &str, text: &str, action: TabAction| {
        if kit_icons::menu_item(ui, Some(icon), text).clicked() {
            chosen.set(Some(action));
            ui.close();
        }
    };
    if offer.closing() {
        kit_icons::sub_menu(ui, Some("tab.close"), t("ws.tab.close_menu"), |ui| {
            if offer.close {
                item(ui, "tab.close", t("ws.tab.close"), TabAction::Close);
            }
            if offer.left {
                let text = t("ws.tab.close_left");
                item(ui, "nav.back", text, TabAction::CloseToLeft);
            }
            if offer.right {
                let text = t("ws.tab.close_right");
                item(ui, "nav.forward", text, TabAction::CloseToRight);
            }
            if offer.others {
                let text = t("ws.tab.close_others");
                item(ui, "tab.closeAll", text, TabAction::CloseOthers);
            }
        });
    }
    if offer.closing() && (offer.pin || offer.duplicate) {
        ui.separator();
    }
    if offer.pin {
        let (icon, text) = if tab.pinned {
            ("tab.pinned", "ws.tab.unpin")
        } else {
            ("tab.pin", "ws.tab.pin")
        };
        item(ui, icon, t(text), TabAction::TogglePin);
    }
    if offer.duplicate {
        item(ui, "copy", t("ws.tab.duplicate"), TabAction::Duplicate);
    }
    if offer.move_to_group {
        if offer.closing() || offer.pin || offer.duplicate {
            ui.separator();
        }
        let label = t("ws.tab.move_to_group");
        kit_icons::sub_menu(ui, Some("tab.move"), label, |ui| {
            let mut any = false;
            for g in ws.groups().iter().filter(|g| g.id != group.id) {
                any = true;
                let response = kit_icons::menu_item(ui, None, &g.name);
                if !g.icon.is_empty() {
                    // In the room the entry keeps free for an icon.
                    let left = response.rect.left() + ui.spacing().button_padding.x;
                    let center = pos2(left + 8.0, response.rect.center().y);
                    let rect = Rect::from_center_size(center, vec2(16.0, 16.0));
                    let color = Color32::from_hex(&g.color).unwrap_or(ui.visuals().text_color());
                    host.paint_group_icon(ui, &g.icon, rect, color);
                }
                if response.clicked() {
                    chosen.set(Some(TabAction::MoveToGroup(g.id)));
                    ui.close();
                }
            }
            if any {
                ui.separator();
            }
            item(ui, "add", t("ws.tab.new_group"), TabAction::MoveToNewGroup);
        });
    }
    if let Some(action) = chosen.get() {
        events.push(Event::Tab(tab.id, action));
    }
}
