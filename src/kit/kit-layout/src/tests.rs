use crate::*;

fn tool(id: &str) -> PanelId {
    PanelId::new(id)
}

fn sample() -> DockLayout {
    let mut l = DockLayout::new();
    for (id, c) in [
        ("explorer", Container::Left),
        ("search", Container::Left),
        ("props", Container::Right),
    ] {
        l.add_panel(tool(id), PanelKind::Side, c, None).unwrap();
    }
    for id in ["a.txt", "b.txt", "c.txt"] {
        l.add_panel(tool(id), PanelKind::Document, Container::Center, None)
            .unwrap();
    }
    l.validate().unwrap();
    l
}

fn tabs(l: &DockLayout, g: GroupId) -> Vec<&str> {
    l.group(g)
        .unwrap()
        .tabs
        .iter()
        .map(|p| p.0.as_str())
        .collect()
}

#[test]
fn add_respects_kind_and_duplicates() {
    let mut l = sample();
    assert!(matches!(
        l.add_panel(tool("x"), PanelKind::Document, Container::Left, None),
        Err(DockError::NotAllowed { .. })
    ));
    assert!(matches!(
        l.add_panel(tool("explorer"), PanelKind::Side, Container::Right, None),
        Err(DockError::DuplicatePanel(_))
    ));
    l.validate().unwrap();
}

#[test]
fn reorder_within_group() {
    let mut l = sample();
    let (_, g) = l.find_panel(&tool("a.txt")).unwrap();
    // move a to the back (behind c): index 3 = end
    l.move_panel(&tool("a.txt"), DropTarget::Tab { group: g, index: 3 })
        .unwrap();
    assert_eq!(tabs(&l, g), ["b.txt", "c.txt", "a.txt"]);
    assert_eq!(l.group(g).unwrap().active, 2);
    // move c to the front
    l.move_panel(&tool("c.txt"), DropTarget::Tab { group: g, index: 0 })
        .unwrap();
    assert_eq!(tabs(&l, g), ["c.txt", "b.txt", "a.txt"]);
    // moving to its own position changes nothing
    l.move_panel(&tool("b.txt"), DropTarget::Tab { group: g, index: 1 })
        .unwrap();
    l.move_panel(&tool("b.txt"), DropTarget::Tab { group: g, index: 2 })
        .unwrap();
    assert_eq!(tabs(&l, g), ["c.txt", "b.txt", "a.txt"]);
    l.validate().unwrap();
}

#[test]
fn split_center_and_collapse_back() {
    let mut l = sample();
    let (_, g) = l.find_panel(&tool("a.txt")).unwrap();
    l.move_panel(
        &tool("c.txt"),
        DropTarget::Split {
            group: g,
            side: Side::Right,
        },
    )
    .unwrap();
    l.validate().unwrap();
    assert_eq!(l.root(Container::Center).unwrap().groups().len(), 2);
    let (_, g2) = l.find_panel(&tool("c.txt")).unwrap();
    assert_ne!(g, g2);
    // Back into the first group: the second group becomes empty and disappears
    l.move_panel(&tool("c.txt"), DropTarget::Tab { group: g, index: 0 })
        .unwrap();
    assert!(matches!(l.root(Container::Center), Some(Node::Group(_))));
    assert_eq!(tabs(&l, g), ["c.txt", "a.txt", "b.txt"]);
    l.validate().unwrap();
}

#[test]
fn split_own_single_tab_group_is_noop() {
    let mut l = DockLayout::new();
    l.add_panel(tool("a"), PanelKind::Document, Container::Center, None)
        .unwrap();
    let before = l.clone();
    let (_, g) = l.find_panel(&tool("a")).unwrap();
    l.move_panel(
        &tool("a"),
        DropTarget::Split {
            group: g,
            side: Side::Left,
        },
    )
    .unwrap();
    assert_eq!(l, before);
}

