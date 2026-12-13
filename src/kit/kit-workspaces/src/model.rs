use serde::{Deserialize, Serialize};

/// Identity of a tab, unique in a [`Workspaces`] and for as long as it lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TabId(pub u64);

/// Identity of a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WorkspaceId(pub u64);

/// A place for a pane in a group, `0..4`. With a split of two, slots 0 and 1 are shown; with four,
/// slots 0 to 3 in reading order (top left, top right, bottom left, bottom right).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct Slot(pub u8);

impl Slot {
    /// The most panes a group has.
    pub const COUNT: usize = 4;
}

/// How many panes of a group are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Split {
    #[default]
    One,
    Two,
    Four,
}

impl Split {
    /// The number of shown panes.
    pub fn count(self) -> usize {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Four => 4,
        }
    }

    /// Whether the pane at `slot` is shown.
    pub fn shows(self, slot: Slot) -> bool {
        usize::from(slot.0) < self.count()
    }
}

/// One tab: a payload, and whether it is pinned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab<T> {
    pub id: TabId,
    pub pinned: bool,
    pub data: T,
}

/// The tabs of one place. Pinned tabs come first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pane<T> {
    pub tabs: Vec<Tab<T>>,
    /// The shown tab; `None` only while there is no tab.
    pub active: Option<TabId>,
}

impl<T> Default for Pane<T> {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: None,
        }
    }
}

impl<T> Pane<T> {
    /// How many tabs at the start are pinned.
    pub fn pinned_count(&self) -> usize {
        self.tabs.iter().take_while(|t| t.pinned).count()
    }

    pub fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab<T>> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab<T>> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// The shown tab.
    pub fn active_tab(&self) -> Option<&Tab<T>> {
        self.tab(self.active?)
    }
}

/// A tab group: a name, an icon, a split and four panes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace<T> {
    pub id: WorkspaceId,
    pub name: String,
    /// The name of an icon the application knows; empty for none.
    pub icon: String,
    /// The color of the icon as `"#rrggbb"`; empty for the usual one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    pub split: Split,
    /// The split the group had before it was last made one pane, for a switch back.
    pub last_split: Split,
    /// Always [`Slot::COUNT`] panes.
    pub panes: Vec<Pane<T>>,
    /// The pane that has the focus; always shown.
    pub active: Slot,
}

impl<T> Workspace<T> {
    pub(crate) fn new(id: WorkspaceId, name: String, icon: String) -> Self {
        Self {
            id,
            name,
            icon,
            color: String::new(),
            split: Split::One,
            last_split: Split::Two,
            panes: (0..Slot::COUNT).map(|_| Pane::default()).collect(),
            active: Slot(0),
        }
    }

    pub fn pane(&self, slot: Slot) -> Option<&Pane<T>> {
        self.panes.get(usize::from(slot.0))
    }

    pub fn pane_mut(&mut self, slot: Slot) -> Option<&mut Pane<T>> {
        self.panes.get_mut(usize::from(slot.0))
    }

    /// The pane with the focus.
    pub fn active_pane(&self) -> Option<&Pane<T>> {
        self.pane(self.active)
    }

    /// The slots that are shown.
    pub fn shown(&self) -> impl Iterator<Item = Slot> {
        (0..self.split.count()).map(|i| Slot(i as u8))
    }

    /// Where a tab is, in this group.
    pub fn find(&self, tab: TabId) -> Option<Slot> {
        self.panes
            .iter()
            .position(|p| p.index_of(tab).is_some())
            .map(|i| Slot(i as u8))
    }
}

/// All groups, in the order of their bar, and the one that is shown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspaces<T> {
    pub(crate) groups: Vec<Workspace<T>>,
    pub(crate) active: WorkspaceId,
    pub(crate) next_tab: u64,
    pub(crate) next_group: u64,
}

impl<T> Workspaces<T> {
    /// One group with the given name and icon, without tabs.
    pub fn new(name: impl Into<String>, icon: impl Into<String>) -> Self {
        let first = Workspace::new(WorkspaceId(1), name.into(), icon.into());
        Self {
            active: first.id,
            groups: vec![first],
            next_tab: 1,
            next_group: 2,
        }
    }

    pub fn groups(&self) -> &[Workspace<T>] {
        &self.groups
    }

    pub fn group(&self, id: WorkspaceId) -> Option<&Workspace<T>> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn group_mut(&mut self, id: WorkspaceId) -> Option<&mut Workspace<T>> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    pub fn active_id(&self) -> WorkspaceId {
        self.active
    }

    /// The shown group.
    pub fn active(&self) -> Option<&Workspace<T>> {
        self.group(self.active)
    }

    /// The tab that has the focus: the shown tab of the active pane of the active group.
    pub fn focused_tab(&self) -> Option<&Tab<T>> {
        self.active()?.active_pane()?.active_tab()
    }

    /// Where a tab is.
    pub fn find(&self, tab: TabId) -> Option<(WorkspaceId, Slot)> {
        self.groups
            .iter()
            .find_map(|g| g.find(tab).map(|s| (g.id, s)))
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab<T>> {
        self.groups
            .iter()
            .flat_map(|g| &g.panes)
            .find_map(|p| p.tab(id))
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab<T>> {
        self.groups
            .iter_mut()
            .flat_map(|g| g.panes.iter_mut())
            .find_map(|p| p.tab_mut(id))
    }

    /// The number of tabs in all groups.
    pub fn tab_count(&self) -> usize {
        self.groups
            .iter()
            .flat_map(|g| &g.panes)
            .map(|p| p.tabs.len())
            .sum()
    }

    pub(crate) fn fresh_tab(&mut self) -> TabId {
        let id = TabId(self.next_tab);
        self.next_tab += 1;
        id
    }
}
