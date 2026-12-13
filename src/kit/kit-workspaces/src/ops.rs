use crate::model::{Pane, Slot, Split, Tab, TabId, Workspace, WorkspaceId, Workspaces};

/// Why an operation was refused. The state is unchanged then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceError {
    NoSuchGroup,
    NoSuchTab,
    /// A slot of four or more.
    NoSuchSlot,
    /// The last group cannot be removed.
    LastGroup,
}

impl std::fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoSuchGroup => "no such group",
            Self::NoSuchTab => "no such tab",
            Self::NoSuchSlot => "no such slot",
            Self::LastGroup => "the last group cannot be removed",
        })
    }
}

impl std::error::Error for WorkspaceError {}

/// A place for a tab: a pane of a group, and a position among its tabs (clamped to what the
/// pin rule allows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub group: WorkspaceId,
    pub slot: Slot,
    pub index: usize,
}

/// A tab that was closed, with where it was, so that the application can bring it back.
#[derive(Clone, Debug, PartialEq)]
pub struct Closed<T> {
    pub tab: Tab<T>,
    pub place: Place,
}

fn clamp_index(pane: &Pane<impl Sized>, pinned: bool, index: usize) -> usize {
    let p = pane.pinned_count();
    if pinned {
        index.min(p)
    } else {
        index.clamp(p, pane.tabs.len())
    }
}

impl<T> Workspaces<T> {
    fn pane_at(&mut self, group: WorkspaceId, slot: Slot) -> Result<&mut Pane<T>, WorkspaceError> {
        self.group_mut(group)
            .ok_or(WorkspaceError::NoSuchGroup)?
            .pane_mut(slot)
            .ok_or(WorkspaceError::NoSuchSlot)
    }

    // ---- tabs ----

    /// Opens a tab at `index` of a pane (clamped behind the pinned tabs) and makes it the shown
    /// tab there.
    pub fn open_tab(&mut self, at: Place, data: T) -> Result<TabId, WorkspaceError> {
        self.pane_at(at.group, at.slot)?;
        let id = self.fresh_tab();
        let pane = self.pane_at(at.group, at.slot)?;
        let index = clamp_index(pane, false, at.index);
        pane.tabs.insert(
            index,
            Tab {
                id,
                pinned: false,
                data,
            },
        );
        pane.active = Some(id);
        Ok(id)
    }

    /// Opens a tab right behind the shown tab of a pane.
    pub fn open_tab_after_active(
        &mut self,
        group: WorkspaceId,
        slot: Slot,
        data: T,
    ) -> Result<TabId, WorkspaceError> {
        let pane = self.pane_at(group, slot)?;
        let index = pane
            .active
            .and_then(|a| pane.index_of(a))
            .map_or(pane.tabs.len(), |i| i + 1);
        self.open_tab(Place { group, slot, index }, data)
    }

    /// Makes a tab the shown tab of its pane, and its pane and group the active ones.
    pub fn activate_tab(&mut self, tab: TabId) -> Result<(), WorkspaceError> {
        let (group, slot) = self.find(tab).ok_or(WorkspaceError::NoSuchTab)?;
        if let Some(pane) = self.group_mut(group).and_then(|g| g.pane_mut(slot)) {
            pane.active = Some(tab);
        }
        self.focus(group, slot)
    }

    /// Closes a tab. The tab next to it takes its place as the shown tab.
    pub fn close_tab(&mut self, tab: TabId) -> Result<Closed<T>, WorkspaceError> {
        let (group, slot) = self.find(tab).ok_or(WorkspaceError::NoSuchTab)?;
        let pane = self.pane_at(group, slot)?;
        let index = pane.index_of(tab).ok_or(WorkspaceError::NoSuchTab)?;
        let removed = pane.tabs.remove(index);
        if pane.active == Some(tab) {
            let next = index.min(pane.tabs.len().saturating_sub(1));
            pane.active = pane.tabs.get(next).map(|t| t.id);
        }
        Ok(Closed {
            tab: removed,
            place: Place { group, slot, index },
        })
    }

    /// Puts a closed tab back where it was, or as near as the state allows (the group must still
    /// exist). It keeps its id if nothing else took it, which holds since ids are not reused.
    pub fn reopen(&mut self, closed: Closed<T>) -> Result<TabId, WorkspaceError> {
        let Closed { mut tab, place } = closed;
        let pane = self.pane_at(place.group, place.slot)?;
        let index = clamp_index(pane, tab.pinned, place.index);
        tab.pinned = tab.pinned && index <= pane.pinned_count();
        let id = tab.id;
        pane.tabs.insert(index, tab);
        pane.active = Some(id);
        Ok(id)
    }

    /// Pins or unpins a tab. A pinned tab goes to the end of the pinned ones, an unpinned tab to
    /// the front of the others.
    pub fn set_pinned(&mut self, tab: TabId, pinned: bool) -> Result<(), WorkspaceError> {
        let (group, slot) = self.find(tab).ok_or(WorkspaceError::NoSuchTab)?;
        let pane = self.pane_at(group, slot)?;
        let index = pane.index_of(tab).ok_or(WorkspaceError::NoSuchTab)?;
        if pane.tabs.get(index).is_some_and(|t| t.pinned == pinned) {
            return Ok(());
        }
        let mut t = pane.tabs.remove(index);
        t.pinned = pinned;
        let at = pane.pinned_count();
        pane.tabs.insert(at, t);
        Ok(())
    }

