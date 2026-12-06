//! Which entries are selected, and which one has the keyboard focus. Pure logic, no user
//! interface. Everything is kept by [`EntryId`] (R2): the visible order (`ids`) is only a
//! parameter of one call and never stored, so a list that changes between two frames cannot make
//! a selection point at the wrong entry.

use std::collections::HashSet;

use kit_fs::EntryId;

/// Keys held while clicking or moving.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Selection {
    selected: HashSet<EntryId>,
    /// Where a range with Shift starts.
    anchor: Option<EntryId>,
    /// The entry the keyboard acts on.
    focus: Option<EntryId>,
    /// What was selected when a rubber band began, if it adds to it.
    band_base: Option<HashSet<EntryId>>,
}

fn position(ids: &[EntryId], id: EntryId) -> Option<usize> {
    ids.iter().position(|i| *i == id)
}

impl Selection {
    pub fn contains(&self, id: EntryId) -> bool {
        self.selected.contains(&id)
    }

    pub fn len(&self) -> usize {
        self.selected.len()
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    pub fn focus(&self) -> Option<EntryId> {
        self.focus
    }

    /// The selected entries in the order they are shown.
    pub fn in_order(&self, ids: &[EntryId]) -> Vec<EntryId> {
        ids.iter()
            .copied()
            .filter(|i| self.selected.contains(i))
            .collect()
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.focus = None;
        self.band_base = None;
    }

    pub fn select_all(&mut self, ids: &[EntryId]) {
        self.selected = ids.iter().copied().collect();
        self.anchor = ids.first().copied();
        self.focus = ids.last().copied();
    }

    /// A click on an entry. Plain: only this one. Ctrl: add or remove it. Shift: everything from
    /// the anchor to it (with Ctrl in addition to what is selected).
    pub fn click(&mut self, ids: &[EntryId], id: EntryId, mods: Mods) {
        if mods.shift {
            self.range_to(ids, id, mods.ctrl);
        } else if mods.ctrl {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
            self.anchor = Some(id);
            self.focus = Some(id);
        } else {
            self.selected.clear();
            self.selected.insert(id);
            self.anchor = Some(id);
            self.focus = Some(id);
        }
    }

    /// Selects from the anchor to `id`. Without an anchor `id` alone.
    fn range_to(&mut self, ids: &[EntryId], id: EntryId, keep: bool) {
        let anchor = self.anchor.filter(|a| position(ids, *a).is_some());
        let anchor = anchor.unwrap_or(id);
        let (Some(a), Some(b)) = (position(ids, anchor), position(ids, id)) else {
            return;
        };
        if !keep {
            self.selected.clear();
        }
        let (from, to) = (a.min(b), a.max(b));
        self.selected
            .extend(ids.iter().skip(from).take(to - from + 1).copied());
        self.anchor = Some(anchor);
        self.focus = Some(id);
    }

    /// Moves the focus by `delta` entries (up and down arrows, page keys). Plain: selects the
    /// entry. Shift: extends the range. Ctrl: only the focus moves.
    pub fn move_focus(&mut self, ids: &[EntryId], delta: isize, mods: Mods) {
        let last = ids.len().saturating_sub(1);
        let current = self.focus.and_then(|f| position(ids, f));
        let target = match current {
            Some(i) => i.saturating_add_signed(delta).min(last),
            // Nothing has the focus yet: going down starts at the top, up at the bottom.
            None if delta >= 0 => 0,
            None => last,
        };
        self.focus_index(ids, target, mods);
    }

    /// Moves the focus to the entry at `index` (Home, End).
    pub fn focus_index(&mut self, ids: &[EntryId], index: usize, mods: Mods) {
        let Some(&id) = ids.get(index) else {
            return;
        };
        if mods.shift {
            self.range_to(ids, id, mods.ctrl);
        } else if mods.ctrl {
            self.focus = Some(id);
        } else {
            self.click(ids, id, Mods::default());
        }
    }

    /// Ctrl+Space: adds or removes the focused entry.
    pub fn toggle_focus(&mut self) {
        if let Some(id) = self.focus
            && !self.selected.remove(&id)
        {
            self.selected.insert(id);
        }
    }

    /// Drops entries that are no longer there (after a reload).
    pub fn retain(&mut self, ids: &[EntryId]) {
        let present: HashSet<EntryId> = ids.iter().copied().collect();
        self.selected.retain(|i| present.contains(i));
        self.anchor = self.anchor.filter(|i| present.contains(i));
        self.focus = self.focus.filter(|i| present.contains(i));
    }

    /// A rubber band begins. With `add` (Ctrl) what is selected stays.
    pub fn begin_band(&mut self, add: bool) {
        self.band_base = Some(if add {
            self.selected.clone()
        } else {
            HashSet::new()
        });
        if !add {
            self.selected.clear();
        }
    }

    /// The band covers `hits` now.
    pub fn update_band(&mut self, hits: &[EntryId]) {
        let Some(base) = &self.band_base else {
            return;
        };
        self.selected = base.iter().chain(hits).copied().collect();
        if let Some(first) = hits.first() {
            self.anchor = Some(*first);
            self.focus = hits.last().copied();
        }
    }

    pub fn end_band(&mut self) {
        self.band_base = None;
    }

    pub fn is_banding(&self) -> bool {
        self.band_base.is_some()
    }
}

/// Jumping to an entry by typing the beginning of its name.
#[derive(Debug, Clone, Default)]
pub struct TypeAhead {
    typed: String,
    last: f64,
}

/// A pause this long (in seconds) starts a new word.
const PAUSE: f64 = 1.0;

impl TypeAhead {
    /// Takes a typed character at time `now` (seconds). `labels` are the names in the order
    /// shown, `from` the position of the focus. Returns the position to go to.
    ///
    /// The same letter again and again goes from name to name that begin with it.
    pub fn press<'a>(
        &mut self,
        ch: char,
        now: f64,
        from: Option<usize>,
        labels: impl ExactSizeIterator<Item = &'a str> + Clone,
    ) -> Option<usize> {
        if now - self.last > PAUSE {
            self.typed.clear();
        }
        self.last = now;
        self.typed.extend(ch.to_lowercase());
        let n = labels.len();
        if n == 0 {
            return None;
        }
        let mut chars = self.typed.chars();
        let cycling = chars.next().is_some_and(|first| chars.all(|c| c == first));
        // Cycling starts behind the focus, a longer word at the focus itself.
        let start = match (from, cycling && self.typed.chars().count() > 1) {
            (Some(i), true) => i + 1,
            (Some(i), false) => i,
            (None, _) => 0,
        };
        let word: Vec<char> = if cycling && self.typed.chars().count() > 1 {
            self.typed.chars().take(1).collect()
        } else {
            self.typed.chars().collect()
        };
        (0..n).map(|k| (start + k) % n).find(|&i| {
            labels
                .clone()
                .nth(i)
                .is_some_and(|l| starts_with_ci(l, &word))
        })
    }

