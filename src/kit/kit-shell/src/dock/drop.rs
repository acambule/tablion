//! Where a dragged tab would land. Pure geometry: the drawing code records where groups, tab bars
//! and tabs were, and [`drop_target`] answers from that, so it is testable without a window.

use egui::{Pos2, Rect, pos2, vec2};
use kit_layout::{Container, DropTarget, GroupId, PanelId, PanelKind, Side};

/// Share of the width or height at each edge of a group in which a drop splits the group.
pub const EDGE_ZONE: f32 = 0.25;
/// Width of the insertion mark in a tab bar.
const MARK_WIDTH: f32 = 3.0;

/// Where one tab group was drawn.
#[derive(Clone, Debug)]
pub struct GroupGeo {
    pub id: GroupId,
    pub container: Container,
    /// The whole group, tab bar included.
    pub rect: Rect,
    pub bar: Rect,
    pub tabs: Vec<(PanelId, Rect)>,
}

/// A place where a panel can go into an empty container.
#[derive(Clone, Copy, Debug)]
pub struct Zone {
    pub container: Container,
    pub rect: Rect,
}

/// Everything a drop can hit in one frame.
#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub groups: Vec<GroupGeo>,
    pub zones: Vec<Zone>,
}

/// A drop target with the area to highlight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub target: DropTarget,
    pub preview: Rect,
}

/// The target under the pointer for a panel of this kind, or `None` if nothing there accepts it.
pub fn drop_target(geo: &Geometry, p: Pos2, kind: PanelKind) -> Option<Hit> {
    if let Some(zone) = geo
        .zones
        .iter()
        .find(|z| z.rect.contains(p) && z.container.accepts(kind))
    {
        return Some(Hit {
            target: DropTarget::Empty(zone.container),
            preview: zone.rect,
        });
    }
    let g = geo.groups.iter().find(|g| g.rect.contains(p))?;
    if !g.container.accepts(kind) {
        return None;
    }
    if g.bar.contains(p) {
        let index = g.tabs.iter().filter(|(_, r)| r.center().x < p.x).count();
        let x = match index {
            0 => g.tabs.first().map_or(g.bar.min.x, |(_, r)| r.min.x),
            n => g.tabs[n - 1].1.max.x,
        };
        return Some(Hit {
            target: DropTarget::Tab { group: g.id, index },
            preview: Rect::from_min_size(
                pos2(x - MARK_WIDTH / 2.0, g.bar.min.y),
                vec2(MARK_WIDTH, g.bar.height()),
            ),
        });
    }
    let body = Rect::from_min_max(pos2(g.rect.min.x, g.bar.max.y), g.rect.max);
    let rel = (p - body.min) / body.size().max(vec2(1.0, 1.0));
    let edges = [
        (rel.x, Side::Left),
        (1.0 - rel.x, Side::Right),
        (rel.y, Side::Top),
        (1.0 - rel.y, Side::Bottom),
    ];
    let (distance, side) = edges
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("four edges");
    if distance < EDGE_ZONE && g.container.allows_split(side) {
        let half = match side {
            Side::Left => Rect::from_min_max(body.min, pos2(body.center().x, body.max.y)),
            Side::Right => Rect::from_min_max(pos2(body.center().x, body.min.y), body.max),
            Side::Top => Rect::from_min_max(body.min, pos2(body.max.x, body.center().y)),
            Side::Bottom => Rect::from_min_max(pos2(body.min.x, body.center().y), body.max),
        };
        return Some(Hit {
            target: DropTarget::Split { group: g.id, side },
            preview: half,
        });
    }
    // The middle (or an edge where splitting is not allowed): as the last tab.
    Some(Hit {
        target: DropTarget::Tab {
            group: g.id,
            index: g.tabs.len(),
        },
        preview: body,
    })
}
