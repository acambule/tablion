use kit_workspaces::{Place, Slot, Split, TabId, WorkspaceId};

/// What the user asked for with a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAction {
    Close,
    CloseOthers,
    CloseToLeft,
    CloseToRight,
    TogglePin,
    Duplicate,
    MoveToGroup(WorkspaceId),
    MoveToNewGroup,
}

/// What the user asked for with a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupAction {
    /// Ask for a new name and icon.
    Rename,
    Close,
    Duplicate,
}

/// What happened in a frame. The view changes nothing itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A tab was clicked.
    ActivateTab(TabId),
    /// A press inside a pane that is not the focused one.
    FocusPane(WorkspaceId, Slot),
    /// The "+" of a pane, or a double click on its free bar.
    NewTab(WorkspaceId, Slot),
    Tab(TabId, TabAction),
    /// A tab was dropped. `to.index` counts the tabs of the target pane without this one.
    MoveTab {
        tab: TabId,
        to: Place,
    },
    ActivateGroup(WorkspaceId),
    NewGroup,
    Group(WorkspaceId, GroupAction),
    /// A group was dropped at `index` among the other groups.
    MoveGroup {
        group: WorkspaceId,
        index: usize,
    },
    SetSplit(WorkspaceId, Split),
}
