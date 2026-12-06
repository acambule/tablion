use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::DockError;

/// Stable identifier of a panel, e.g. `"explorer"` or `"file:/path/a.txt"`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PanelId(pub String);

impl PanelId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// Kind of a panel; determines which containers it may go into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanelKind {
    /// Tool of the bottom area (log, jobs, problems); stays at the bottom.
    Tool,
    /// Tool of the secondary sidebars (structure, properties); moves between left and right.
    Side,
    /// Panel at home in the bottom area that may also dock at the sides.
    Flex,
    /// Document in the document area.
    Document,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Container {
    Left,
    Right,
    Center,
    /// The bottom area below the document area (log, jobs, problems, ...).
    Bottom,
}

impl Container {
    pub const ALL: [Container; 4] = [
        Container::Left,
        Container::Right,
        Container::Center,
        Container::Bottom,
    ];

    /// May a panel of this kind go into the container?
    pub fn accepts(self, kind: PanelKind) -> bool {
        matches!(
            (self, kind),
            (Container::Bottom, PanelKind::Tool)
                | (Container::Left | Container::Right, PanelKind::Side)
                | (
                    Container::Left | Container::Right | Container::Bottom,
                    PanelKind::Flex
                )
                | (Container::Center, PanelKind::Document)
        )
    }