#[test]
fn sidebar_rules() {
    let mut l = sample();
    let (_, g) = l.find_panel(&tool("explorer")).unwrap();
    // a document panel must not go into the sidebar
    assert!(matches!(
        l.move_panel(&tool("a.txt"), DropTarget::Tab { group: g, index: 0 }),
        Err(DockError::NotAllowed { .. })
    ));
    // Splitting sideways is forbidden in sidebars, stacking is allowed
    let before = l.clone();
    assert!(matches!(
        l.move_panel(
            &tool("search"),
            DropTarget::Split {
                group: g,
                side: Side::Left
            }
        ),
        Err(DockError::SplitNotAllowed { .. })
    ));
    assert_eq!(l, before, "an error must not change anything");
    l.move_panel(
        &tool("search"),
        DropTarget::Split {
            group: g,
            side: Side::Bottom,
        },
    )
    .unwrap();
    l.validate().unwrap();
    assert_eq!(l.root(Container::Left).unwrap().groups().len(), 2);
}

#[test]
fn move_between_sidebars_and_into_empty() {
    let mut l = sample();
    let (_, gr) = l.find_panel(&tool("props")).unwrap();
    l.move_panel(
        &tool("explorer"),
        DropTarget::Tab {
            group: gr,
            index: 0,
        },
    )
    .unwrap();
    assert_eq!(tabs(&l, gr), ["explorer", "props"]);
    // The left sidebar still contains "search"; empty it and fill it via Empty
    l.close_panel(&tool("search")).unwrap();
    assert!(l.root(Container::Left).is_none());
    l.move_panel(&tool("props"), DropTarget::Empty(Container::Left))
        .unwrap();
    assert_eq!(l.find_panel(&tool("props")).unwrap().0, Container::Left);
    assert!(
        l.move_panel(&tool("explorer"), DropTarget::Empty(Container::Left))
            .is_err()
    );
    l.validate().unwrap();
}

#[test]
fn close_fixes_active_and_focus() {
    let mut l = sample();
    let (_, g) = l.find_panel(&tool("a.txt")).unwrap();
    l.activate(&tool("c.txt")).unwrap();
    l.close_panel(&tool("c.txt")).unwrap();
    assert_eq!(l.group(g).unwrap().active, 1);
    l.close_panel(&tool("a.txt")).unwrap();
    l.close_panel(&tool("b.txt")).unwrap();
    assert!(l.root(Container::Center).is_none());
    l.validate().unwrap();
    assert!(l.close_panel(&tool("b.txt")).is_err());
}

#[test]
fn split_ratio_by_path() {
    let mut l = sample();
    let (_, g) = l.find_panel(&tool("a.txt")).unwrap();
    l.move_panel(
        &tool("b.txt"),
        DropTarget::Split {
            group: g,
            side: Side::Bottom,
        },
    )
    .unwrap();
    l.set_split_ratio(Container::Center, &[], 0.4);
    l.set_split_ratio(Container::Center, &[], 5.0);
    let Some(Node::Split { ratio, .. }) = l.root(Container::Center) else {
        panic!()
    };
    assert!((*ratio - 0.95).abs() < 1e-6);
    l.set_split_ratio(Container::Center, &[true, true], 0.5); // invalid path: ignored
    l.validate().unwrap();
}

#[test]
fn json_roundtrip_and_rejects_garbage() {
    let mut l = sample();
    let (_, g) = l.find_panel(&tool("a.txt")).unwrap();
    l.move_panel(
        &tool("c.txt"),
        DropTarget::Split {
            group: g,
            side: Side::Top,
        },
    )
    .unwrap();
    let back = DockLayout::from_json(&l.to_json()).unwrap();
    assert_eq!(l, back);
    assert!(DockLayout::from_json("{}").is_err());
    // document panel smuggled into a sidebar -> rejected
    let bad = l.to_json().replace("\"Side\"", "\"Canvas\"");
    assert!(DockLayout::from_json(&bad).is_err());
}

