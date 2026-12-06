use std::fmt;

use crate::model::Node;
use crate::{Container, DockLayout, GroupId, Origin, PanelId, PanelKind, Side};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockError {
    UnknownPanel(PanelId),
    UnknownGroup(GroupId),
    DuplicatePanel(PanelId),
    /// The container does not accept panels of this kind.
    NotAllowed {
        panel: PanelId,
        container: Container,
    },
    /// This split direction is not allowed in the container.
    SplitNotAllowed {
        container: Container,
        side: Side,
    },
    Invalid(String),
}

impl fmt::Display for DockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DockError::UnknownPanel(p) => write!(f, "unknown panel {}", p.0),
            DockError::UnknownGroup(g) => write!(f, "unknown group {}", g.0),
            DockError::DuplicatePanel(p) => write!(f, "panel {} already exists", p.0),
            DockError::NotAllowed { panel, container } => {
                write!(f, "panel {} is not allowed in {container:?}", panel.0)
            }
            DockError::SplitNotAllowed { container, side } => {
                write!(f, "split {side:?} is not allowed in {container:?}")
            }
            DockError::Invalid(m) => write!(f, "invalid layout: {m}"),
        }
    }
}

impl std::error::Error for DockError {}

/// Target of a drag and drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropTarget {
    /// Insert as a tab into a group (`index` = position in the tab bar).
    Tab { group: GroupId, index: usize },
    /// Split a group; the panel forms the new group on the chosen side.
    Split { group: GroupId, side: Side },
    /// Into an empty container.
    Empty(Container),
}

impl DockLayout {
    /// Inserts a new panel. Without `group` it ends up in the focused
    /// group of the container, otherwise in its first group.
    pub fn add_panel(
        &mut self,
        panel: PanelId,
        kind: PanelKind,
        container: Container,
        group: Option<GroupId>,
    ) -> Result<(), DockError> {
        if self.kind_of(&panel).is_some() {
            return Err(DockError::DuplicatePanel(panel));
        }
        if !container.accepts(kind) {
            return Err(DockError::NotAllowed { panel, container });
        }
        let target = match group {
            Some(g) => {
                if self.locate_group(g) != Some(container) {
                    return Err(DockError::UnknownGroup(g));
                }
                Some(g)
            }
            None => self
                .focused_group()
                .filter(|g| self.locate_group(*g) == Some(container))
                .or_else(|| {
                    self.document_group()
                        .filter(|g| self.locate_group(*g) == Some(container))
                })
                .or_else(|| self.root(container).map(|r| r.groups()[0].id)),
        };
        self.register(&panel, kind);
        match target {
            Some(g) => {
                let grp = self.group_mut(g).expect("group was checked");
                grp.tabs.push(panel);
                grp.active = grp.tabs.len() - 1;
                self.focus_group(g);
            }
            None => {
                let grp = self.alloc_group(vec![panel]);
                let id = grp.id;
                self.container_mut(container).root = Some(Node::Group(grp));
                self.focus_group(id);
            }
        }
        self.normalize();
        Ok(())
    }

    /// Creates a tool as **hidden** from the start: it is known and appears in the toolbar of its
    /// container, but is in no group.
    pub fn add_hidden(
        &mut self,
        panel: PanelId,
        kind: PanelKind,
        container: Container,
    ) -> Result<(), DockError> {
        if self.kind_of(&panel).is_some() {
            return Err(DockError::DuplicatePanel(panel));
        }
        if kind == PanelKind::Document || !container.accepts(kind) {
            return Err(DockError::NotAllowed { panel, container });
        }
        self.register(&panel, kind);
        self.hidden.insert(panel, container);
        Ok(())
    }

