//! Drawing of tab groups: the bar of groups, a tab bar and a body for each pane, and the split of
//! one, two or four panes.
//!
//! The crate draws a [`kit_workspaces::Workspaces`] and changes nothing in it. What the user
//! asks for (a click on a tab, a drop, a menu entry) comes back as [`Event`]s that the
//! application carries out, so it can ask first (close a group with running work) or refuse.
//! What a tab shows is the application's: it draws the body of each pane through [`ViewHost`].
//!
//! * The bar of groups is shown while there is more than one group.
//! * Tabs shrink to fit; what still does not fit is reached from a menu at the end of the bar.
//! * A tab can be dragged to a pane, to a place between tabs, and to a group in the bar; a group
//!   can be dragged to another place in the bar. Escape cancels.
//! * Files dragged over a tab or a group are dropped into its folder ([`ViewHost::tab_folder`]);
//!   a tab or group that the pointer rests on comes to the front.
//! * With a split, the pane that has the focus has a colored line on its tab bar and the other
//!   panes are dimmed.

mod bars;
mod event;
mod filedrop;
mod layout;
mod view;

pub use event::{Event, GroupAction, TabAction};
pub use view::{Geometry, GroupMenu, PaneGeo, TabMenu, ViewColors, ViewHost, WorkspacesView};

/// Registers the texts of this crate with `kit-i18n`. Call it once at start-up.
pub fn register_catalogs() {
    use kit_app::Language;
    kit_dnd::register_catalogs();
    kit_app::kit_i18n::register(Language::En, EN).expect("built-in catalog is valid");
    kit_app::kit_i18n::register(Language::De, DE).expect("built-in catalog is valid");
}

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");

#[cfg(test)]
mod tests;
