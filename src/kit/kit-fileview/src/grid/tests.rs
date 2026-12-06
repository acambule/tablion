use kit_app::egui::{Key, Rect, pos2, vec2};

use super::*;

fn icons(count: usize) -> Layout {
    // 3 columns of 104 x 96.
    Layout::new(GridMode::Icons, 1.0, vec2(330.0, 300.0), count)
}

fn compact(count: usize) -> Layout {
    // 3 rows of 24, columns of 220.
    Layout::new(GridMode::Compact, 1.0, vec2(500.0, 80.0), count)
}

#[test]
fn icon_tiles_fill_a_line_before_the_next() {
    let l = icons(7);
    assert_eq!(l.rect(0).min, pos2(0.0, 0.0));
    assert_eq!(l.rect(2).min, pos2(208.0, 0.0));
    assert_eq!(l.rect(3).min, pos2(0.0, 96.0));
    assert_eq!(l.content(), vec2(312.0, 288.0));
    assert_eq!(l.index_at(vec2(110.0, 100.0)), Some(4));
    // Behind the last tile and beside the lines there is nothing.
    assert_eq!(l.index_at(vec2(110.0, 200.0)), None);
    assert_eq!(l.index_at(vec2(320.0, 10.0)), None);
    assert_eq!(l.index_at(vec2(-1.0, 10.0)), None);
}

#[test]
fn compact_tiles_fill_a_column_before_the_next() {
    let l = compact(7);
    assert_eq!(l.rect(2).min, pos2(0.0, 48.0));
    assert_eq!(l.rect(3).min, pos2(220.0, 0.0));
    assert_eq!(l.content(), vec2(660.0, 72.0));
    assert_eq!(l.index_at(vec2(230.0, 30.0)), Some(4));
    assert_eq!(l.index_at(vec2(450.0, 30.0)), None);
}

#[test]
fn only_the_lines_in_the_viewport_are_visible() {
    let l = icons(100);
    let view = Rect::from_min_size(pos2(0.0, 100.0), vec2(330.0, 100.0));
    // Lines 1 and 2 (y 96..288), three tiles each.
    assert_eq!(l.visible(view), 3..9);
    assert_eq!(
        l.visible(Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0))),
        0..3
    );
    let all = Rect::from_min_size(pos2(0.0, 0.0), vec2(330.0, 1.0e6));
    assert_eq!(l.visible(all), 0..100);
    let c = compact(10);
    assert_eq!(
        c.visible(Rect::from_min_size(pos2(230.0, 0.0), vec2(10.0, 80.0))),
        3..6
    );
}

#[test]
fn a_band_touches_the_tiles_it_overlaps() {
    let l = icons(9);
    let area = Rect::from_min_max(pos2(100.0, 90.0), pos2(110.0, 100.0));
    assert_eq!(l.indices_in(area), [0, 1, 3, 4]);
    let outside = Rect::from_min_max(pos2(400.0, 0.0), pos2(500.0, 10.0));
    assert!(l.indices_in(outside).is_empty());
}

#[test]
fn arrows_move_by_tile_and_stop_at_the_borders() {
    let l = icons(7);
    assert_eq!(l.step(4, Key::ArrowRight), 5);
    assert_eq!(l.step(5, Key::ArrowRight), 5, "no wrap to the next line");
    assert_eq!(l.step(3, Key::ArrowLeft), 3);
    assert_eq!(l.step(1, Key::ArrowDown), 4);
    assert_eq!(l.step(4, Key::ArrowDown), 4, "nothing below");
    assert_eq!(l.step(4, Key::ArrowUp), 1);
    assert_eq!(l.step(1, Key::ArrowUp), 1);
    assert_eq!(l.step(6, Key::ArrowRight), 6);

    let c = compact(7);
    assert_eq!(c.step(0, Key::ArrowDown), 1);
    assert_eq!(c.step(2, Key::ArrowDown), 2, "the column ends");
    assert_eq!(c.step(1, Key::ArrowRight), 4);
    assert_eq!(c.step(4, Key::ArrowLeft), 1);
    assert_eq!(c.step(0, Key::ArrowLeft), 0);
    assert_eq!(c.step(3, Key::ArrowUp), 3);
}

#[test]
fn an_empty_or_tiny_view_still_lays_out() {
    let l = Layout::new(GridMode::Icons, 1.0, vec2(0.0, 0.0), 0);
    assert_eq!(l.content(), vec2(104.0, 0.0));
    assert_eq!(l.index_at(vec2(1.0, 1.0)), None);
    assert_eq!(
        l.visible(Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0))),
        0..0
    );
    let z = Layout::new(GridMode::Compact, 3.0, vec2(10.0, 10.0), 5);
    assert_eq!(z.content(), vec2(660.0 * 5.0, 72.0));
}