    /// Hides a visible tool: it leaves its group but stays known and remembers its container.
    /// Documents cannot be hidden.
    pub fn hide_panel(&mut self, panel: &PanelId) -> Result<(), DockError> {
        let kind = self
            .kind_of(panel)
            .ok_or_else(|| DockError::UnknownPanel(panel.clone()))?;
        if kind == PanelKind::Document {
            return Err(DockError::Invalid(format!(
                "document {} cannot be hidden",
                panel.0
            )));
        }
        let (container, g) = self
            .find_panel(panel)
            .ok_or_else(|| DockError::UnknownPanel(panel.clone()))?;
        let tabs = self.group(g).expect("group exists").tabs.clone();
        let groups = self.root(container).map_or(0, |r| r.groups().len());
        self.hidden_from.insert(
            panel.clone(),
            Origin {
                with: tabs.into_iter().find(|p| p != panel),
                alone: groups > 1,
            },
        );
        self.group_mut(g).expect("group exists").remove(panel);
        self.hidden.insert(panel.clone(), container);
        self.normalize();
        Ok(())
    }

    /// Brings a hidden tool back into its container (into the focused or first group, otherwise into a
    /// new one); the container becomes visible and the tool active.
    pub fn show_panel(&mut self, panel: &PanelId) -> Result<(), DockError> {
        let container = *self
            .hidden
            .get(panel)
            .ok_or_else(|| DockError::UnknownPanel(panel.clone()))?;
        let origin = self.hidden_from.remove(panel);
        self.auto_hidden.remove(panel);
        // It returns to where it used to be: next to its neighbor in the tab group, otherwise alone among the others.
        let neighbour = origin
            .as_ref()
            .and_then(|o| o.with.as_ref())
            .and_then(|w| self.find_panel(w))
            .filter(|(c, _)| *c == container)
            .map(|(_, g)| g);
        let target = neighbour.or_else(|| {
            self.focused_group()
                .filter(|g| self.locate_group(*g) == Some(container))
                .or_else(|| self.root(container).map(|r| r.groups()[0].id))
        });
        self.hidden.remove(panel);
        if neighbour.is_none()
            && origin.as_ref().is_some_and(|o| o.alone)
            && let Some(last) = self
                .root(container)
                .and_then(|r| r.groups().last().map(|g| g.id))
        {
            let grp = self.alloc_group(vec![panel.clone()]);
            let id = grp.id;
            let placed = self
                .container_mut(container)
                .root
                .as_mut()
                .is_some_and(|r| r.split_group(last, Side::Bottom, grp));
            if placed {
                self.focus_group(id);
                self.set_visible(container, true);
                self.normalize();
                return Ok(());
            }
        }
        match target {
            Some(g) => {
                let grp = self.group_mut(g).expect("group was checked");
                grp.tabs.push(panel.clone());
                grp.active = grp.tabs.len() - 1;
                self.focus_group(g);
            }
            None => {
                let grp = self.alloc_group(vec![panel.clone()]);
                let id = grp.id;
                self.container_mut(container).root = Some(Node::Group(grp));
                self.focus_group(id);
            }
        }
        self.set_visible(container, true);
        self.normalize();
        Ok(())
    }

    /// Hides a tool on behalf of the application (not at the user's request): the application brings it
    /// back with [`DockLayout::restore_auto_hidden`]. If it is already hidden, nothing happens.
    pub fn hide_panel_auto(&mut self, panel: &PanelId) -> Result<(), DockError> {
        self.hide_panel(panel)?;
        self.auto_hidden.insert(panel.clone());
        Ok(())
    }

    /// The tools that the application hid and that are still hidden.
    pub fn auto_hidden(&self) -> Vec<&PanelId> {
        self.auto_hidden
            .iter()
            .filter(|p| self.hidden.contains_key(*p))
            .collect()
    }

    /// Brings back all tools hidden by the application (to their place) and forgets them.
    pub fn restore_auto_hidden(&mut self) {
        let list: Vec<PanelId> = self.auto_hidden.iter().cloned().collect();
        self.auto_hidden.clear();
        for p in list.into_iter().rev() {
            if self.hidden.contains_key(&p) {
                let _ = self.show_panel(&p);
            }
        }
    }

    /// Collapses or expands a stacked group. A single group of a container always stays expanded.
    pub fn set_collapsed(&mut self, group: GroupId, collapsed: bool) -> Result<(), DockError> {
        self.group(group).ok_or(DockError::UnknownGroup(group))?;
        self.group_mut(group).expect("group exists").collapsed = collapsed;
        self.normalize();
        Ok(())
    }

    /// Is the tool hidden?
    pub fn is_hidden(&self, panel: &PanelId) -> bool {
        self.hidden.contains_key(panel)
    }

