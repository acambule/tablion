//! Tab groups ("workspaces"), each with one, two or four panes, each pane with tabs.
//!
//! The crate knows nothing about windows or about what a tab shows: a tab carries a payload `T`
//! of the application. It holds the rules that must not depend on drawing:
//!
//! * **Ids are stable** and unique over everything: a [`TabId`] never changes when tabs move
//!   between panes or groups, and never refers to another tab later.
//! * **Pinned tabs come first** in their pane. Moving and pinning keep that.
//! * **Empty places are kept.** A group always has four panes; the [`Split`] says how many are
//!   shown. Reducing the split hides panes without losing their tabs.
//! * **The state is saved as JSON with a schema version.** A file of a newer version is refused,
//!   not read half and overwritten later; see [`Workspaces::from_json`].

mod model;
mod ops;
mod persist;

pub use model::{Pane, Slot, Split, Tab, TabId, Workspace, WorkspaceId, Workspaces};
pub use ops::{Closed, Place, WorkspaceError};
pub use persist::{LoadError, SCHEMA};

#[cfg(test)]
mod tests;
