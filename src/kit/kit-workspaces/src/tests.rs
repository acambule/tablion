use crate::*;

type W = Workspaces<String>;

fn at(group: WorkspaceId, slot: u8, index: usize) -> Place {
    Place {
        group,
        slot: Slot(slot),
        index,
    }
}

fn names(w: &W, g: WorkspaceId, slot: u8) -> Vec<String> {
    w.group(g)
        .and_then(|g| g.pane(Slot(slot)))
        .map(|p| p.tabs.iter().map(|t| t.data.clone()).collect())
        .unwrap_or_default()
}

/// The rules every state must keep.
fn check(w: &W) {
    let mut seen = std::collections::HashSet::new();
    assert!(w.active().is_some(), "active group exists");
    for g in w.groups() {
        assert_eq!(g.panes.len(), 4);
        assert!(g.split.shows(g.active), "focus is on a shown pane");
        for p in &g.panes {
            let pinned = p.pinned_count();
            assert!(
                p.tabs.iter().skip(pinned).all(|t| !t.pinned),
                "pinned first"
            );
            for t in &p.tabs {
                assert!(seen.insert(t.id), "tab ids unique");
            }
            match p.active {
                Some(a) => assert!(p.index_of(a).is_some()),
                None => assert!(p.tabs.is_empty()),
            }
        }
    }
}

fn two_tabs() -> (W, WorkspaceId, TabId, TabId) {
    let mut w = W::new("Main", "");
    let g = w.active_id();
    let a = w.open_tab(at(g, 0, 0), "a".into()).unwrap();
    let b = w.open_tab(at(g, 0, 9), "b".into()).unwrap();
    (w, g, a, b)
}

#[test]
fn opening_makes_the_tab_shown() {
    let (w, g, a, b) = two_tabs();
    assert_eq!(names(&w, g, 0), ["a", "b"]);
    assert_eq!(w.focused_tab().map(|t| t.id), Some(b));
    assert_ne!(a, b);
    check(&w);
}

#[test]
fn closing_shows_the_neighbour_and_ids_are_not_reused() {
    let (mut w, g, a, b) = two_tabs();
    let closed = w.close_tab(b).unwrap();
    assert_eq!(closed.place.index, 1);
    assert_eq!(w.focused_tab().map(|t| t.id), Some(a));
    let c = w.open_tab(at(g, 0, 5), "c".into()).unwrap();
    assert_ne!(c, b);
    w.close_tab(a).unwrap();
    w.close_tab(c).unwrap();
    assert!(w.focused_tab().is_none());
    assert_eq!(w.close_tab(c).unwrap_err(), WorkspaceError::NoSuchTab);
    check(&w);
}

#[test]
fn reopen_restores_place_and_id() {
    let (mut w, g, _a, b) = two_tabs();
    let c = w.open_tab(at(g, 0, 2), "c".into()).unwrap();
    let closed = w.close_tab(b).unwrap();
    assert_eq!(w.reopen(closed).unwrap(), b);
    assert_eq!(names(&w, g, 0), ["a", "b", "c"]);
    assert_eq!(w.focused_tab().map(|t| t.id), Some(b));
    let _ = c;
    check(&w);
}

#[test]
fn pinned_tabs_stay_first() {
    let (mut w, g, a, b) = two_tabs();
    let c = w.open_tab(at(g, 0, 2), "c".into()).unwrap();
    w.set_pinned(c, true).unwrap();
    assert_eq!(names(&w, g, 0), ["c", "a", "b"]);
    w.set_pinned(a, true).unwrap();
    assert_eq!(names(&w, g, 0), ["c", "a", "b"]);
    // An unpinned tab cannot be dropped before the pinned ones; a pinned one not behind them.
    w.move_tab(b, at(g, 0, 0)).unwrap();
    assert_eq!(names(&w, g, 0), ["c", "a", "b"]);
    w.move_tab(c, at(g, 0, 9)).unwrap();
    assert_eq!(names(&w, g, 0), ["a", "c", "b"]);
    w.set_pinned(c, false).unwrap();
    assert_eq!(names(&w, g, 0), ["a", "c", "b"]);
    check(&w);
}

#[test]
fn moving_between_panes_and_groups_keeps_the_id() {
    let (mut w, g, a, b) = two_tabs();
    w.set_split(g, Split::Two).unwrap();
    w.move_tab(a, at(g, 1, 0)).unwrap();
    assert_eq!(names(&w, g, 0), ["b"]);
    assert_eq!(names(&w, g, 1), ["a"]);
    assert_eq!(w.find(a), Some((g, Slot(1))));
    let h = w.add_group("Other", "star");
    w.move_tab(b, at(h, 0, 0)).unwrap();
    assert_eq!(w.find(b), Some((h, Slot(0))));
    assert!(w.group(g).unwrap().pane(Slot(0)).unwrap().active.is_none());
    assert_eq!(
        w.move_tab(b, at(WorkspaceId(99), 0, 0)).unwrap_err(),
        WorkspaceError::NoSuchGroup
    );
    assert_eq!(
        w.find(b),
        Some((h, Slot(0))),
        "a refused move changes nothing"
    );
    check(&w);
}