    /// The tools that belong to a container: the visible ones (in tab order) and the hidden ones,
    /// each with a "visible" flag. The application orders them for the toolbar.
    pub fn tools_of(&self, c: Container) -> Vec<(PanelId, bool)> {
        let mut out: Vec<(PanelId, bool)> = self
            .root(c)
            .map(|r| {
                r.groups()
                    .into_iter()
                    .flat_map(|g| g.tabs.iter().cloned())
                    .map(|p| (p, true))
                    .collect()
            })
            .unwrap_or_default();
        out.extend(
            self.hidden
                .iter()
                .filter(|(_, home)| **home == c)
                .map(|(p, _)| (p.clone(), false)),
        );
        out
    }

    /// Takes over the sidebars (left and right with their groups, widths, visibility and the hidden
    /// tools) from a saved layout and replaces the current ones with them. Documents and the bottom
    /// area stay untouched. The groups get new numbers so that they do not collide with the current ones.
    pub fn adopt_sides(&mut self, saved: &DockLayout) {
        for c in [Container::Left, Container::Right] {
            let gone: Vec<PanelId> = self
                .root(c)
                .map(|r| r.groups().iter().flat_map(|g| g.tabs.clone()).collect())
                .unwrap_or_default();
            for p in gone {
                self.unregister(&p);
            }
        }
        let hidden: Vec<PanelId> = self.hidden.keys().cloned().collect();
        for p in hidden {
            self.unregister(&p);
        }
        self.hidden.clear();
        self.auto_hidden.clear();
        for c in [Container::Left, Container::Right] {
            let state = saved.container(c);
            let mut root = state.root.clone();
            if let Some(node) = root.as_mut() {
                self.renumber(node, saved);
            }
            let target = self.container_mut(c);
            target.root = root;
            target.size = state.size;
            target.visible = state.visible;
        }
        for (p, c) in &saved.hidden {
            if let Some(kind) = saved.kind_of(p)
                && c.accepts(kind)
                && self.kind_of(p).is_none()
            {
                self.register(p, kind);
                self.hidden.insert(p.clone(), *c);
                if let Some(origin) = saved.hidden_from.get(p) {
                    self.hidden_from.insert(p.clone(), origin.clone());
                }
                if saved.auto_hidden.contains(p) {
                    self.auto_hidden.insert(p.clone());
                }
            }
        }
        self.normalize();
    }

    /// Gives the groups of an adopted tree new numbers and remembers the kind of their panels.
    fn renumber(&mut self, node: &mut Node, saved: &DockLayout) {
        match node {
            Node::Group(g) => {
                g.id = GroupId(self.next_group);
                self.next_group += 1;
                for p in &g.tabs {
                    if let Some(kind) = saved.kind_of(p) {
                        self.register(p, kind);
                    }
                }
            }
            Node::Split { first, second, .. } => {
                self.renumber(first, saved);
                self.renumber(second, saved);
            }
        }
    }

    /// Removes a panel completely.
    pub fn close_panel(&mut self, panel: &PanelId) -> Result<(), DockError> {
        if self.hidden.remove(panel).is_some() {
            self.unregister(panel);
            return Ok(());
        }
        let (_, g) = self
            .find_panel(panel)
            .ok_or_else(|| DockError::UnknownPanel(panel.clone()))?;
        self.group_mut(g).expect("group exists").remove(panel);
        self.unregister(panel);
        self.normalize();
        Ok(())
    }

    /// Replaces a panel with a new one in the same place: same group, same position in the
    /// tab bar. The new one becomes active, the old one disappears. For preview tabs that are
    /// replaced by the next preview tab.
    pub fn replace_panel(&mut self, old: &PanelId, new: PanelId) -> Result<(), DockError> {
        let (_, g) = self
            .find_panel(old)
            .ok_or_else(|| DockError::UnknownPanel(old.clone()))?;
        if self.kind_of(&new).is_some() {
            return Err(DockError::DuplicatePanel(new));
        }
        let kind = self.kind_of(old).expect("the old panel is known");
        self.register(&new, kind);
        let grp = self.group_mut(g).expect("group exists");
        let at = grp
            .tabs
            .iter()
            .position(|p| p == old)
            .expect("panel in group");
        grp.tabs[at] = new;
        grp.active = at;
        self.unregister(old);
        self.focus_group(g);
        Ok(())
    }