    /// Moves a tab to a place, in the same pane, another pane or another group. It keeps its id
    /// and its pin; the position is clamped so that pinned tabs stay first. The tab becomes the
    /// shown tab of its new pane. If it leaves a pane, the neighbour is shown there.
    pub fn move_tab(&mut self, tab: TabId, to: Place) -> Result<(), WorkspaceError> {
        let (group, slot) = self.find(tab).ok_or(WorkspaceError::NoSuchTab)?;
        self.pane_at(to.group, to.slot)?;
        let pane = self.pane_at(group, slot)?;
        let from = pane.index_of(tab).ok_or(WorkspaceError::NoSuchTab)?;
        let moved = pane.tabs.remove(from);
        if pane.active == Some(tab) {
            let next = from.min(pane.tabs.len().saturating_sub(1));
            pane.active = pane.tabs.get(next).map(|t| t.id);
        }
        let target = self.pane_at(to.group, to.slot)?;
        let index = clamp_index(target, moved.pinned, to.index);
        target.tabs.insert(index, moved);
        target.active = Some(tab);
        Ok(())
    }

    // ---- focus, split ----

    /// Shows a group and gives the focus to a pane of it. A pane that is not shown is refused.
    pub fn focus(&mut self, group: WorkspaceId, slot: Slot) -> Result<(), WorkspaceError> {
        let g = self.group_mut(group).ok_or(WorkspaceError::NoSuchGroup)?;
        if usize::from(slot.0) >= Slot::COUNT {
            return Err(WorkspaceError::NoSuchSlot);
        }
        if !g.split.shows(slot) {
            return Err(WorkspaceError::NoSuchSlot);
        }
        g.active = slot;
        self.active = group;
        Ok(())
    }

    /// Changes how many panes a group shows. Hidden panes keep their tabs. If the focus was on a
    /// pane that is hidden now, it moves to the first pane. Leaving one pane remembers the split
    /// it had, for [`Workspace::last_split`].
    pub fn set_split(&mut self, group: WorkspaceId, split: Split) -> Result<(), WorkspaceError> {
        let g = self.group_mut(group).ok_or(WorkspaceError::NoSuchGroup)?;
        if g.split != Split::One && split == Split::One {
            g.last_split = g.split;
        }
        g.split = split;
        if !split.shows(g.active) {
            g.active = Slot(0);
        }
        Ok(())
    }

    // ---- groups ----

    /// Adds a group behind the others, without tabs, and shows it.
    pub fn add_group(&mut self, name: impl Into<String>, icon: impl Into<String>) -> WorkspaceId {
        let id = WorkspaceId(self.next_group);
        self.next_group += 1;
        self.groups
            .push(Workspace::new(id, name.into(), icon.into()));
        self.active = id;
        id
    }

    /// Removes a group and returns it. Its neighbour is shown if it was the shown group. The last
    /// group cannot be removed.
    pub fn remove_group(&mut self, id: WorkspaceId) -> Result<Workspace<T>, WorkspaceError> {
        if self.group(id).is_none() {
            return Err(WorkspaceError::NoSuchGroup);
        }
        if self.groups.len() == 1 {
            return Err(WorkspaceError::LastGroup);
        }
        let index = self
            .groups
            .iter()
            .position(|g| g.id == id)
            .ok_or(WorkspaceError::NoSuchGroup)?;
        let removed = self.groups.remove(index);
        if self.active == id {
            let next = index.min(self.groups.len() - 1);
            if let Some(g) = self.groups.get(next) {
                self.active = g.id;
            }
        }
        Ok(removed)
    }

    pub fn rename_group(
        &mut self,
        id: WorkspaceId,
        name: impl Into<String>,
        icon: impl Into<String>,
    ) -> Result<(), WorkspaceError> {
        let g = self.group_mut(id).ok_or(WorkspaceError::NoSuchGroup)?;
        g.name = name.into();
        g.icon = icon.into();
        Ok(())
    }

    /// Sets the color of the icon of a group; empty for the usual one.
    pub fn set_group_color(
        &mut self,
        id: WorkspaceId,
        color: impl Into<String>,
    ) -> Result<(), WorkspaceError> {
        let g = self.group_mut(id).ok_or(WorkspaceError::NoSuchGroup)?;
        g.color = color.into();
        Ok(())
    }

    /// Shows a group.
    pub fn activate_group(&mut self, id: WorkspaceId) -> Result<(), WorkspaceError> {
        self.group(id).ok_or(WorkspaceError::NoSuchGroup)?;
        self.active = id;
        Ok(())
    }

    /// Moves a group in the bar to `index` (clamped).
    pub fn move_group(&mut self, id: WorkspaceId, index: usize) -> Result<(), WorkspaceError> {
        let from = self
            .groups
            .iter()
            .position(|g| g.id == id)
            .ok_or(WorkspaceError::NoSuchGroup)?;
        let g = self.groups.remove(from);
        let at = index.min(self.groups.len());
        self.groups.insert(at, g);
        Ok(())
    }
}

impl<T: Clone> Workspaces<T> {
    /// Adds a group with copies of the tabs of another (same panes, split and pins, new tab ids)
    /// and shows it.
    pub fn duplicate_group(
        &mut self,
        from: WorkspaceId,
        name: impl Into<String>,
        icon: impl Into<String>,
    ) -> Result<WorkspaceId, WorkspaceError> {
        let mut copy = self.group(from).ok_or(WorkspaceError::NoSuchGroup)?.clone();
        copy.id = WorkspaceId(self.next_group);
        self.next_group += 1;
        copy.name = name.into();
        copy.icon = icon.into();
        for pane in &mut copy.panes {
            let mut active = None;
            for tab in &mut pane.tabs {
                let old = tab.id;
                tab.id = TabId(self.next_tab);
                self.next_tab += 1;
                if pane.active == Some(old) {
                    active = Some(tab.id);
                }
            }
            pane.active = active;
        }
        let id = copy.id;
        self.groups.push(copy);
        self.active = id;
        Ok(id)
    }
}
