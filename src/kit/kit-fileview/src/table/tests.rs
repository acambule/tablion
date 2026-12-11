use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use kit_app::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use kit_fs::{Excludes, FolderTree, Fs};
use kit_icons::IconManager;

use super::*;

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("kit-table-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A window with a table on a folder.
struct Harness {
    ctx: egui::Context,
    table: TableState,
    tree: FolderTree,
    fs: Fs,
    icons: IconManager,
    time: f64,
    seen: Vec<TableEvent>,
    dropped: Vec<kit_dnd::Drop>,
    _dir: Temp,
}

impl Harness {
    fn new(files: &[&str], folders: &[&str]) -> Self {
        let dir = Temp::new();
        for f in files {
            std::fs::write(dir.0.join(f), f.as_bytes()).unwrap();
        }
        for d in folders {
            std::fs::create_dir_all(dir.0.join(d)).unwrap();
        }
        Self::on(dir)
    }

    fn on(dir: Temp) -> Self {
        let mut tree = FolderTree::new(dir.0.clone(), Excludes::default(), false);
        tree.set_show_hidden(false);
        let mut h = Self {
            ctx: egui::Context::default(),
            table: TableState::default(),
            tree,
            fs: Fs::new(Arc::new(|| {})),
            icons: IconManager::new(),
            time: 1.0,
            seen: Vec::new(),
            dropped: Vec::new(),
            _dir: dir,
        };
        // Until the folder has arrived and the layout has settled.
        let start = Instant::now();
        loop {
            h.frame(Vec::new(), Modifiers::NONE);
            if !h.tree.busy() && h.table.last_view != Rect::NOTHING {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "waited too long");
            std::thread::sleep(Duration::from_millis(1));
        }
        h.frame(Vec::new(), Modifiers::NONE);
        h
    }

    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        self.time += 0.05;
        let mut events = events;
        events.insert(0, Event::ModifiersChanged(modifiers));
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 500.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let Self {
            ctx,
            table,
            tree,
            fs,
            icons,
            seen,
            dropped,
            ..
        } = self;
        for e in fs.poll(10_000) {
            tree.apply(e);
        }
        let mut output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                seen.extend(table.show(ui, tree, fs, icons));
            });
            dropped.extend(kit_dnd::end_frame(ui.ctx()));
        });
        // Nothing is drawn here, so the textures need no upload.
        output.textures_delta.clear();
    }

    /// The middle of a row's cell in the column of the name (or `dx` more to the right).
    fn row_pos(&self, index: usize, dx: f32) -> Pos2 {
        let v = self.table.last_view;
        let h = self.table.last_row_height;
        pos2(
            v.min.x + 8.0 + dx,
            v.min.y + (index as f32 + 0.5) * h - self.table.last_offset,
        )
    }

    fn press(&mut self, at: Pos2, modifiers: Modifiers) {
        self.press_with(at, modifiers, PointerButton::Primary);
    }

    fn press_with(&mut self, at: Pos2, modifiers: Modifiers, button: PointerButton) {
        self.frame(vec![Event::PointerMoved(at)], modifiers);
        self.frame(
            vec![Event::PointerButton {
                pos: at,
                button,
                pressed: true,
                modifiers,
            }],
            modifiers,
        );
        self.frame(
            vec![Event::PointerButton {
                pos: at,
                button,
                pressed: false,
                modifiers,
            }],
            modifiers,
        );
        self.frame(Vec::new(), modifiers);
    }

    fn click_row(&mut self, index: usize, modifiers: Modifiers) {
        let at = self.row_pos(index, 40.0);
        self.press(at, modifiers);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers,
        };
        self.frame(vec![event(true)], modifiers);
        self.frame(vec![event(false)], modifiers);
        self.frame(Vec::new(), modifiers);
    }

    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.frame(vec![Event::Text(ch.to_string())], Modifiers::NONE);
            self.frame(Vec::new(), Modifiers::NONE);
        }
    }

    fn labels(&self) -> Vec<String> {
        self.tree
            .rows_cached()
            .iter()
            .map(|r| r.label.clone())
            .collect()
    }

    fn selected(&self) -> Vec<String> {
        self.tree
            .rows_cached()
            .iter()
            .filter(|r| self.table.selection.contains(r.id))
            .map(|r| r.label.clone())
            .collect()
    }

    fn focus_label(&self) -> Option<String> {
        let f = self.table.selection.focus()?;
        self.tree
            .rows_cached()
            .iter()
            .find(|r| r.id == f)
            .map(|r| r.label.clone())
    }
}

