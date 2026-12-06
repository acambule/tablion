//! The default ribbon as data. Like the menu it names commands, not code: a button is the id of a
//! command; its label comes from the command title, tab and group titles from the catalogs
//! (`ribbon.tab.<tab>` and `ribbon.group.<tab>.<group>`).

use kit_i18n::{Language, t_in};

/// An entry of a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RibbonItem {
    /// A large button over the full height of the group.
    Big(&'static str),
    /// A small button; up to [`STACK`] of them stand on top of each other.
    Small(&'static str),
    /// A drop-down list for a dynamic set of choices (like a dynamic submenu): the id is not a
    /// command. It takes the place of a small button in a stack.
    Dropdown(&'static str),
    /// Ends a stack of small buttons and draws a line.
    Separator,
}

/// How many small buttons stand on top of each other.
pub const STACK: usize = 3;

/// A column of a group as it is drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Column {
    Big(&'static str),
    Stack(Vec<&'static str>),
    Separator,
}

/// A titled group of buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: &'static str,
    pub items: Vec<RibbonItem>,
}

impl Group {
    /// Packs the items into columns: small buttons in stacks, a big button or a separator ends a
    /// stack.
    pub fn columns(&self) -> Vec<Column> {
        let mut out = Vec::new();
        let mut stack: Vec<&'static str> = Vec::new();
        let flush = |stack: &mut Vec<&'static str>, out: &mut Vec<Column>| {
            if !stack.is_empty() {
                out.push(Column::Stack(std::mem::take(stack)));
            }
        };
        for item in &self.items {
            match *item {
                RibbonItem::Small(id) | RibbonItem::Dropdown(id) => {
                    stack.push(id);
                    if stack.len() == STACK {
                        flush(&mut stack, &mut out);
                    }
                }
                RibbonItem::Big(id) => {
                    flush(&mut stack, &mut out);
                    out.push(Column::Big(id));
                }
                RibbonItem::Separator => {
                    flush(&mut stack, &mut out);
                    out.push(Column::Separator);
                }
            }
        }
        flush(&mut stack, &mut out);
        out
    }

    /// The command ids of the group.
    pub fn commands(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.items.iter().filter_map(|i| match i {
            RibbonItem::Big(id) | RibbonItem::Small(id) => Some(*id),
            RibbonItem::Dropdown(_) | RibbonItem::Separator => None,
        })
    }
}

/// A tab of the ribbon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub id: &'static str,
    pub groups: Vec<Group>,
}

impl Tab {
    /// The title in a language.
    pub fn title_in(&self, language: Language) -> String {
        t_in(language, &format!("ribbon.tab.{}", self.id)).to_owned()
    }

    /// The title of one of its groups in a language.
    pub fn group_title_in(&self, group: &Group, language: Language) -> String {
        t_in(language, &format!("ribbon.group.{}.{}", self.id, group.id)).to_owned()
    }
}

/// The ribbon: tabs from left to right.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ribbon {
    pub tabs: Vec<Tab>,
}

impl Ribbon {
    /// All command ids of the ribbon.
    pub fn commands(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.tabs
            .iter()
            .flat_map(|t| &t.groups)
            .flat_map(|g| g.commands())
    }
}

use RibbonItem::{Big as B, Dropdown as D, Small as M};

/// The ribbon every application starts with. The application adds its own tabs and groups.
pub fn default_ribbon() -> Ribbon {
    let group = |id, items: &[RibbonItem]| Group {
        id,
        items: items.to_vec(),
    };
    let tab = |id, groups: Vec<Group>| Tab { id, groups };
    Ribbon {
        tabs: vec![
            tab(
                "home",
                vec![
                    group("file", &[B("app.new"), B("app.open"), B("app.save")]),
                    group("edit", &[M("app.undo"), M("app.redo")]),
                ],
            ),
            tab(
                "view",
                vec![
                    group(
                        "panels",
                        &[
                            M("app.toggleSidebar"),
                            M("app.toggleBottomPanel"),
                            M("app.toggleActivityBar"),
                            M("app.toggleStatusBar"),
                        ],
                    ),
                    group(
                        "appearance",
                        &[
                            M("app.switchTheme"),
                            M("app.toggleRibbon"),
                            D("app.language"),
                        ],
                    ),
                ],
            ),
            tab(
                "help",
                vec![group(
                    "help",
                    &[B("app.showWelcome"), B("app.showShortcuts"), B("app.about")],
                )],
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::RibbonItem::Separator as S;
    use super::*;
    use crate::Registry;
    use std::collections::BTreeSet;

    #[test]
    fn small_buttons_stack_in_threes_and_break_on_big_or_separator() {
        let g = Group {
            id: "g",
            items: vec![M("1"), M("2"), M("3"), M("4"), B("5"), M("6"), S, M("7")],
        };
        let shape: Vec<String> = g
            .columns()
            .iter()
            .map(|c| match c {
                Column::Big(_) => "B".into(),
                Column::Stack(s) => format!("S{}", s.len()),
                Column::Separator => "|".into(),
            })
            .collect();
        assert_eq!(shape, ["S3", "S1", "B", "S1", "|", "S1"]);
    }

    #[test]
    fn ids_are_unique() {
        let ribbon = default_ribbon();
        let tabs: BTreeSet<_> = ribbon.tabs.iter().map(|t| t.id).collect();
        assert_eq!(tabs.len(), ribbon.tabs.len());
        for tab in &ribbon.tabs {
            let groups: BTreeSet<_> = tab.groups.iter().map(|g| g.id).collect();
            assert_eq!(groups.len(), tab.groups.len(), "tab {}", tab.id);
        }
    }

    #[test]
    fn every_button_is_a_known_command() {
        let registry = Registry::core();
        for id in default_ribbon().commands() {
            assert!(registry.contains(id), "unknown command {id}");
        }
    }

    #[test]
    fn titles_exist_in_both_languages() {
        crate::register_catalogs();
        for tab in &default_ribbon().tabs {
            for language in Language::ALL {
                let title = tab.title_in(language);
                assert!(!title.starts_with("ribbon."), "{} ({language:?})", tab.id);
                for group in &tab.groups {
                    let title = tab.group_title_in(group, language);
                    assert!(
                        !title.starts_with("ribbon."),
                        "{}.{} ({language:?})",
                        tab.id,
                        group.id
                    );
                }
            }
        }
    }
}