    pub fn reset(&mut self) {
        self.typed.clear();
    }
}

/// Whether `label` begins with `prefix` (already lower case), ignoring case.
fn starts_with_ci(label: &str, prefix: &[char]) -> bool {
    let mut lower = label.chars().flat_map(char::to_lowercase);
    prefix.iter().all(|p| lower.next() == Some(*p))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: u64) -> Vec<EntryId> {
        (0..n).map(EntryId::test).collect()
    }

    const PLAIN: Mods = Mods {
        ctrl: false,
        shift: false,
    };
    const CTRL: Mods = Mods {
        ctrl: true,
        shift: false,
    };
    const SHIFT: Mods = Mods {
        ctrl: false,
        shift: true,
    };

    fn chosen(s: &Selection, ids: &[EntryId]) -> Vec<u64> {
        s.in_order(ids).iter().map(|i| i.test_number()).collect()
    }

    #[test]
    fn clicks_select_toggle_and_extend() {
        let ids = ids(10);
        let mut s = Selection::default();
        s.click(&ids, ids[2], PLAIN);
        assert_eq!(chosen(&s, &ids), [2]);
        s.click(&ids, ids[5], CTRL);
        assert_eq!(chosen(&s, &ids), [2, 5]);
        s.click(&ids, ids[2], CTRL);
        assert_eq!(chosen(&s, &ids), [5]);
        // The anchor is the last entry clicked, also when Ctrl took it out of the selection.
        s.click(&ids, ids[8], SHIFT);
        assert_eq!(chosen(&s, &ids), [2, 3, 4, 5, 6, 7, 8]);
        s.click(&ids, ids[3], SHIFT);
        assert_eq!(chosen(&s, &ids), [2, 3]);
        s.click(
            &ids,
            ids[9],
            Mods {
                ctrl: true,
                shift: true,
            },
        );
        assert_eq!(chosen(&s, &ids), [2, 3, 4, 5, 6, 7, 8, 9]);
        s.click(&ids, ids[0], PLAIN);
        assert_eq!(chosen(&s, &ids), [0]);
    }

    #[test]
    fn shift_without_an_anchor_selects_the_one() {
        let ids = ids(5);
        let mut s = Selection::default();
        s.click(&ids, ids[3], SHIFT);
        assert_eq!(chosen(&s, &ids), [3]);
    }

    #[test]
    fn arrows_move_select_and_extend_and_stop_at_the_ends() {
        let ids = ids(4);
        let mut s = Selection::default();
        s.move_focus(&ids, 1, PLAIN);
        assert_eq!(chosen(&s, &ids), [0]);
        s.move_focus(&ids, 1, PLAIN);
        s.move_focus(&ids, 1, SHIFT);
        assert_eq!(chosen(&s, &ids), [1, 2]);
        s.move_focus(&ids, 99, SHIFT);
        assert_eq!(chosen(&s, &ids), [1, 2, 3]);
        s.move_focus(&ids, 1, PLAIN);
        assert_eq!(chosen(&s, &ids), [3]);
        // Ctrl moves the focus and leaves the selection alone; Ctrl+Space then adds.
        s.move_focus(&ids, -2, CTRL);
        assert_eq!(chosen(&s, &ids), [3]);
        assert_eq!(s.focus(), Some(ids[1]));
        s.toggle_focus();
        assert_eq!(chosen(&s, &ids), [1, 3]);
        s.focus_index(&ids, 0, PLAIN);
        assert_eq!(chosen(&s, &ids), [0]);
        // Up with nothing focused starts at the bottom.
        let mut fresh = Selection::default();
        fresh.move_focus(&ids, -1, PLAIN);
        assert_eq!(chosen(&fresh, &ids), [3]);
    }

    #[test]
    fn nothing_is_selected_in_an_empty_list() {
        let mut s = Selection::default();
        s.move_focus(&[], 1, PLAIN);
        s.select_all(&[]);
        assert!(s.is_empty() && s.focus().is_none());
    }

    #[test]
    fn a_reload_keeps_what_is_still_there_whatever_the_order() {
        let ids = ids(6);
        let mut s = Selection::default();
        s.click(&ids, ids[1], PLAIN);
        s.click(
            &ids,
            ids[4],
            Mods {
                ctrl: true,
                shift: false,
            },
        );
        // The list changes: 1 is gone, the others come in another order and with new ones.
        let after = vec![ids[5], EntryId::test(99), ids[4], ids[0]];
        s.retain(&after);
        assert_eq!(chosen(&s, &after), [4]);
        // The same ids select the same entries, wherever they are now.
        s.move_focus(&after, 1, PLAIN);
        assert_eq!(chosen(&s, &after), [0]);
    }

    #[test]
    fn a_rubber_band_replaces_or_adds() {
        let ids = ids(8);
        let mut s = Selection::default();
        s.click(&ids, ids[0], PLAIN);
        s.begin_band(false);
        s.update_band(&ids[2..4]);
        assert_eq!(chosen(&s, &ids), [2, 3]);
        s.update_band(&ids[2..6]);
        s.update_band(&ids[3..4]);
        assert_eq!(chosen(&s, &ids), [3]);
        s.end_band();
        s.click(&ids, ids[7], PLAIN);
        s.begin_band(true);
        s.update_band(&ids[1..3]);
        assert_eq!(chosen(&s, &ids), [1, 2, 7]);
        s.end_band();
        assert!(!s.is_banding());
    }

    fn names() -> Vec<&'static str> {
        vec!["alpha", "Apple", "beta", "Äpfel", "bravo", "Bravo2"]
    }

    #[test]
    fn typing_finds_the_name_and_a_pause_starts_over() {
        let mut t = TypeAhead::default();
        let n = names();
        assert_eq!(t.press('b', 0.0, None, n.iter().copied()), Some(2));
        assert_eq!(t.press('r', 0.3, Some(2), n.iter().copied()), Some(4));
        assert_eq!(t.press('a', 0.5, Some(4), n.iter().copied()), Some(4));
        // After a pause a new word begins.
        assert_eq!(t.press('a', 3.0, Some(4), n.iter().copied()), Some(0));
        assert_eq!(t.press('p', 3.2, Some(0), n.iter().copied()), Some(1));
        assert_eq!(t.press('x', 3.4, Some(1), n.iter().copied()), None);
    }

    #[test]
    fn the_same_letter_again_cycles_and_case_and_umlauts_do_not_matter() {
        let mut t = TypeAhead::default();
        let n = names();
        assert_eq!(t.press('b', 0.0, Some(0), n.iter().copied()), Some(2));
        assert_eq!(t.press('b', 0.2, Some(2), n.iter().copied()), Some(4));
        assert_eq!(t.press('b', 0.4, Some(4), n.iter().copied()), Some(5));
        assert_eq!(t.press('b', 0.6, Some(5), n.iter().copied()), Some(2));
        t.reset();
        assert_eq!(t.press('Ä', 5.0, None, n.iter().copied()), Some(3));
        assert_eq!(t.press('x', 9.0, None, std::iter::empty()), None);
    }
}
