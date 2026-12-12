//! Drawing of tab groups and splits.

use egui::{Align, Color32, Id, Layout, Rect, Sense, Stroke, TextStyle, Ui, UiBuilder, pos2, vec2};
use kit_layout::{Axis, Container, GroupId, Node, PanelId, TabGroup};

use super::drop::{Geometry, GroupGeo};
use super::{Action, DockColors, PanelHost};

/// Height of a tab bar.
pub const TAB_BAR_HEIGHT: f32 = 32.0;
/// Thickness of the grab area between the two halves of a split.
const SPLITTER: f32 = 4.0;
const TAB_MIN_WIDTH: f32 = 56.0;
const TAB_MAX_WIDTH: f32 = 180.0;
/// Space left and right of a tab title.
const PAD: f32 = 10.0;
/// Edge length of the close button.
const CLOSE: f32 = 16.0;

/// What drawing needs besides the `Ui`; collects what the user asked for.
pub(crate) struct Cx<'a> {
    pub host: &'a mut dyn PanelHost,
    pub colors: DockColors,
    pub actions: Vec<Action>,
    pub geo: Geometry,
    /// The group that has the focus.
    pub focused: Option<GroupId>,
    /// The tab that is being dragged.
    pub drag: Option<PanelId>,
    /// A tab drag that started in this frame.
    pub begin_drag: Option<PanelId>,
}

impl<'a> Cx<'a> {
    pub fn new(
        host: &'a mut dyn PanelHost,
        colors: DockColors,
        focused: Option<GroupId>,
        drag: Option<PanelId>,
    ) -> Self {
        Self {
            host,
            colors,
            actions: Vec::new(),
            geo: Geometry::default(),
            focused,
            drag,
            begin_drag: None,
        }
    }
}

/// The two halves of a split and the grab area between them. `ratio` is the share of the first
/// half of the space without the grab area.
pub fn split_rects(rect: Rect, axis: Axis, ratio: f32) -> (Rect, Rect, Rect) {
    match axis {
        Axis::Horizontal => {
            let first = ((rect.width() - SPLITTER) * ratio).round();
            let a = Rect::from_min_max(rect.min, pos2(rect.min.x + first, rect.max.y));
            let handle = Rect::from_min_max(
                pos2(a.max.x, rect.min.y),
                pos2(a.max.x + SPLITTER, rect.max.y),
            );
            let b = Rect::from_min_max(pos2(handle.max.x, rect.min.y), rect.max);
            (a, handle, b)
        }
        Axis::Vertical => {
            let first = ((rect.height() - SPLITTER) * ratio).round();
            let a = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + first));
            let handle = Rect::from_min_max(
                pos2(rect.min.x, a.max.y),
                pos2(rect.max.x, a.max.y + SPLITTER),
            );
            let b = Rect::from_min_max(pos2(rect.min.x, handle.max.y), rect.max);
            (a, handle, b)
        }
    }
}

/// The ratio that puts the grab area of a split under `pos`.
fn ratio_at(rect: Rect, axis: Axis, pos: egui::Pos2) -> f32 {
    let (offset, length) = match axis {
        Axis::Horizontal => (pos.x - rect.min.x, rect.width()),
        Axis::Vertical => (pos.y - rect.min.y, rect.height()),
    };
    ((offset - SPLITTER / 2.0) / (length - SPLITTER).max(1.0))
        .clamp(Node::MIN_RATIO, 1.0 - Node::MIN_RATIO)
}

/// Draws a node of the tree into `rect`; `path` leads to it from the root of the container.
pub(crate) fn node(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    container: Container,
    n: &Node,
    rect: Rect,
    path: &mut Vec<bool>,
) {
    match n {
        Node::Group(g) => group(ui, cx, container, g, rect),
        Node::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let (a, handle, b) = split_rects(rect, *axis, *ratio);
            path.push(false);
            node(ui, cx, container, first, a, path);
            path.pop();
            path.push(true);
            node(ui, cx, container, second, b, path);
            path.pop();
            let response = ui.interact(
                handle,
                Id::new(("kit_split", container, path.clone())),
                Sense::drag(),
            );
            let active = response.hovered() || response.dragged();
            if active {
                ui.ctx().set_cursor_icon(match axis {
                    Axis::Horizontal => egui::CursorIcon::ResizeHorizontal,
                    Axis::Vertical => egui::CursorIcon::ResizeVertical,
                });
            }
            if response.dragged()
                && let Some(p) = ui.ctx().pointer_latest_pos()
            {
                cx.actions.push(Action::Ratio {
                    container,
                    path: path.clone(),
                    ratio: ratio_at(rect, *axis, p),
                });
            }
            let color = if active {
                cx.colors.accent
            } else {
                cx.colors.splitter
            };
            ui.painter().rect_filled(handle, 0.0, color);
        }
    }
}

/// Space between the content of a panel and the edges of its area.
const BODY_PADDING: f32 = 10.0;