mod interaction {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use kit_app::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput};
    use kit_fs::{Excludes, FolderTree, Fs};
    use kit_icons::IconManager;

    use super::super::*;

    struct Window {
        ctx: egui::Context,
        grid: GridState,
        tree: FolderTree,
        fs: Fs,
        icons: IconManager,
        time: f64,
        seen: Vec<TableEvent>,
        dir: PathBuf,
    }

    impl Drop for Window {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Window {
        fn new(mode: GridMode, names: &[&str]) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("kit-grid-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("sub")).unwrap();
            for name in names {
                std::fs::write(dir.join(name), name.as_bytes()).unwrap();
            }
            let mut tree = FolderTree::new(dir.clone(), Excludes::default(), false);
            tree.set_show_hidden(false);
            let mut w = Self {
                ctx: egui::Context::default(),
                grid: GridState {
                    mode,
                    ..GridState::default()
                },
                tree,
                fs: Fs::new(Arc::new(|| {})),
                icons: IconManager::new(),
                time: 1.0,
                seen: Vec::new(),
                dir,
            };
            let start = Instant::now();
            loop {
                w.frame(Vec::new());
                if !w.tree.busy() && w.grid.last_view != Rect::NOTHING {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(20), "waited too long");
                std::thread::sleep(Duration::from_millis(1));
            }
            w.frame(Vec::new());
            w
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.05;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 500.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            for e in self.fs.poll(10_000) {
                self.tree.apply(e);
            }
            let Self {
                ctx,
                grid,
                tree,
                fs,
                icons,
                seen,
                ..
            } = self;
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    seen.extend(grid.show(ui, tree, fs, icons));
                });
            });
            out.textures_delta.clear();
        }

        /// The middle of the tile of entry `i` on the screen.
        fn tile(&self, i: usize) -> Pos2 {
            self.grid.last_view.min + self.grid.layout.rect(i).center().to_vec2()
                - self.grid.last_offset
        }

        fn click(&mut self, p: Pos2, times: usize) {
            for _ in 0..times {
                let button = |pressed| Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                self.frame(vec![Event::PointerMoved(p)]);
                self.frame(vec![button(true)]);
                self.frame(vec![button(false)]);
            }
        }

        fn key(&mut self, key: Key) {
            self.frame(vec![Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn selected(&self) -> Vec<String> {
            self.grid
                .selected_paths(&self.tree)
                .iter()
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect()
        }
    }

    #[test]
    fn clicking_a_tile_selects_it_and_a_double_click_opens_it() {
        for mode in [GridMode::Icons, GridMode::Compact] {
            // Folders come first: sub, a.txt, b.txt.
            let mut w = Window::new(mode, &["a.txt", "b.txt"]);
            w.click(w.tile(1), 1);
            assert_eq!(w.selected(), ["a.txt"], "{mode:?}");
            w.time += 2.0;
            w.seen.clear();
            let p = w.tile(0);
            w.click(p, 1);
            w.frame(Vec::new());
            let p = w.tile(0);
            w.click(p, 1);
            assert!(
                w.seen.iter().any(|e| matches!(e, TableEvent::Enter(_))),
                "{mode:?}: {:?}",
                w.seen
            );
        }
    }

    #[test]
    fn arrows_walk_over_the_tiles_and_escape_lets_go() {
        let mut w = Window::new(GridMode::Icons, &["a.txt", "b.txt", "c.txt"]);
        w.click(w.tile(0), 1);
        assert_eq!(w.selected(), ["sub"]);
        w.key(Key::ArrowRight);
        assert_eq!(w.selected(), ["a.txt"]);
        w.key(Key::End);
        assert_eq!(w.selected(), ["c.txt"]);
        w.key(Key::ArrowLeft);
        assert_eq!(w.selected(), ["b.txt"]);
        w.key(Key::Escape);
        assert!(w.selected().is_empty());
    }

    #[test]
    fn a_click_beside_the_tiles_clears_the_selection() {
        let mut w = Window::new(GridMode::Icons, &["a.txt"]);
        w.click(w.tile(1), 1);
        assert_eq!(w.selected().len(), 1);
        let empty = w.grid.last_view.max - vec2(30.0, 30.0);
        w.click(empty, 1);
        assert!(w.selected().is_empty());
    }
}