const SHIFT: Modifiers = Modifiers::SHIFT;
const CTRL: Modifiers = Modifiers::COMMAND;

#[test]
fn the_table_lists_folders_first_without_hidden_names() {
    let h = Harness::new(&["b.txt", "a.txt", ".secret"], &["zdir", "adir"]);
    assert_eq!(h.labels(), ["adir", "zdir", "a.txt", "b.txt"]);
}

#[test]
fn clicks_select_and_ctrl_and_shift_extend() {
    let mut h = Harness::new(&["a", "b", "c", "d", "e"], &[]);
    h.click_row(1, Modifiers::NONE);
    assert_eq!(h.selected(), ["b"]);
    h.click_row(3, CTRL);
    assert_eq!(h.selected(), ["b", "d"]);
    h.click_row(4, SHIFT);
    assert_eq!(h.selected(), ["d", "e"]);
    h.click_row(0, Modifiers::NONE);
    assert_eq!(h.selected(), ["a"]);
    // The empty space below the rows lets go of everything.
    let below = pos2(h.row_pos(0, 0.0).x + 300.0, h.table.last_view.max.y - 10.0);
    h.press(below, Modifiers::NONE);
    assert!(h.selected().is_empty());
    assert!(h.seen.contains(&TableEvent::Selected));
}

#[test]
fn the_keyboard_moves_extends_and_selects_all() {
    let mut h = Harness::new(&["a", "b", "c", "d", "e"], &[]);
    h.click_row(1, Modifiers::NONE);
    assert!(h.table.focused);
    h.key(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.selected(), ["c"]);
    h.key(Key::ArrowDown, SHIFT);
    h.key(Key::ArrowDown, SHIFT);
    assert_eq!(h.selected(), ["c", "d", "e"]);
    h.key(Key::Home, Modifiers::NONE);
    assert_eq!(h.selected(), ["a"]);
    h.key(Key::End, Modifiers::NONE);
    assert_eq!(h.selected(), ["e"]);
    h.key(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(h.selected(), ["e"], "stops at the bottom");
    h.key(Key::A, CTRL);
    assert_eq!(h.selected().len(), 5);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.selected().is_empty());
}

#[test]
fn typing_a_name_jumps_to_it() {
    let mut h = Harness::new(&["alpha", "beta", "bravo", "charlie"], &[]);
    h.click_row(0, Modifiers::NONE);
    h.type_text("br");
    assert_eq!(h.focus_label().as_deref(), Some("bravo"));
    assert_eq!(h.selected(), ["bravo"]);
}

#[test]
fn enter_and_double_click_open_files_and_enter_folders() {
    let mut h = Harness::new(&["a.txt"], &["dir"]);
    h.click_row(1, Modifiers::NONE);
    h.key(Key::Enter, Modifiers::NONE);
    let file = h.tree.root().join("a.txt");
    assert!(
        h.seen.contains(&TableEvent::Open(file.clone())),
        "{:?}",
        h.seen
    );
    h.click_row(0, Modifiers::NONE);
    h.key(Key::Enter, Modifiers::NONE);
    let dir = h.tree.root().join("dir");
    assert!(h.seen.contains(&TableEvent::Enter(dir)));
    h.seen.clear();
    // Two quick clicks, a while after the others (three in a row are a triple click).
    h.time += 2.0;
    let at = h.row_pos(1, 40.0);
    h.frame(vec![Event::PointerMoved(at)], Modifiers::NONE);
    for _ in 0..2 {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        h.frame(vec![button(true), button(false)], Modifiers::NONE);
    }
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(h.seen.contains(&TableEvent::Open(file)), "{:?}", h.seen);
}

