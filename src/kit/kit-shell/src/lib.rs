//! The main window of the application: everything around the content.
//!
//! The shell draws and arranges; it knows no features. Content reaches it through traits, commands
//! leave it through a [`kit_commands::CommandQueue`].
//!
//! * [`window`]: window frame handling for a window without decorations of the window manager
//!   (moving, resizing, maximizing, full screen).
//! * [`titlebar`]: the custom title bar with menu, title and window buttons.
//! * [`menubar`]: the menu bar, drawn from [`kit_commands::menu`] data.
//! * [`activity`] and [`primary`]: the activity bar and the primary sidebar at one window edge.
//! * [`side`]: which edge that is.
//! * [`statusbar`]: the status bar with items that the application registers.
//! * [`keys`]: key strokes to commands, including sequences like `Ctrl+K Ctrl+S`.
//! * [`dock`]: the tab groups and splits of the secondary sidebars, the center and the bottom area.
//!
//! The shell is split from the application so that it can be tested without a window: the tests
//! run egui frames on a plain context and click what they find.

pub mod activity;
pub mod dock;
pub mod keys;
pub mod menubar;
pub mod primary;
pub mod ribbon;
pub mod side;
pub mod statusbar;
pub mod titlebar;
pub mod window;

pub use activity::{
    ActivityBar, ActivityColors, ActivityEvent, ActivityItem, ActivityOutput, ItemKind,
};
pub use dock::{DockColors, DockEvent, DockUi, PanelHost};
pub use keys::{KeyDispatcher, KeyEvent, key_context};
pub use menubar::{BURGER, BurgerEntry, Commands, burger_menu};
pub use primary::{PrimaryOutput, PrimaryState, show_primary};
pub use ribbon::{RibbonBar, RibbonColors, RibbonState};
pub use side::{BarSide, side_at};
pub use statusbar::{StatusBar, StatusColors, StatusItem, StatusItems, StatusOutput, StatusSide};
pub use titlebar::{HEIGHT as TITLE_BAR_HEIGHT, TitleBar, TitleBarOutput, TitleColors, TitleRects};
pub use window::WindowSync;

use kit_i18n::Language;

const EN: &str = include_str!("../catalogs/en.json");
const DE: &str = include_str!("../catalogs/de.json");

/// Registers the catalogs of this crate with `kit-i18n`. Call it once at start-up.
pub fn register_catalogs() {
    kit_i18n::register(Language::En, EN).expect("built-in catalog is valid");
    kit_i18n::register(Language::De, DE).expect("built-in catalog is valid");
}

#[cfg(test)]
mod keys_tests;
#[cfg(test)]
mod primary_tests;
#[cfg(test)]
mod ribbon_tests;
#[cfg(test)]
mod statusbar_tests;
#[cfg(test)]
mod tests;