fn group(ui: &mut Ui, cx: &mut Cx<'_>, container: Container, g: &TabGroup, rect: Rect) {
    let colors = cx.colors;
    let bar = Rect::from_min_size(
        rect.min,
        vec2(
            rect.width(),
            (ui.text_style_height(&TextStyle::Body) + 12.0)
                .max(TAB_BAR_HEIGHT)
                .min(rect.height()),
        ),
    );
    let body = Rect::from_min_max(pos2(rect.min.x, bar.max.y), rect.max);
    ui.painter().rect_filled(bar, 0.0, colors.tab_bar);
    ui.painter().rect_filled(body, 0.0, colors.body);
    let focused = cx.focused == Some(g.id);

    let bar_painter = ui.painter_at(bar);
    let font = TextStyle::Body.resolve(ui.style());
    let mut x = bar.min.x;
    let mut tabs = Vec::new();
    for (i, id) in g.tabs.iter().enumerate() {
        if x >= bar.max.x {
            break; // no room: tab overflow is not handled yet
        }
        let active = i == g.active;
        let dragged = cx.drag.as_ref() == Some(id);
        let closable = cx.host.closable(id);
        let text_color = if dragged {
            colors.text_inactive.gamma_multiply(0.5)
        } else if active {
            colors.text_active
        } else {
            colors.text_inactive
        };
        let galley = bar_painter.layout_no_wrap(cx.host.title(id), font.clone(), text_color);
        let width = (galley.size().x + 2.0 * PAD + if closable { CLOSE } else { 0.0 })
            .clamp(TAB_MIN_WIDTH, TAB_MAX_WIDTH);
        let tab = Rect::from_min_size(pos2(x, bar.min.y), vec2(width, bar.height()));
        x += width;
        tabs.push((id.clone(), tab));

        let response = ui.interact(tab, Id::new(("kit_tab", &id.0)), Sense::click_and_drag());
        if response.clicked() {
            cx.actions.push(Action::Activate(id.clone()));
        }
        if response.middle_clicked() && closable {
            cx.actions.push(Action::Close(id.clone()));
        }
        if response.drag_started() {
            cx.begin_drag = Some(id.clone());
            cx.actions.push(Action::Activate(id.clone()));
        }
        let fill = if active {
            colors.tab_active
        } else if response.hovered() {
            colors.tab_hovered
        } else {
            colors.tab_bar
        };
        bar_painter.rect_filled(tab, 0.0, fill);
        if active {
            let line = if focused {
                colors.accent
            } else {
                colors.splitter
            };
            bar_painter.rect_filled(
                Rect::from_min_size(tab.min, vec2(tab.width(), 2.0)),
                0.0,
                line,
            );
        }
        let text_at = pos2(tab.min.x + PAD, tab.center().y - galley.size().y / 2.0);
        // The title is shortened by the clip rect of its own area, not wrapped.
        ui.painter_at(Rect::from_min_max(
            tab.min,
            pos2(
                tab.max.x - if closable { CLOSE + 4.0 } else { 4.0 },
                tab.max.y,
            ),
        ))
        .galley(text_at, galley, text_color);

        if closable {
            let close = Rect::from_center_size(
                pos2(tab.max.x - PAD / 2.0 - CLOSE / 2.0, tab.center().y),
                vec2(CLOSE, CLOSE),
            );
            let button = ui.interact(close, Id::new(("kit_tab_close", &id.0)), Sense::click());
            if button.clicked() {
                cx.actions.push(Action::Close(id.clone()));
            }
            if active || response.hovered() || button.hovered() {
                paint_cross(ui, close, button.hovered(), text_color, colors.tab_hovered);
            }
        }
    }

    // The free part of the bar: a double click in the center asks for a new tab.
    let free = Rect::from_min_max(pos2(x.min(bar.max.x), bar.min.y), bar.max);
    if free.width() > 0.0 {
        let response = ui.interact(free, Id::new(("kit_bar_free", g.id.0)), Sense::click());
        if response.double_clicked() && container == Container::Center {
            cx.actions.push(Action::NewTab(g.id));
        }
    }
    ui.painter().hline(
        bar.x_range(),
        bar.max.y - 0.5,
        Stroke::new(1.0, colors.splitter),
    );

    // The body.
    if let Some(active) = g.active_panel() {
        // The panel keeps a margin to the edges of its area.
        let inner = body.shrink(BODY_PADDING);
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        cx.host.ui(active, &mut child);
    }

    // A press anywhere in the group gives it the focus.
    let pressed_in = ui.input(|i| {
        i.pointer.primary_pressed() && i.pointer.hover_pos().is_some_and(|p| rect.contains(p))
    });
    if pressed_in && !focused {
        cx.actions.push(Action::Focus(g.id));
    }

    cx.geo.groups.push(GroupGeo {
        id: g.id,
        container,
        rect,
        bar,
        tabs,
    });
}

/// Draws the cross of a close button (the character "×" is missing in the fonts).
fn paint_cross(ui: &Ui, rect: Rect, hovered: bool, color: Color32, hover_fill: Color32) {
    let p = ui.painter();
    if hovered {
        p.rect_filled(rect, 3.0, hover_fill);
    }
    let c = rect.center();
    let d = 3.5;
    let stroke = Stroke::new(1.2, color);
    p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], stroke);
    p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], stroke);
}