/// Random sequences of operations must never violate the invariants.
#[test]
fn random_operations_keep_invariants() {
    let mut seed = 0x2545F4914F6CDD1Du64;
    let mut rnd = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut l = sample();
    let names = [
        "explorer", "search", "props", "a.txt", "b.txt", "c.txt", "ghost", "term", "out",
    ];
    for step in 0..5000 {
        let p = tool(names[rnd(names.len())]);
        let groups: Vec<GroupId> = Container::ALL
            .into_iter()
            .filter_map(|c| l.root(c))
            .flat_map(|r| r.groups().into_iter().map(|g| g.id))
            .collect();
        let target = match rnd(3) {
            0 if !groups.is_empty() => DropTarget::Tab {
                group: groups[rnd(groups.len())],
                index: rnd(6),
            },
            1 if !groups.is_empty() => DropTarget::Split {
                group: groups[rnd(groups.len())],
                side: [Side::Left, Side::Right, Side::Top, Side::Bottom][rnd(4)],
            },
            _ => DropTarget::Empty(Container::ALL[rnd(4)]),
        };
        let before = l.clone();
        match rnd(10) {
            0 => {
                let _ = l.close_panel(&p);
                // create it again so the pool does not run dry
                let kind = if p.0.ends_with(".txt") {
                    PanelKind::Document
                } else {
                    PanelKind::Flex
                };
                let c = if kind == PanelKind::Document {
                    Container::Center
                } else {
                    [Container::Left, Container::Right, Container::Bottom][rnd(3)]
                };
                let _ = l.add_panel(p, kind, c, None);
            }
            _ => {
                if l.move_panel(&p, target).is_err() {
                    assert_eq!(l, before, "step {step}: error changed the layout");
                }
            }
        }
        l.validate().unwrap_or_else(|e| panic!("step {step}: {e}"));
    }
}

#[test]
fn replacing_a_panel_keeps_its_place_group_and_makes_the_new_one_active() {
    let mut l = sample();
    let (_, g) = l.find_panel(&tool("b.txt")).unwrap();
    l.activate(&tool("a.txt")).unwrap();
    l.replace_panel(&tool("b.txt"), tool("new.txt")).unwrap();
    assert_eq!(tabs(&l, g), ["a.txt", "new.txt", "c.txt"]);
    assert_eq!(l.group(g).unwrap().active_panel(), Some(&tool("new.txt")));
    assert!(l.find_panel(&tool("b.txt")).is_none());
    assert_eq!(l.kind_of(&tool("new.txt")), Some(PanelKind::Document));
    assert_eq!(l.kind_of(&tool("b.txt")), None);
    assert_eq!(l.focused_group(), Some(g));
    l.validate().unwrap();
}

#[test]
fn replacing_refuses_unknown_and_duplicate_panels_and_changes_nothing() {
    let mut l = sample();
    let before = l.clone();
    assert!(matches!(
        l.replace_panel(&tool("nope"), tool("x")),
        Err(DockError::UnknownPanel(_))
    ));
    assert!(matches!(
        l.replace_panel(&tool("a.txt"), tool("c.txt")),
        Err(DockError::DuplicatePanel(_))
    ));
    assert_eq!(l, before);
}

#[test]
fn replacing_the_only_tab_of_a_group_leaves_the_group_valid() {
    let mut l = DockLayout::new();
    l.add_panel(
        tool("only.txt"),
        PanelKind::Document,
        Container::Center,
        None,
    )
    .unwrap();
    l.replace_panel(&tool("only.txt"), tool("next.txt"))
        .unwrap();
    l.validate().unwrap();
    assert_eq!(l.panels().count(), 1);
}