#[test]
fn split_hides_panes_without_losing_tabs() {
    let (mut w, g, a, _b) = two_tabs();
    w.set_split(g, Split::Four).unwrap();
    w.move_tab(a, at(g, 3, 0)).unwrap();
    w.focus(g, Slot(3)).unwrap();
    w.set_split(g, Split::One).unwrap();
    assert_eq!(w.group(g).unwrap().active, Slot(0));
    assert_eq!(w.group(g).unwrap().last_split, Split::Four);
    assert_eq!(names(&w, g, 3), ["a"]);
    assert_eq!(w.focus(g, Slot(3)).unwrap_err(), WorkspaceError::NoSuchSlot);
    w.set_split(g, Split::Four).unwrap();
    w.focus(g, Slot(3)).unwrap();
    assert_eq!(w.focused_tab().map(|t| t.id), Some(a));
    check(&w);
}

#[test]
fn groups_are_added_moved_and_removed() {
    let (mut w, g, a, _b) = two_tabs();
    let h = w.add_group("H", "");
    let i = w.add_group("I", "");
    assert_eq!(w.active_id(), i);
    w.move_group(i, 0).unwrap();
    assert_eq!(
        w.groups().iter().map(|x| x.id).collect::<Vec<_>>(),
        [i, g, h]
    );
    w.remove_group(i).unwrap();
    assert_eq!(w.active_id(), g, "the neighbour is shown");
    w.remove_group(h).unwrap();
    assert_eq!(w.remove_group(g).unwrap_err(), WorkspaceError::LastGroup);
    assert!(w.tab(a).is_some());
    check(&w);
}

#[test]
fn duplicating_copies_tabs_with_new_ids() {
    let (mut w, g, a, b) = two_tabs();
    w.set_pinned(a, true).unwrap();
    let h = w.duplicate_group(g, "Copy", "").unwrap();
    assert_eq!(names(&w, h, 0), ["a", "b"]);
    let copy = w.group(h).unwrap().pane(Slot(0)).unwrap();
    assert!(copy.tabs.iter().all(|t| t.id != a && t.id != b));
    assert!(copy.tabs[0].pinned);
    assert_eq!(copy.active_tab().map(|t| t.data.as_str()), Some("b"));
    check(&w);
}

#[test]
fn json_round_trip_and_refusals() {
    let (mut w, g, a, _b) = two_tabs();
    w.set_pinned(a, true).unwrap();
    w.set_split(g, Split::Two).unwrap();
    let back = W::from_json(&w.to_json()).unwrap();
    assert_eq!(back, w);

    assert!(matches!(W::from_json("{"), Err(LoadError::Unreadable(_))));
    let newer = w.to_json().replace("\"schema\": 1", "\"schema\": 2");
    assert!(matches!(W::from_json(&newer), Err(LoadError::TooNew(2))));
    let twice = w.to_json().replace("\"id\": 2", "\"id\": 1");
    assert!(matches!(W::from_json(&twice), Err(LoadError::Invalid(_))));
}

#[test]
fn damage_that_can_be_repaired_is() {
    let (w, g, _a, _b) = two_tabs();
    let mut v: serde_json::Value = serde_json::from_str(&w.to_json()).unwrap();
    v["state"]["groups"][0]["panes"][0]["active"] = serde_json::json!(999);
    v["state"]["groups"][0]["active"] = serde_json::json!(3);
    v["state"]["active"] = serde_json::json!(77);
    v["state"]["next_tab"] = serde_json::json!(1);
    let mut back = W::from_json(&v.to_string()).unwrap();
    check(&back);
    assert_eq!(back.active_id(), g);
    let fresh = back.open_tab(at(g, 0, 0), "x".into()).unwrap();
    assert!(back.tab(fresh).is_some());
    check(&back);
}

/// Random operations never break a rule and never lose or invent a tab.
#[test]
fn random_operations_keep_the_rules() {
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut w = W::new("Main", "");
    let mut live: Vec<TabId> = Vec::new();
    for step in 0..4000 {
        let groups: Vec<_> = w.groups().iter().map(|g| g.id).collect();
        let g = groups[next(groups.len())];
        let place = at(g, next(5) as u8, next(6));
        match next(12) {
            0..=2 => {
                if let Ok(id) = w.open_tab(place, format!("t{step}")) {
                    live.push(id);
                }
            }
            3 | 4 if !live.is_empty() => {
                let t = live[next(live.len())];
                if w.close_tab(t).is_ok() {
                    live.retain(|x| *x != t);
                }
            }
            5 if !live.is_empty() => {
                let _ = w.set_pinned(live[next(live.len())], next(2) == 0);
            }
            6 | 7 if !live.is_empty() => {
                let _ = w.move_tab(live[next(live.len())], place);
            }
            8 => {
                let s = [Split::One, Split::Two, Split::Four][next(3)];
                let _ = w.set_split(g, s);
            }
            9 => {
                let _ = w.focus(g, Slot(next(4) as u8));
            }
            10 if groups.len() < 6 => {
                if next(2) == 0 {
                    w.add_group("g", "");
                } else if let Ok(h) = w.duplicate_group(g, "c", "") {
                    live = w
                        .groups()
                        .iter()
                        .flat_map(|g| &g.panes)
                        .flat_map(|p| p.tabs.iter().map(|t| t.id))
                        .collect();
                    let _ = h;
                }
            }
            11 => {
                if let Ok(removed) = w.remove_group(g) {
                    let gone: Vec<_> = removed
                        .panes
                        .iter()
                        .flat_map(|p| p.tabs.iter().map(|t| t.id))
                        .collect();
                    live.retain(|t| !gone.contains(t));
                }
            }
            _ => {}
        }
        check(&w);
        assert_eq!(w.tab_count(), live.len());
    }
    assert_eq!(W::from_json(&w.to_json()).unwrap(), w);
}
