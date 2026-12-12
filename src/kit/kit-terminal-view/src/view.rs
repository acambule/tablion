//! Drawing and operating one terminal tab: the grid of cells with colors, cursor and selection,
//! keys, mouse, scrolling, pasting and copying.

use kit_app::egui::{
    self, Align2, Color32, CursorIcon, Event, EventFilter, FontId, PointerButton, Rect, Sense,
    Stroke, StrokeKind, pos2, text::LayoutJob, vec2,
};
use kit_app::{t, tf};
use kit_terminal::range_contains;
use kit_terminal::{Button, Key, Mode, Mods, MouseEvent, MouseKind, Pos, Selection, Terminal};

use crate::colors::{Look, look_of};
use crate::input::{Input, mods_of, read};

/// Width of the strip at the right for the scroll position.
const SCROLLBAR: f32 = 8.0;
/// So many lines one notch of the mouse wheel moves.
const WHEEL_LINES: f32 = 3.0;

/// One terminal.
pub(crate) struct Tab {
    pub number: u32,
    /// `None` while the shell has not started (or the start failed).
    pub term: Option<Terminal>,
    pub error: Option<String>,
    pub selection: Option<Selection>,
    /// The tab is to get the keyboard focus in the next frame.
    pub focus_request: bool,
    /// Paste was chosen in the menu; the next paste event belongs to the terminal.
    pub paste_requested: bool,
    /// Whether the grid had the focus in the last frame.
    pub focused: bool,
    scroll_acc: f32,
    mouse_down: Option<Button>,
}

impl Tab {
    pub fn new(number: u32) -> Self {
        Self {
            number,
            term: None,
            error: None,
            selection: None,
            focus_request: false,
            paste_requested: false,
            focused: false,
            scroll_acc: 0.0,
            mouse_down: None,
        }
    }
}

/// Colors and font.
pub(crate) struct Style {
    pub bg: Color32,
    pub fg: Color32,
    pub selection: Color32,
    pub cursor: Color32,
    /// A light theme: then the darker ANSI colors apply.
    pub light: bool,
    pub font_size: f32,
    pub copy_on_select: bool,
}

/// What the tab wants from the module.
#[derive(Default)]
pub(crate) struct Actions {
    pub new_terminal: bool,
    pub close: bool,
    pub restart: bool,
}