    /// Makes the panel the active tab in its group and focuses the group.
    pub fn activate(&mut self, panel: &PanelId) -> Result<(), DockError> {
        let (_, g) = self
            .find_panel(panel)
            .ok_or_else(|| DockError::UnknownPanel(panel.clone()))?;
        let grp = self.group_mut(g).expect("group exists");
        grp.active = grp
            .tabs
            .iter()
            .position(|p| p == panel)
            .expect("panel in group");
        self.focus_group(g);
        Ok(())
    }

    /// Checks whether [`DockLayout::move_panel`] would succeed with these arguments.
    pub fn can_move(&self, panel: &PanelId, target: DropTarget) -> Result<(), DockError> {
        let kind = self
            .kind_of(panel)
            .ok_or_else(|| DockError::UnknownPanel(panel.clone()))?;
        let container = match target {
            DropTarget::Tab { group, .. } | DropTarget::Split { group, .. } => self
                .locate_group(group)
                .ok_or(DockError::UnknownGroup(group))?,
            DropTarget::Empty(c) => {
                if self.root(c).is_some() {
                    return Err(DockError::Invalid(format!("{c:?} is not empty")));
                }
                c
            }
        };
        if !container.accepts(kind) {
            return Err(DockError::NotAllowed {
                panel: panel.clone(),
                container,
            });
        }
        if let DropTarget::Split { side, .. } = target
            && !container.allows_split(side)
        {
            return Err(DockError::SplitNotAllowed { container, side });
        }
        Ok(())
    }

    /// Moves a panel. On an error the layout stays unchanged.
    pub fn move_panel(&mut self, panel: &PanelId, target: DropTarget) -> Result<(), DockError> {
        self.can_move(panel, target)?;
        let (_, src) = self
            .find_panel(panel)
            .ok_or_else(|| DockError::UnknownPanel(panel.clone()))?;

        // Splitting its own single-tab group changes nothing.
        if let DropTarget::Split { group, .. } = target
            && group == src
            && self.group(src).is_some_and(|g| g.tabs.len() == 1)
        {
            return Ok(());
        }

        let src_group = self.group_mut(src).expect("group exists");
        let removed_at = src_group.remove(panel).expect("panel in group");

        let new_focus = match target {
            DropTarget::Tab { group, index } => {
                let grp = self.group_mut(group).expect("group checked");
                let mut index = index.min(grp.tabs.len() + usize::from(group == src));
                if group == src && removed_at < index {
                    index -= 1;
                }
                let index = index.min(grp.tabs.len());
                grp.tabs.insert(index, panel.clone());
                grp.active = index;
                group
            }
            DropTarget::Split { group, side } => {
                let new = self.alloc_group(vec![panel.clone()]);
                let id = new.id;
                let c = self.locate_group(group).expect("group checked");
                let root = self
                    .container_mut(c)
                    .root
                    .as_mut()
                    .expect("container occupied");
                let ok = root.split_group(group, side, new);
                debug_assert!(ok);
                id
            }
            DropTarget::Empty(c) => {
                let new = self.alloc_group(vec![panel.clone()]);
                let id = new.id;
                self.container_mut(c).root = Some(Node::Group(new));
                id
            }
        };
        self.normalize();
        self.focus_group(new_focus);
        Ok(())
    }

    /// Sets the split ratio; `path` selects the split (`false` = first, `true` = second child).
    pub fn set_split_ratio(&mut self, container: Container, path: &[bool], ratio: f32) {
        if !ratio.is_finite() {
            return;
        }
        let mut node = self.container_mut(container).root.as_mut();
        for &second in path {
            node = match node {
                Some(Node::Split {
                    first, second: s, ..
                }) => Some(if second { s } else { first }),
                _ => return,
            };
        }
        if let Some(Node::Split { ratio: r, .. }) = node {
            *r = ratio.clamp(Node::MIN_RATIO, 1.0 - Node::MIN_RATIO);
        }
    }
}