    /// Sidebars only allow splits stacked on top of each other, the bottom area only side by
    /// side, the document area allows all of them.
    pub fn allows_split(self, side: Side) -> bool {
        match self {
            Container::Center => true,
            Container::Left | Container::Right => matches!(side, Side::Top | Side::Bottom),
            Container::Bottom => matches!(side, Side::Left | Side::Right),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Axis {
    /// Children side by side.
    Horizontal,
    /// Children stacked on top of each other.
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub fn axis(self) -> Axis {
        match self {
            Side::Left | Side::Right => Axis::Horizontal,
            Side::Top | Side::Bottom => Axis::Vertical,
        }
    }

    /// Does the new group go to the first position (left or top)?
    pub fn is_first(self) -> bool {
        matches!(self, Side::Left | Side::Top)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GroupId(pub u64);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabGroup {
    pub id: GroupId,
    pub tabs: Vec<PanelId>,
    pub active: usize,
    /// Collapsed: only the header (the tab bar) remains. Applies only to stacked groups of a sidebar.
    #[serde(default)]
    pub collapsed: bool,
}

impl TabGroup {
    pub fn active_panel(&self) -> Option<&PanelId> {
        self.tabs.get(self.active)
    }

    pub(crate) fn remove(&mut self, panel: &PanelId) -> Option<usize> {
        let idx = self.tabs.iter().position(|p| p == panel)?;
        self.tabs.remove(idx);
        if idx < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        Some(idx)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Node {
    Group(TabGroup),
    Split {
        axis: Axis,
        /// Share of the first child, 0.0..1.0 (clamped to [`Node::MIN_RATIO`]).
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

impl Node {
    pub const MIN_RATIO: f32 = 0.05;

    pub fn groups(&self) -> Vec<&TabGroup> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect<'a>(&'a self, out: &mut Vec<&'a TabGroup>) {
        match self {
            Node::Group(g) => out.push(g),
            Node::Split { first, second, .. } => {
                first.collect(out);
                second.collect(out);
            }
        }
    }

    pub fn find_group(&self, id: GroupId) -> Option<&TabGroup> {
        match self {
            Node::Group(g) => (g.id == id).then_some(g),
            Node::Split { first, second, .. } => {
                first.find_group(id).or_else(|| second.find_group(id))
            }
        }
    }

    pub fn find_group_mut(&mut self, id: GroupId) -> Option<&mut TabGroup> {
        match self {
            Node::Group(g) => (g.id == id).then_some(g),
            Node::Split { first, second, .. } => {
                if let Some(g) = first.find_group_mut(id) {
                    return Some(g);
                }
                second.find_group_mut(id)
            }
        }
    }

    /// Replaces the group `target` with a split made of it and `new`.
    pub(crate) fn split_group(&mut self, target: GroupId, side: Side, new: TabGroup) -> bool {
        match self {
            Node::Group(g) if g.id == target => {
                let old = std::mem::replace(
                    self,
                    Node::Group(TabGroup {
                        id: GroupId(0),
                        tabs: vec![],
                        active: 0,
                        collapsed: false,
                    }),
                );
                let new = Node::Group(new);
                let (first, second, ratio) = if side.is_first() {
                    (new, old, 0.3)
                } else {
                    (old, new, 0.7)
                };
                *self = Node::Split {
                    axis: side.axis(),
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                };
                true
            }
            Node::Group(_) => false,
            Node::Split { first, second, .. } => {
                first.split_group(target, side, new.clone())
                    || second.split_group(target, side, new)
            }
        }
    }

    /// Removes empty groups and dissolves splits that have only one child.
    pub(crate) fn normalize(self) -> Option<Node> {
        match self {
            Node::Group(g) => (!g.tabs.is_empty()).then_some(Node::Group(g)),
            Node::Split {
                axis,
                ratio,
                first,
                second,
            } => match (first.normalize(), second.normalize()) {
                (Some(a), Some(b)) => Some(Node::Split {
                    axis,
                    ratio: ratio.clamp(Self::MIN_RATIO, 1.0 - Self::MIN_RATIO),
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (Some(n), None) | (None, Some(n)) => Some(n),
                (None, None) => None,
            },
        }
    }

    fn first_group_id(&self) -> GroupId {
        match self {
            Node::Group(g) => g.id,
            Node::Split { first, .. } => first.first_group_id(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContainerState {
    pub root: Option<Node>,
    /// Width of the sidebar or height of the bottom area in points (unused for `Center`).
    pub size: f32,
    pub visible: bool,
}

impl ContainerState {
    fn new(size: f32) -> Self {
        Self {
            root: None,
            size,
            visible: true,
        }
    }
}

/// The place where a hidden tool used to be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    /// A tool it shared a tab group with.
    pub with: Option<PanelId>,
    /// It stood alone (stacked) next to other groups.
    pub alone: bool,
}

/// Overall docking state. Fields are read-only; changes go through methods.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DockLayout {
    left: ContainerState,
    right: ContainerState,
    center: ContainerState,
    #[serde(default = "default_bottom")]
    bottom: ContainerState,
    kinds: BTreeMap<PanelId, PanelKind>,
    /// Hidden tools with their container: they are known (registered) but are in no group and
    /// can be brought back with [`DockLayout::show_panel`].
    #[serde(default)]
    pub(crate) hidden: BTreeMap<PanelId, Container>,
    /// Where a hidden tool used to be, so that [`DockLayout::show_panel`] puts it back there.
    #[serde(default)]
    pub(crate) hidden_from: BTreeMap<PanelId, Origin>,
    /// The hidden tools that the application hid itself and shows again (for example from code).
    #[serde(default)]
    pub(crate) auto_hidden: std::collections::BTreeSet<PanelId>,
    pub(crate) next_group: u64,
    /// Most recently focused group; target for newly opened panels.
    focused: Option<GroupId>,
    /// Most recently focused group in the document area; target for commands and new documents, even
    /// when the bottom area currently has the focus.
    #[serde(default)]
    document_focus: Option<GroupId>,
}

fn default_bottom() -> ContainerState {
    ContainerState::new(DockLayout::DEFAULT_BOTTOM_HEIGHT)
}

impl Default for DockLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl DockLayout {
    pub const DEFAULT_SIDEBAR_WIDTH: f32 = 260.0;
    pub const MIN_SIDEBAR_WIDTH: f32 = 120.0;
    pub const DEFAULT_BOTTOM_HEIGHT: f32 = 240.0;
    pub const MIN_BOTTOM_HEIGHT: f32 = 80.0;

    pub fn new() -> Self {
        Self {
            left: ContainerState::new(Self::DEFAULT_SIDEBAR_WIDTH),
            right: ContainerState::new(Self::DEFAULT_SIDEBAR_WIDTH),
            center: ContainerState::new(0.0),
            bottom: default_bottom(),
            kinds: BTreeMap::new(),
            hidden: BTreeMap::new(),
            hidden_from: BTreeMap::new(),
            auto_hidden: std::collections::BTreeSet::new(),
            next_group: 1,
            focused: None,
            document_focus: None,
        }
    }

    pub fn container(&self, c: Container) -> &ContainerState {
        match c {
            Container::Left => &self.left,
            Container::Right => &self.right,
            Container::Center => &self.center,
            Container::Bottom => &self.bottom,
        }
    }

    pub(crate) fn container_mut(&mut self, c: Container) -> &mut ContainerState {
        match c {
            Container::Left => &mut self.left,
            Container::Right => &mut self.right,
            Container::Center => &mut self.center,
            Container::Bottom => &mut self.bottom,
        }
    }

    pub fn root(&self, c: Container) -> Option<&Node> {
        self.container(c).root.as_ref()
    }

    pub fn is_visible(&self, c: Container) -> bool {
        self.container(c).visible
    }

    pub fn set_visible(&mut self, c: Container, visible: bool) {
        self.container_mut(c).visible = visible;
    }

    pub fn sidebar_width(&self, c: Container) -> f32 {
        self.container(c).size
    }

    pub fn set_sidebar_width(&mut self, c: Container, width: f32) {
        if width.is_finite() {
            self.container_mut(c).size = width.max(Self::MIN_SIDEBAR_WIDTH);
        }
    }

    /// Height of the bottom area in points.
    pub fn bottom_height(&self) -> f32 {
        self.bottom.size
    }

    pub fn set_bottom_height(&mut self, height: f32) {
        if height.is_finite() {
            self.bottom.size = height.max(Self::MIN_BOTTOM_HEIGHT);
        }
    }

    /// Is the bottom area visible? It needs at least one panel for that.
    pub fn bottom_shown(&self) -> bool {
        self.bottom.visible && self.bottom.root.is_some()
    }

    pub fn kind_of(&self, panel: &PanelId) -> Option<PanelKind> {
        self.kinds.get(panel).copied()
    }

    pub fn panels(&self) -> impl Iterator<Item = &PanelId> {
        self.kinds.keys()
    }

    pub fn focused_group(&self) -> Option<GroupId> {
        self.focused
    }

    pub fn focus_group(&mut self, id: GroupId) {
        if let Some(c) = self.locate_group(id) {
            self.focused = Some(id);
            if c == Container::Center {
                self.document_focus = Some(id);
            }
        }
    }

    /// The group of the document area that most recently had the focus (or the first one).
    pub fn document_group(&self) -> Option<GroupId> {
        self.document_focus
            .filter(|g| self.locate_group(*g) == Some(Container::Center))
            .or_else(|| self.root(Container::Center).map(Node::first_group_id))
    }

    /// Container and group the panel is in.
    pub fn find_panel(&self, panel: &PanelId) -> Option<(Container, GroupId)> {
        Container::ALL.into_iter().find_map(|c| {
            self.root(c)?
                .groups()
                .into_iter()
                .find(|g| g.tabs.contains(panel))
                .map(|g| (c, g.id))
        })
    }

    pub fn locate_group(&self, id: GroupId) -> Option<Container> {
        Container::ALL
            .into_iter()
            .find(|&c| self.root(c).is_some_and(|r| r.find_group(id).is_some()))
    }

    pub fn group(&self, id: GroupId) -> Option<&TabGroup> {
        let c = self.locate_group(id)?;
        self.root(c)?.find_group(id)
    }

    pub(crate) fn group_mut(&mut self, id: GroupId) -> Option<&mut TabGroup> {
        let c = self.locate_group(id)?;
        self.container_mut(c).root.as_mut()?.find_group_mut(id)
    }

    pub(crate) fn alloc_group(&mut self, tabs: Vec<PanelId>) -> TabGroup {
        let id = GroupId(self.next_group);
        self.next_group += 1;
        TabGroup {
            id,
            tabs,
            active: 0,
            collapsed: false,
        }
    }

    pub(crate) fn register(&mut self, panel: &PanelId, kind: PanelKind) {
        self.kinds.insert(panel.clone(), kind);
    }

    pub(crate) fn unregister(&mut self, panel: &PanelId) {
        self.kinds.remove(panel);
        self.hidden_from.remove(panel);
        self.auto_hidden.remove(panel);
    }

    pub(crate) fn normalize(&mut self) {
        for c in Container::ALL {
            let st = self.container_mut(c);
            st.root = st.root.take().and_then(Node::normalize);
            // A single group cannot be collapsed (only the header would remain).
            if let Some(Node::Group(g)) = st.root.as_mut() {
                g.collapsed = false;
            }
        }
        if self
            .document_focus
            .is_some_and(|g| self.locate_group(g) != Some(Container::Center))
        {
            self.document_focus = None;
        }
        if self.focused.is_none_or(|g| self.locate_group(g).is_none()) {
            self.focused = Container::ALL
                .into_iter()
                .find_map(|c| self.root(c).map(Node::first_group_id));
        }
    }

    /// Checks the invariants; the error text describes the first violation.
    pub fn validate(&self) -> Result<(), String> {
        let mut seen = std::collections::BTreeSet::new();
        let mut group_ids = std::collections::BTreeSet::new();
        for c in Container::ALL {
            if let Some(root) = self.root(c) {
                check_node(root, c, self, &mut seen, &mut group_ids)?;
            }
        }
        if let Some(missing) = self
            .kinds
            .keys()
            .find(|p| !seen.contains(*p) && !self.hidden.contains_key(*p))
        {
            return Err(format!(
                "panel {missing:?} is registered but is in no group"
            ));
        }
        for (p, c) in &self.hidden {
            let kind = self
                .kinds
                .get(p)
                .ok_or_else(|| format!("hidden panel {p:?} has no kind"))?;
            if seen.contains(p) {
                return Err(format!(
                    "panel {p:?} is hidden and visible at the same time"
                ));
            }
            if !c.accepts(*kind) {
                return Err(format!(
                    "hidden panel {p:?} ({kind:?}) is not allowed in {c:?}"
                ));
            }
        }
        if let Some(f) = self.focused
            && !group_ids.contains(&f)
        {
            return Err(format!("focused group {f:?} does not exist"));
        }
        if group_ids.iter().any(|g| g.0 >= self.next_group) {
            return Err("group ID greater than counter".into());
        }
        Ok(())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("layout is always serializable")
    }

    /// Reads a saved layout and validates it; invalid data is rejected.
    pub fn from_json(json: &str) -> Result<Self, DockError> {
        let layout: Self =
            serde_json::from_str(json).map_err(|e| DockError::Invalid(e.to_string()))?;
        layout.validate().map_err(DockError::Invalid)?;
        Ok(layout)
    }
}

fn check_node(
    node: &Node,
    c: Container,
    layout: &DockLayout,
    seen: &mut std::collections::BTreeSet<PanelId>,
    group_ids: &mut std::collections::BTreeSet<GroupId>,
) -> Result<(), String> {
    match node {
        Node::Group(g) => {
            if g.tabs.is_empty() {
                return Err(format!("empty group {:?}", g.id));
            }
            if g.active >= g.tabs.len() {
                return Err(format!("active out of range in group {:?}", g.id));
            }
            if !group_ids.insert(g.id) {
                return Err(format!("duplicate group ID {:?}", g.id));
            }
            for p in &g.tabs {
                let kind = layout
                    .kinds
                    .get(p)
                    .ok_or_else(|| format!("panel {p:?} has no kind"))?;
                if !c.accepts(*kind) {
                    return Err(format!("panel {p:?} ({kind:?}) is not allowed in {c:?}"));
                }
                if !seen.insert(p.clone()) {
                    return Err(format!("panel {p:?} is present more than once"));
                }
            }
            Ok(())
        }
        Node::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            if !(0.0..=1.0).contains(ratio) || ratio.is_nan() {
                return Err(format!("invalid ratio {ratio}"));
            }
            if matches!(c, Container::Left | Container::Right) && *axis == Axis::Horizontal {
                return Err(format!("horizontal split in sidebar {c:?}"));
            }
            if c == Container::Bottom && *axis == Axis::Vertical {
                return Err("vertical split in the bottom area".into());
            }
            check_node(first, c, layout, seen, group_ids)?;
            check_node(second, c, layout, seen, group_ids)
        }
    }
}