/// Draws the tab and reads the input.
pub(crate) fn show(ui: &mut egui::Ui, tab: &mut Tab, style: &Style) -> Actions {
    let mut actions = Actions::default();
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, style.bg);
    if tab.term.is_none() {
        let text = tab
            .error
            .clone()
            .unwrap_or_else(|| t("terminal.starting").to_owned());
        ui.painter().text(
            rect.min + vec2(12.0, 10.0),
            Align2::LEFT_TOP,
            text,
            FontId::monospace(style.font_size),
            style.fg,
        );
        return actions;
    }
    let font = FontId::monospace(style.font_size);
    let (cw, ch) = ui.fonts_mut(|f| (f.glyph_width(&font, '0'), f.row_height(&font)));
    let pad = vec2(8.0, 4.0);
    let inner = Rect::from_min_max(
        rect.min + pad,
        pos2(rect.max.x - pad.x - SCROLLBAR, rect.max.y - pad.y),
    );
    let cols = (inner.width() / cw).floor().max(2.0) as u16;
    let rows = (inner.height() / ch).floor().max(1.0) as u16;
    let grid = Rect::from_min_size(inner.min, vec2(f32::from(cols) * cw, f32::from(rows) * ch));
    let id = ui.id().with(("terminal", tab.number));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    if std::mem::take(&mut tab.focus_request)
        || (response.contains_pointer() && ui.input(|i| i.pointer.primary_pressed()))
    {
        response.request_focus();
    }
    let focused = response.has_focus();
    tab.focused = focused;
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }
    let term = tab.term.as_mut().expect("checked above");
    term.resize(rows, cols);

    let at = |term: &mut Terminal, p: egui::Pos2| -> Pos {
        let col = ((p.x - grid.min.x) / cw)
            .floor()
            .clamp(0.0, f32::from(cols) - 1.0) as u16;
        let row = ((p.y - grid.min.y) / ch)
            .floor()
            .clamp(0.0, f32::from(rows) - 1.0) as u16;
        Pos::new(term.line_at_row(row), col)
    };
    let cell_of = |p: egui::Pos2| -> (u16, u16) {
        (
            ((p.x - grid.min.x) / cw)
                .floor()
                .clamp(0.0, f32::from(cols) - 1.0) as u16,
            ((p.y - grid.min.y) / ch)
                .floor()
                .clamp(0.0, f32::from(rows) - 1.0) as u16,
        )
    };

    let events = ui.input(|i| i.events.clone());
    let shift_held = ui.input(|i| i.modifiers.shift);
    let forward_mouse = term.wants_mouse() && !shift_held;

    // ---- Keyboard
    if focused {
        let mut copy = false;
        for e in &events {
            match read(e, shift_held, tab.paste_requested) {
                Some(Input::Text(text)) => {
                    // An empty clipboard sends no paste event: the request is over.
                    tab.paste_requested = false;
                    if !term.screen().alternate_screen() {
                        term.scroll_to_bottom();
                    }
                    term.write(text.as_bytes());
                    tab.selection = None;
                }
                Some(Input::Key(key, mods)) => {
                    term.scroll_to_bottom();
                    if term.exit().is_some() {
                        if key == Key::Enter {
                            actions.restart = true;
                        }
                    } else {
                        term.key(key, mods);
                        tab.selection = None;
                    }
                }
                Some(Input::Copy) => copy = true,
                Some(Input::Paste(text)) => {
                    term.scroll_to_bottom();
                    term.paste(text);
                    tab.paste_requested = false;
                }
                Some(Input::RequestPaste) => {
                    tab.paste_requested = true;
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                }
                Some(Input::Page(direction)) => {
                    let page = rows.saturating_sub(1).max(1) as isize;
                    term.scroll_by(page * isize::from(direction));
                }
                None => {}
            }
        }
        if copy && let Some(sel) = tab.selection {
            let text = term.selected_text(&sel);
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
        // The terminal owns the keyboard: neither the application nor egui shall see it.
        ui.input_mut(|i| {
            i.events.retain(|e| {
                !matches!(
                    e,
                    Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_)
                )
            });
        });
    }

    // ---- Mouse: programs that read it
    let pointer = ui.input(|i| i.pointer.latest_pos());
    if forward_mouse {
        for e in &events {
            match e {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                } if grid.contains(*pos) || !*pressed => {
                    // A press on a dialog or a menu above the terminal is not one for it.
                    if *pressed && ui.ctx().layer_id_at(*pos) != Some(ui.layer_id()) {
                        continue;
                    }
                    let b = match button {
                        PointerButton::Primary => Button::Left,
                        PointerButton::Middle => Button::Middle,
                        PointerButton::Secondary => Button::Right,
                        _ => continue,
                    };
                    if *pressed && !grid.contains(*pos) {
                        continue;
                    }
                    let (col, row) = cell_of(*pos);
                    tab.mouse_down = if *pressed { Some(b) } else { None };
                    term.mouse(MouseEvent {
                        button: b,
                        kind: if *pressed {
                            MouseKind::Press
                        } else {
                            MouseKind::Release
                        },
                        col,
                        row,
                        mods: mods_of(*modifiers),
                    });
                }
                Event::PointerMoved(pos)
                    if grid.contains(*pos) && ui.ctx().layer_id_at(*pos) == Some(ui.layer_id()) =>
                {
                    let (col, row) = cell_of(*pos);
                    term.mouse(MouseEvent {
                        button: tab.mouse_down.unwrap_or(Button::None),
                        kind: MouseKind::Move,
                        col,
                        row,
                        mods: Mods::NONE,
                    });
                }
                _ => {}
            }
        }
    }

    // ---- Wheel
    if response.hovered() {
        let lines_now: f32 = events
            .iter()
            .map(|e| match e {
                Event::MouseWheel { unit, delta, .. } => match unit {
                    egui::MouseWheelUnit::Line => delta.y * WHEEL_LINES,
                    egui::MouseWheelUnit::Page => delta.y * f32::from(rows),
                    egui::MouseWheelUnit::Point => delta.y / ch,
                },
                _ => 0.0,
            })
            .sum();
        tab.scroll_acc += lines_now;
        let lines = tab.scroll_acc.trunc();
        tab.scroll_acc -= lines;
        let n = lines.abs() as usize;
        if n > 0 {
            let up = lines > 0.0;
            if forward_mouse {
                let (col, row) = pointer.map_or((0, 0), cell_of);
                for _ in 0..n.min(10) {
                    term.mouse(MouseEvent {
                        button: if up {
                            Button::WheelUp
                        } else {
                            Button::WheelDown
                        },
                        kind: MouseKind::Press,
                        col,
                        row,
                        mods: Mods::NONE,
                    });
                }
            } else if term.screen().alternate_screen() {
                for _ in 0..n.min(10) {
                    term.key(if up { Key::Up } else { Key::Down }, Mods::NONE);
                }
            } else {
                term.scroll_by(if up { n as isize } else { -(n as isize) });
            }
        }
    }

    // ---- Selecting with the mouse
    if !forward_mouse {
        if response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let start = at(term, origin);
            tab.selection = Some(term.start_selection(start, Mode::Chars));
        }
        if response.dragged_by(PointerButton::Primary)
            && let (Some(p), Some(mut sel)) = (pointer, tab.selection)
        {
            // Dragging beyond the edge scrolls.
            if p.y < grid.min.y {
                term.scroll_by(1);
                ui.ctx().request_repaint();
            } else if p.y > grid.max.y {
                term.scroll_by(-1);
                ui.ctx().request_repaint();
            }
            let head = at(term, p);
            term.extend_selection(&mut sel, head);
            tab.selection = Some(sel);
        }
        if response.drag_stopped() {
            match tab.selection {
                Some(sel) if sel.is_empty() => tab.selection = None,
                Some(sel) if style.copy_on_select => {
                    let text = term.selected_text(&sel);
                    if !text.is_empty() {
                        ui.ctx().copy_text(text);
                    }
                }
                _ => {}
            }
        }
        let click_at = response
            .interact_pointer_pos()
            .filter(|p| grid.contains(*p));
        if response.triple_clicked() {
            if let Some(p) = click_at {
                let pos = at(term, p);
                tab.selection = Some(term.start_selection(pos, Mode::Lines));
            }
        } else if response.double_clicked() {
            if let Some(p) = click_at {
                let pos = at(term, p);
                tab.selection = Some(term.start_selection(pos, Mode::Words));
            }
        } else if response.clicked() {
            tab.selection = None;
        }
        if matches!(tab.selection, Some(s) if s.mode != Mode::Chars)
            && response.clicked()
            && style.copy_on_select
            && let Some(sel) = tab.selection
        {
            let text = term.selected_text(&sel);
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
    }
    if response.hovered() && !forward_mouse {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }

    // ---- Drawing
    let top_line = term.line_at_row(0);
    let sel_range = tab.selection.map(|s| term.selection_range(&s));
    let scrolled = term.scroll_offset();
    let scrollback = term.scrollback_len();
    let exit = term.exit().cloned();
    let screen = term.screen();
    let (cur_row, cur_col) = screen.cursor_position();
    let show_cursor = scrolled == 0 && !screen.hide_cursor() && exit.is_none();
    let painter = ui.painter_at(rect);
    for row in 0..rows {
        let y = grid.min.y + f32::from(row) * ch;
        let abs = top_line + usize::from(row);
        let mut run: Option<(f32, String, Look)> = None;
        let flush = |run: &mut Option<(f32, String, Look)>| {
            if let Some((x, text, look)) = run.take()
                && (look.underline || text.chars().any(|c| c != ' '))
            {
                let mut job = LayoutJob::default();
                job.append(
                    &text,
                    0.0,
                    egui::TextFormat {
                        font_id: font.clone(),
                        color: look.fg,
                        italics: look.italic,
                        underline: if look.underline {
                            Stroke::new(1.0, look.fg)
                        } else {
                            Stroke::NONE
                        },
                        ..Default::default()
                    },
                );
                let galley = painter.layout_job(job);
                painter.galley(pos2(x, y), galley, look.fg);
            }
        };
        let mut col = 0u16;
        while col < cols {
            let cell = screen.cell(row, col);
            let (text, wide, continuation) = cell.map_or(("", false, false), |c| {
                (c.contents(), c.is_wide(), c.is_wide_continuation())
            });
            if continuation {
                col += 1;
                continue;
            }
            let mut look = look_of(screen, row, col, style);
            if sel_range.is_some_and(|r| range_contains(r, abs, col, cols - 1)) {
                look.bg = style.selection;
            }
            let on_cursor = show_cursor && focused && row == cur_row && col == cur_col;
            if on_cursor {
                look.bg = style.cursor;
                look.fg = style.bg;
            }
            let span = if wide { 2.0 } else { 1.0 };
            let x = grid.min.x + f32::from(col) * cw;
            if look.bg != style.bg {
                painter.rect_filled(
                    Rect::from_min_size(pos2(x, y), vec2(cw * span, ch)),
                    0.0,
                    look.bg,
                );
            }
            let glyph = if text.is_empty() { " " } else { text };
            if wide {
                flush(&mut run);
                run = Some((x, glyph.to_owned(), look));
                flush(&mut run);
            } else {
                match &mut run {
                    Some((_, s, l)) if *l == look => s.push_str(glyph),
                    _ => {
                        flush(&mut run);
                        run = Some((x, glyph.to_owned(), look));
                    }
                }
            }
            col += if wide { 2 } else { 1 };
        }
        flush(&mut run);
    }
    if show_cursor && !focused {
        let r = Rect::from_min_size(
            pos2(
                grid.min.x + f32::from(cur_col) * cw,
                grid.min.y + f32::from(cur_row) * ch,
            ),
            vec2(cw, ch),
        );
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, style.cursor), StrokeKind::Inside);
    }
    // Scroll position at the right edge
    if scrollback > 0 && (scrolled > 0 || response.hovered()) {
        let total = (scrollback + usize::from(rows)) as f32;
        let height = rect.height();
        let thumb = (height * f32::from(rows) / total).max(18.0);
        let top = rect.min.y + (scrollback - scrolled) as f32 / total * height;
        let alpha = if scrolled > 0 { 90 } else { 40 };
        painter.rect_filled(
            Rect::from_min_size(
                pos2(rect.max.x - SCROLLBAR + 2.0, top.min(rect.max.y - thumb)),
                vec2(4.0, thumb),
            ),
            2.0,
            Color32::from_white_alpha(alpha),
        );
    }
    if let Some(exit) = &exit {
        let code = exit.code.map_or_else(|| "?".to_owned(), |c| c.to_string());
        let text = tf("terminal.exited", &[("code", &code)]);
        let band = Rect::from_min_max(pos2(rect.min.x, rect.max.y - ch * 1.8), rect.max);
        painter.rect_filled(band, 0.0, Color32::from_black_alpha(170));
        painter.text(
            band.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            text,
            font.clone(),
            style.fg,
        );
    }

    // ---- Context menu
    if !forward_mouse {
        let has_selection = tab.selection.is_some();
        let mut copy = false;
        let mut paste = false;
        let mut select_all = false;
        kit_icons::context_menu(&response, |ui| {
            copy = ui
                .add_enabled(has_selection, egui::Button::new(t("terminal.copy")))
                .clicked();
            paste = ui.button(t("terminal.paste")).clicked();
            select_all = ui.button(t("terminal.select_all")).clicked();
            ui.separator();
            actions.new_terminal = ui.button(t("command.terminal.new")).clicked();
            actions.close = ui.button(t("terminal.close")).clicked();
            if copy || paste || select_all || actions.new_terminal || actions.close {
                ui.close();
            }
        });
        let term = tab.term.as_mut().expect("checked above");
        if copy && let Some(sel) = tab.selection {
            let text = term.selected_text(&sel);
            if !text.is_empty() {
                ui.ctx().copy_text(text);
            }
        }
        if paste {
            tab.paste_requested = true;
            tab.focus_request = true;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        if select_all {
            let last = term.scrollback_len() + usize::from(rows) - 1;
            let mut sel = Selection::new(Pos::new(0, 0), Mode::Chars);
            sel.head = Pos::new(last, cols - 1);
            tab.selection = Some(sel);
        }
    }
    actions
}