#[test]
fn folders_open_in_place_with_the_chevron_and_the_arrow_keys() {
    let mut h = Harness::new(&[], &["dir"]);
    std::fs::write(h._dir.0.join("dir/inner.txt"), "x").unwrap();
    // The chevron of the first row.
    let at = h.row_pos(0, 4.0);
    h.press(at, Modifiers::NONE);
    let start = Instant::now();
    while h.labels() != ["dir", "inner.txt"] {
        h.frame(Vec::new(), Modifiers::NONE);
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            h.labels()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    // Left folds it up again.
    h.click_row(0, Modifiers::NONE);
    h.key(Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(h.labels(), ["dir"]);
    h.key(Key::ArrowRight, Modifiers::NONE);
    let start = Instant::now();
    while h.labels().len() < 2 {
        h.frame(Vec::new(), Modifiers::NONE);
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(1));
    }
    // Left on the child goes back to the folder.
    h.click_row(1, Modifiers::NONE);
    h.key(Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(h.focus_label().as_deref(), Some("dir"));
}

#[test]
fn a_rubber_band_selects_the_rows_it_touches() {
    let mut h = Harness::new(&["a", "b", "c", "d", "e", "f"], &[]);
    let v = h.table.last_view;
    // From the empty space right of the names, down across rows 1 to 3.
    let start = pos2(v.max.x - 30.0, h.row_pos(1, 0.0).y - 4.0);
    let end = pos2(v.max.x - 120.0, h.row_pos(3, 0.0).y + 4.0);
    h.frame(vec![Event::PointerMoved(start)], Modifiers::NONE);
    h.frame(
        vec![Event::PointerButton {
            pos: start,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    for k in 1..=4 {
        let p = start + (end - start) * (k as f32 / 4.0);
        h.frame(vec![Event::PointerMoved(p)], Modifiers::NONE);
    }
    assert!(h.table.selection.is_banding());
    assert_eq!(h.selected(), ["b", "c", "d"]);
    h.frame(
        vec![Event::PointerButton {
            pos: end,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(!h.table.selection.is_banding());
    assert_eq!(h.selected(), ["b", "c", "d"]);
}

#[test]
fn a_click_on_the_header_sorts_and_the_selection_follows_the_entries() {
    let mut h = Harness::new(&["a", "bbbb", "cc"], &[]);
    h.click_row(1, Modifiers::NONE);
    assert_eq!(h.selected(), ["bbbb"]);
    // The "Size" header: second visible column.
    let v = h.table.last_view;
    let name_width = h.table.widths(v.width() + 16.0)[0].1;
    let header = pos2(v.min.x + name_width + 20.0, v.min.y - 12.0);
    h.press(header, Modifiers::NONE);
    assert!(
        h.seen
            .iter()
            .any(|e| matches!(e, TableEvent::Sorted(s) if s.key == SortKey::Size && !s.descending)),
        "{:?}",
        h.seen
    );
    assert_eq!(h.labels(), ["a", "cc", "bbbb"]);
    assert_eq!(h.selected(), ["bbbb"], "the same entry, in another place");
    h.press(header, Modifiers::NONE);
    assert_eq!(h.labels(), ["bbbb", "cc", "a"]);
}

#[test]
fn columns_can_be_hidden_but_not_the_name() {
    let mut h = Harness::new(&["a"], &[]);
    h.table.set_visible(Column::Size, false);
    h.table.set_visible(Column::Name, false);
    assert!(!h.table.is_visible(Column::Size));
    assert!(h.table.is_visible(Column::Name));
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.table.widths(800.0).len(), 3);
}

#[test]
fn a_hundred_thousand_entries_cost_no_more_than_a_hundred() {
    let dir = Temp::new();
    for i in 0..100_000 {
        std::fs::write(dir.0.join(format!("file-{i:06}.txt")), "").unwrap();
    }
    let mut h = Harness::on(dir);
    assert_eq!(h.labels().len(), 100_000);
    // Frames while nothing changes.
    let start = Instant::now();
    for _ in 0..20 {
        h.frame(Vec::new(), Modifiers::NONE);
    }
    let per_frame = start.elapsed() / 20;
    eprintln!("a frame of the table with 100000 entries: {per_frame:?}");
    assert!(per_frame < Duration::from_millis(100), "{per_frame:?}");
    // Keyboard and selection work on the whole list.
    h.click_row(0, Modifiers::NONE);
    h.key(Key::End, Modifiers::NONE);
    assert_eq!(h.focus_label().as_deref(), Some("file-099999.txt"));
    h.key(Key::A, CTRL);
    assert_eq!(h.table.selection.len(), 100_000);
}

#[test]
fn a_new_folder_starts_at_the_top_and_can_select_where_one_came_from() {
    let mut h = Harness::new(&["a", "b", "c"], &[]);
    h.click_row(2, Modifiers::NONE);
    assert_eq!(h.selected(), ["c"]);
    let b = h.tree.root().join("b");
    h.table.reset(Some(b));
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.selected(), ["b"]);
    assert_eq!(h.focus_label().as_deref(), Some("b"));
    // Without a name nothing is selected.
    h.table.reset(None);
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(h.selected().is_empty());
    // A name that is not there is given up once the folder is read.
    h.table.reset(Some(PathBuf::from("/nowhere/x")));
    h.frame(Vec::new(), Modifiers::NONE);
    h.frame(Vec::new(), Modifiers::NONE);
    assert!(h.selected().is_empty() && h.table.pending_select.is_none());
}

#[test]
fn a_restored_selection_comes_back_once_the_folder_is_read() {
    let mut h = Harness::new(&["a", "b", "c"], &[]);
    let root = h.tree.root().to_owned();
    h.table.reset(None);
    h.table
        .restore(vec![root.join("a"), root.join("c"), root.join("gone")], 0.0);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.selected(), ["a", "c"]);
    assert!(h.table.pending_restore.is_none());
}

#[test]
fn the_zoom_stays_between_half_and_three_times_and_scales_the_rows() {
    let mut state = TableState::default();
    assert_eq!(state.zoom(), 1.0);
    state.zoom_by(10.0);
    assert_eq!(state.zoom(), MAX_ZOOM);
    state.zoom_by(0.001);
    assert_eq!(state.zoom(), MIN_ZOOM);
    state.set_zoom(f32::NAN);
    assert_eq!(state.zoom(), 1.0);

    let mut h = Harness::new(&["a", "b", "c", "d"], &[]);
    let normal = h.table.last_row_height;
    // The mouse wheel with Ctrl arrives as a zoom, over the list.
    let inside = h.row_pos(1, 40.0);
    h.frame(vec![Event::PointerMoved(inside)], Modifiers::NONE);
    h.frame(vec![Event::Zoom(2.0)], CTRL);
    h.frame(Vec::new(), Modifiers::NONE);
    assert_eq!(h.table.zoom(), 2.0);
    assert_eq!(h.table.last_row_height, normal * 2.0);
    // Clicks still land on the right row.
    h.click_row(2, Modifiers::NONE);
    assert_eq!(h.selected(), ["c"]);
    // Outside of the list the wheel does nothing to it.
    h.table.set_zoom(1.0);
    h.frame(vec![Event::PointerMoved(pos2(5.0, 5.0))], Modifiers::NONE);
    h.frame(vec![Event::Zoom(2.0)], CTRL);
    assert_eq!(h.table.zoom(), 1.0);
}

#[test]
fn the_secondary_button_selects_what_is_under_it_and_asks_for_a_menu() {
    let mut h = Harness::new(&["a", "b", "c"], &[]);
    h.click_row(0, Modifiers::NONE);
    // On another entry: that one is selected, and the application is asked for a menu there.
    let at = h.row_pos(2, 40.0);
    h.press_with(at, Modifiers::NONE, PointerButton::Secondary);
    assert_eq!(h.selected(), ["c"]);
    assert!(h.seen.contains(&TableEvent::Context(at)));
    // On an entry that is selected already: the selection stays (several can be selected).
    h.click_row(0, Modifiers::NONE);
    h.click_row(1, CTRL);
    h.seen.clear();
    let at = h.row_pos(1, 40.0);
    h.press_with(at, Modifiers::NONE, PointerButton::Secondary);
    assert_eq!(h.selected(), ["a", "b"]);
    assert!(h.seen.contains(&TableEvent::Context(at)));
    // On the empty place below: nothing is selected, and there is a menu for the folder.
    let below = pos2(h.row_pos(0, 0.0).x + 300.0, h.table.last_view.max.y - 10.0);
    h.seen.clear();
    h.press_with(below, Modifiers::NONE, PointerButton::Secondary);
    assert!(h.selected().is_empty());
    assert!(h.seen.contains(&TableEvent::Context(below)));
}

#[test]
fn the_middle_button_asks_to_open_a_folder_in_a_new_tab_and_nothing_else() {
    let mut h = Harness::new(&["f"], &["d"]);
    // The folders come first.
    let on_folder = h.row_pos(0, 40.0);
    h.press_with(on_folder, Modifiers::NONE, PointerButton::Middle);
    let opened = h
        .seen
        .iter()
        .any(|e| matches!(e, TableEvent::OpenInTab(p) if p.ends_with("d")));
    assert!(opened, "{:?}", h.seen);
    assert!(h.selected().is_empty(), "the selection stays as it was");
    // A file has no tab to open in.
    h.seen.clear();
    let on_file = h.row_pos(1, 40.0);
    h.press_with(on_file, Modifiers::NONE, PointerButton::Middle);
    assert!(!h.seen.iter().any(|e| matches!(e, TableEvent::OpenInTab(_))));
}

/// Presses on a row, moves to another and lets go there (or just before: `release` false).
fn drag_row(h: &mut Harness, from: usize, to: usize, mods: Modifiers, release: bool) {
    let a = h.row_pos(from, 40.0);
    let b = h.row_pos(to, 40.0);
    h.frame(vec![Event::PointerMoved(a)], mods);
    h.frame(
        vec![Event::PointerButton {
            pos: a,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: mods,
        }],
        mods,
    );
    for step in 1..=4 {
        let at = a + (b - a) * (step as f32 / 4.0);
        h.frame(vec![Event::PointerMoved(at)], mods);
    }
    h.frame(Vec::new(), mods);
    if release {
        h.frame(
            vec![Event::PointerButton {
                pos: b,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: mods,
            }],
            mods,
        );
    }
}

#[test]
fn dragging_an_entry_onto_a_folder_drops_it_there() {
    let mut h = Harness::new(&["a", "b"], &["sub"]);
    // Rows: sub, a, b. Dragging "a" selects it and carries only it.
    drag_row(&mut h, 1, 0, Modifiers::NONE, false);
    assert_eq!(h.selected(), ["a"]);
    let payload = kit_dnd::payload(&h.ctx).expect("a drag is on");
    assert_eq!(payload.items.len(), 1);
    assert!(payload.items[0].path.ends_with("a"));
    h.frame(
        vec![Event::PointerButton {
            pos: h.row_pos(0, 40.0),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
    );
    let drop = h.dropped.pop().expect("dropped");
    assert!(drop.folder.ends_with("sub"));
    assert!(!kit_dnd::is_active(&h.ctx));
    // The same keys as everywhere: Ctrl copies.
    drag_row(&mut h, 2, 0, Modifiers::CTRL, true);
    let drop = h.dropped.pop().expect("dropped");
    assert_eq!(drop.action, kit_dnd::Action::Copy);
}

#[test]
fn a_drag_of_the_selection_carries_all_of_it_and_nothing_is_taken_in_the_trash() {
    let mut h = Harness::new(&["a", "b", "c"], &["sub"]);
    h.click_row(1, Modifiers::NONE);
    h.click_row(2, CTRL);
    drag_row(&mut h, 2, 0, Modifiers::NONE, false);
    let payload = kit_dnd::payload(&h.ctx).expect("a drag is on");
    assert_eq!(payload.items.len(), 2);
    kit_dnd::cancel(&h.ctx);
    h.table.set_dnd_allowed(false);
    drag_row(&mut h, 1, 0, Modifiers::NONE, true);
    assert!(h.dropped.is_empty());
    assert!(!kit_dnd::is_active(&h.ctx));
}
