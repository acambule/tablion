//! UI-independent docking model of the application.
//!
//! The user interface consists of four dock containers ([`Container::Left`],
//! [`Container::Right`], [`Container::Center`] and the bottom area [`Container::Bottom`]).
//! Each container holds a tree of tab groups ([`TabGroup`]) and splits ([`Node::Split`]).
//! The menu bar, tab bar and status bar are not part of the dock tree but of the
//! [`ShellConfig`].
//!
//! All changes go through [`DockLayout`]; after every operation the invariants of
//! [`DockLayout::validate`] hold (no empty groups, no splits with only one child, every
//! panel present exactly once).

mod model;
mod ops;
mod shell;

pub use model::{
    Axis, Container, DockLayout, GroupId, Node, Origin, PanelId, PanelKind, Side, TabGroup,
};
pub use ops::{DockError, DropTarget};
pub use shell::{ShellConfig, UiConfig};

#[cfg(test)]
mod tests;