#[test]
fn the_bottom_area_takes_tools_but_no_canvas_panels() {
    let mut l = sample();
    l.add_panel(tool("terminal"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    assert!(matches!(
        l.add_panel(tool("x.txt"), PanelKind::Document, Container::Bottom, None),
        Err(DockError::NotAllowed { .. })
    ));
    assert_eq!(
        l.find_panel(&tool("terminal")).map(|(c, _)| c),
        Some(Container::Bottom)
    );
    l.validate().unwrap();
}

#[test]
fn the_bottom_area_splits_only_side_by_side() {
    let mut l = sample();
    l.add_panel(tool("terminal"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    l.add_panel(tool("output"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    let (_, g) = l.find_panel(&tool("terminal")).unwrap();
    for side in [Side::Top, Side::Bottom] {
        assert!(matches!(
            l.move_panel(&tool("output"), DropTarget::Split { group: g, side }),
            Err(DockError::SplitNotAllowed { .. })
        ));
    }
    l.move_panel(
        &tool("output"),
        DropTarget::Split {
            group: g,
            side: Side::Right,
        },
    )
    .unwrap();
    assert_eq!(l.root(Container::Bottom).unwrap().groups().len(), 2);
    l.validate().unwrap();
}

#[test]
fn a_vertical_split_in_the_bottom_area_is_invalid() {
    let mut l = sample();
    l.add_panel(tool("terminal"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    l.add_panel(tool("output"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    let (_, g) = l.find_panel(&tool("terminal")).unwrap();
    l.move_panel(
        &tool("output"),
        DropTarget::Split {
            group: g,
            side: Side::Right,
        },
    )
    .unwrap();
    let json = l.to_json().replace("\"Horizontal\"", "\"Vertical\"");
    // The document area has no split here, so this only affects the bottom area.
    assert!(DockLayout::from_json(&json).is_err());
}

#[test]
fn the_bottom_area_is_shown_only_with_panels_and_when_visible() {
    let mut l = sample();
    assert!(!l.bottom_shown());
    l.add_panel(tool("terminal"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    assert!(l.bottom_shown());
    l.set_visible(Container::Bottom, false);
    assert!(!l.bottom_shown());
    l.set_visible(Container::Bottom, true);
    l.close_panel(&tool("terminal")).unwrap();
    assert!(!l.bottom_shown());
}

#[test]
fn the_bottom_height_has_a_minimum_and_ignores_garbage() {
    let mut l = sample();
    assert_eq!(l.bottom_height(), DockLayout::DEFAULT_BOTTOM_HEIGHT);
    l.set_bottom_height(10.0);
    assert_eq!(l.bottom_height(), DockLayout::MIN_BOTTOM_HEIGHT);
    l.set_bottom_height(f32::NAN);
    assert_eq!(l.bottom_height(), DockLayout::MIN_BOTTOM_HEIGHT);
    l.set_bottom_height(300.0);
    assert_eq!(l.bottom_height(), 300.0);
}

#[test]
fn a_layout_saved_before_the_bottom_area_still_loads() {
    let l = sample();
    let mut v: serde_json::Value = serde_json::from_str(&l.to_json()).unwrap();
    v.as_object_mut().unwrap().remove("bottom");
    v.as_object_mut().unwrap().remove("document_focus");
    let loaded = DockLayout::from_json(&v.to_string()).unwrap();
    assert!(!loaded.bottom_shown());
    assert_eq!(loaded.bottom_height(), DockLayout::DEFAULT_BOTTOM_HEIGHT);
}

#[test]
fn the_bottom_area_survives_a_round_trip() {
    let mut l = sample();
    l.add_panel(tool("terminal"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    l.set_bottom_height(333.0);
    let back = DockLayout::from_json(&l.to_json()).unwrap();
    assert_eq!(back, l);
}

#[test]
fn the_document_group_stays_when_the_bottom_area_has_the_focus() {
    let mut l = sample();
    let (_, canvas) = l.find_panel(&tool("b.txt")).unwrap();
    l.focus_group(canvas);
    l.add_panel(tool("terminal"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    let (_, bottom) = l.find_panel(&tool("terminal")).unwrap();
    assert_eq!(l.focused_group(), Some(bottom), "focus in the bottom area");
    assert_eq!(l.document_group(), Some(canvas));
    // A new document goes into the document area, not the bottom one.
    l.add_panel(tool("d.txt"), PanelKind::Document, Container::Center, None)
        .unwrap();
    assert_eq!(l.find_panel(&tool("d.txt")).map(|(_, g)| g), Some(canvas));
}

#[test]
fn the_document_group_falls_back_when_its_group_disappears() {
    let mut l = sample();
    l.add_panel(tool("terminal"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    for id in ["a.txt", "b.txt", "c.txt"] {
        l.close_panel(&tool(id)).unwrap();
    }
    assert_eq!(l.document_group(), None);
    l.add_panel(tool("z.txt"), PanelKind::Document, Container::Center, None)
        .unwrap();
    assert_eq!(
        l.document_group(),
        l.find_panel(&tool("z.txt")).map(|(_, g)| g)
    );
}

#[test]
fn kinds_decide_where_a_panel_may_go() {
    let mut l = DockLayout::new();
    // Bottom stays at the bottom, the tools of the secondary sidebars belong left and right, chat panels may go anywhere.
    assert!(
        l.add_panel(tool("output"), PanelKind::Tool, Container::Bottom, None)
            .is_ok()
    );
    assert!(
        l.add_panel(tool("t2"), PanelKind::Tool, Container::Left, None)
            .is_err()
    );
    assert!(
        l.add_panel(tool("props"), PanelKind::Side, Container::Right, None)
            .is_ok()
    );
    assert!(
        l.add_panel(tool("s2"), PanelKind::Side, Container::Bottom, None)
            .is_err()
    );
    for c in [Container::Left, Container::Right, Container::Bottom] {
        let id = format!("chat-{c:?}");
        assert!(l.add_panel(tool(&id), PanelKind::Flex, c, None).is_ok());
    }
    // Dragging from the bottom to the left only works for the chat panel.
    let (_, g) = l.find_panel(&tool("chat-Left")).unwrap();
    assert!(
        l.can_move(&tool("output"), DropTarget::Tab { group: g, index: 0 })
            .is_err()
    );
    assert!(
        l.can_move(&tool("chat-Bottom"), DropTarget::Tab { group: g, index: 0 })
            .is_ok()
    );
    l.validate().unwrap();
}

#[test]
fn a_hidden_tool_is_known_but_in_no_group_and_comes_back_to_its_container() {
    let mut l = sample();
    let (c, g) = l.find_panel(&tool("props")).unwrap();
    assert_eq!(c, Container::Right);
    l.hide_panel(&tool("props")).unwrap();
    l.validate().unwrap();
    assert!(l.is_hidden(&tool("props")));
    assert!(l.find_panel(&tool("props")).is_none());
    assert!(l.group(g).is_none(), "the empty group is gone");
    assert_eq!(l.tools_of(Container::Right), [(tool("props"), false)]);
    // While hidden it cannot be moved, but it can be shown again: in the container it left.
    assert!(matches!(
        l.move_panel(&tool("props"), DropTarget::Empty(Container::Right)),
        Err(DockError::UnknownPanel(_))
    ));
    l.set_visible(Container::Right, false);
    l.show_panel(&tool("props")).unwrap();
    l.validate().unwrap();
    assert!(!l.is_hidden(&tool("props")));
    assert_eq!(l.find_panel(&tool("props")).unwrap().0, Container::Right);
    assert!(l.is_visible(Container::Right), "the side becomes visible");
    // Documents cannot be hidden; a hidden tool cannot be hidden a second time.
    assert!(l.hide_panel(&tool("a.txt")).is_err());
    l.hide_panel(&tool("props")).unwrap();
    assert!(l.hide_panel(&tool("props")).is_err());
    assert!(
        l.show_panel(&tool("explorer")).is_err(),
        "there is nothing to bring back for visible tools"
    );
}

#[test]
fn hidden_tools_are_listed_with_the_visible_ones_and_start_hidden_on_request() {
    let mut l = DockLayout::new();
    l.add_panel(tool("structure"), PanelKind::Side, Container::Right, None)
        .unwrap();
    l.add_hidden(tool("palette"), PanelKind::Side, Container::Right)
        .unwrap();
    l.add_hidden(tool("inspector"), PanelKind::Side, Container::Left)
        .unwrap();
    assert_eq!(
        l.tools_of(Container::Right),
        [(tool("structure"), true), (tool("palette"), false)]
    );
    assert_eq!(l.tools_of(Container::Left), [(tool("inspector"), false)]);
    assert!(
        l.add_hidden(tool("structure"), PanelKind::Side, Container::Left)
            .is_err()
    );
    assert!(
        l.add_hidden(tool("x"), PanelKind::Tool, Container::Left)
            .is_err()
    );
    assert!(
        l.add_hidden(tool("doc"), PanelKind::Document, Container::Center)
            .is_err()
    );
    l.validate().unwrap();
    // Group and order: the restored tool goes into the tab group and becomes active.
    l.show_panel(&tool("palette")).unwrap();
    let (_, g) = l.find_panel(&tool("palette")).unwrap();
    assert_eq!(tabs(&l, g), ["structure", "palette"]);
    assert_eq!(l.group(g).unwrap().active, 1);
    // Closing a hidden tool removes it completely.
    l.close_panel(&tool("inspector")).unwrap();
    assert!(l.kind_of(&tool("inspector")).is_none());
    l.validate().unwrap();
}

#[test]
fn the_saved_layout_keeps_hidden_tools_and_old_files_without_them_still_load() {
    let mut l = DockLayout::new();
    l.add_panel(tool("structure"), PanelKind::Side, Container::Right, None)
        .unwrap();
    l.add_hidden(tool("palette"), PanelKind::Side, Container::Right)
        .unwrap();
    let back = DockLayout::from_json(&l.to_json()).unwrap();
    assert_eq!(back, l);
    assert!(back.is_hidden(&tool("palette")));
    // A layout without the `hidden` field (saved before this change).
    let mut value: serde_json::Value = serde_json::from_str(&DockLayout::new().to_json()).unwrap();
    value.as_object_mut().unwrap().remove("hidden");
    let old = DockLayout::from_json(&value.to_string()).unwrap();
    assert!(old.tools_of(Container::Right).is_empty());
    // A hidden tool that is also visible is invalid.
    let mut broken: serde_json::Value = serde_json::from_str(&l.to_json()).unwrap();
    broken["hidden"]["structure"] = serde_json::json!("Right");
    assert!(DockLayout::from_json(&broken.to_string()).is_err());
}

#[test]
fn adopting_the_sides_of_a_saved_layout_replaces_only_the_sidebars() {
    let mut saved = DockLayout::new();
    saved
        .add_panel(tool("structure"), PanelKind::Side, Container::Right, None)
        .unwrap();
    saved
        .add_panel(tool("inspector"), PanelKind::Side, Container::Right, None)
        .unwrap();
    saved
        .add_panel(tool("palette"), PanelKind::Side, Container::Left, None)
        .unwrap();
    saved.hide_panel(&tool("inspector")).unwrap();
    saved.set_sidebar_width(Container::Right, 333.0);
    saved.set_visible(Container::Left, false);
    // The current layout has documents, a bottom area and other tools in the sides.
    let mut l = sample();
    l.add_panel(tool("output"), PanelKind::Tool, Container::Bottom, None)
        .unwrap();
    l.adopt_sides(&saved);
    l.validate().unwrap();
    assert!(
        l.find_panel(&tool("explorer")).is_none(),
        "the old sides are replaced"
    );
    assert_eq!(
        l.find_panel(&tool("structure")).unwrap().0,
        Container::Right
    );
    assert_eq!(l.find_panel(&tool("palette")).unwrap().0, Container::Left);
    assert!(l.is_hidden(&tool("inspector")));
    assert_eq!(l.sidebar_width(Container::Right), 333.0);
    assert!(!l.is_visible(Container::Left));
    // Documents and the bottom area stay.
    assert!(l.find_panel(&tool("a.txt")).is_some());
    assert!(l.find_panel(&tool("output")).is_some());
    // Adopting twice changes nothing (no duplicate panels, no number collision).
    l.adopt_sides(&saved);
    l.validate().unwrap();
}

#[test]
fn stacked_groups_collapse_but_a_single_group_never_does() {
    let mut l = DockLayout::new();
    l.add_panel(tool("a"), PanelKind::Side, Container::Right, None)
        .unwrap();
    l.add_panel(tool("b"), PanelKind::Side, Container::Right, None)
        .unwrap();
    let (_, ga) = l.find_panel(&tool("a")).unwrap();
    // A single group stays expanded.
    l.set_collapsed(ga, true).unwrap();
    assert!(!l.group(ga).unwrap().collapsed);
    // Stack "b": a split on top of each other.
    l.move_panel(
        &tool("b"),
        DropTarget::Split {
            group: ga,
            side: Side::Bottom,
        },
    )
    .unwrap();
    let (_, gb) = l.find_panel(&tool("b")).unwrap();
    l.set_collapsed(gb, true).unwrap();
    assert!(l.group(gb).unwrap().collapsed);
    l.validate().unwrap();
    // Back into the tabs: the single group expands by itself.
    l.move_panel(
        &tool("b"),
        DropTarget::Tab {
            group: ga,
            index: 1,
        },
    )
    .unwrap();
    assert!(
        l.root(Container::Right)
            .unwrap()
            .groups()
            .iter()
            .all(|g| !g.collapsed)
    );
    // Collapsing survives saving; old files without the field still load.
    l.move_panel(
        &tool("b"),
        DropTarget::Split {
            group: ga,
            side: Side::Bottom,
        },
    )
    .unwrap();
    let (_, gb) = l.find_panel(&tool("b")).unwrap();
    l.set_collapsed(gb, true).unwrap();
    let back = DockLayout::from_json(&l.to_json()).unwrap();
    assert_eq!(back, l);
    let old = l
        .to_json()
        .replace("\"collapsed\": true,", "")
        .replace("\"collapsed\": false,", "");
    assert!(DockLayout::from_json(&old).is_ok());
}

#[test]
fn a_hidden_tool_comes_back_where_it_stood_in_its_group_or_as_its_own_stacked_group() {
    let mut l = DockLayout::new();
    for id in ["a", "b", "c"] {
        l.add_panel(tool(id), PanelKind::Side, Container::Right, None)
            .unwrap();
    }
    // "c" stands alone below "a" and "b".
    let (_, ga) = l.find_panel(&tool("a")).unwrap();
    l.move_panel(
        &tool("c"),
        DropTarget::Split {
            group: ga,
            side: Side::Bottom,
        },
    )
    .unwrap();
    // Hide "b" and bring it back: again in the tab group with "a".
    l.hide_panel(&tool("b")).unwrap();
    l.show_panel(&tool("b")).unwrap();
    let (_, gb) = l.find_panel(&tool("b")).unwrap();
    assert_eq!(l.find_panel(&tool("a")).unwrap().1, gb);
    assert_eq!(l.root(Container::Right).unwrap().groups().len(), 2);
    // Hide "c" and bring it back: again alone among the others, not in the tab group.
    l.hide_panel(&tool("c")).unwrap();
    assert_eq!(l.root(Container::Right).unwrap().groups().len(), 1);
    l.show_panel(&tool("c")).unwrap();
    let groups = l.root(Container::Right).unwrap().groups();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[1].tabs, [tool("c")]);
    l.validate().unwrap();
    // The place survives saving.
    l.hide_panel(&tool("c")).unwrap();
    let back = DockLayout::from_json(&l.to_json()).unwrap();
    let mut back = back;
    back.show_panel(&tool("c")).unwrap();
    assert_eq!(back.root(Container::Right).unwrap().groups().len(), 2);
    // A layout without `hidden_from` (older) loads.
    let mut value: serde_json::Value = serde_json::from_str(&l.to_json()).unwrap();
    value.as_object_mut().unwrap().remove("hidden_from");
    assert!(DockLayout::from_json(&value.to_string()).is_ok());
}

#[test]
fn tools_hidden_by_the_application_come_back_together_and_a_manual_show_forgets_the_mark() {
    let mut l = DockLayout::new();
    for id in ["structure", "inspector", "palette"] {
        l.add_panel(tool(id), PanelKind::Side, Container::Right, None)
            .unwrap();
    }
    l.hide_panel_auto(&tool("inspector")).unwrap();
    l.hide_panel_auto(&tool("palette")).unwrap();
    assert_eq!(l.auto_hidden().len(), 2);
    // Show a tool by hand: it then belongs to the user.
    l.show_panel(&tool("palette")).unwrap();
    assert_eq!(l.auto_hidden(), [&tool("inspector")]);
    // The marker survives saving; the automatic mechanism brings back the rest.
    let mut back = DockLayout::from_json(&l.to_json()).unwrap();
    back.restore_auto_hidden();
    assert!(back.find_panel(&tool("inspector")).is_some());
    assert!(back.auto_hidden().is_empty());
    back.validate().unwrap();
    // Adopting the sidebars from a layout takes the marker along.
    let mut other = DockLayout::new();
    other.adopt_sides(&l);
    assert_eq!(other.auto_hidden(), [&tool("inspector")]);
    // A layout without the field loads.
    let mut value: serde_json::Value = serde_json::from_str(&l.to_json()).unwrap();
    value.as_object_mut().unwrap().remove("auto_hidden");
    assert!(DockLayout::from_json(&value.to_string()).is_ok());
}
