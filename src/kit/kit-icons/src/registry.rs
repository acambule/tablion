//! Which picture stands for which function.
//!
//! The code asks for a function (`"edit.cut"`, `"tab.close"`, ...). A mapping says which icon of
//! which pack that is (`"kit:cut"`). There are four layers of mappings, the later one wins: the
//! one of the kit, the one of the application, the one of the pack the user chose, and the user's
//! own. A function whose entry names
//! an icon that does not exist takes the one of the layer below, so nothing is left without a
//! picture.

use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, PoisonError, RwLock};

use crate::bundled;

/// The mapping of the kit.
const KIT_MAPPING: &str = include_str!("../mapping.jsonc");
/// The pack of the icons an application registers one by one with [`register`].
const APP_PACK: &str = "app";

/// Function to `"pack:icon"`.
type Mapping = BTreeMap<&'static str, &'static str>;

#[derive(Default)]
struct Registry {
    /// Pack and name of an icon to its SVG source.
    icons: HashMap<(&'static str, &'static str), &'static str>,
    kit: Mapping,
    app: Mapping,
    chosen: Mapping,
    user: Mapping,
}

static REGISTRY: LazyLock<RwLock<Registry>> = LazyLock::new(|| {
    let mut registry = Registry::default();
    registry.add_pack("codicons", bundled::CODICONS);
    registry.add_pack("kit", bundled::KIT);
    // The file is part of the crate; a test makes sure it can be read and resolves.
    registry.kit = parse(KIT_MAPPING).unwrap_or_default();
    RwLock::new(registry)
});

fn leak(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

/// A mapping file: a flat object, function to `"pack:icon"`, comments allowed. Names are kept for
/// as long as the program runs, which mapping files read once at start-up can afford.
fn parse(text: &str) -> Result<Mapping, String> {
    let entries: BTreeMap<String, String> =
        serde_json::from_str(&kit_jsonc::to_json(text)).map_err(|e| e.to_string())?;
    Ok(entries
        .iter()
        .map(|(function, icon)| (leak(function), leak(icon)))
        .collect())
}

impl Registry {
    fn add_pack(&mut self, pack: &'static str, icons: &[(&'static str, &'static str)]) {
        for &(name, source) in icons {
            self.icons.insert((pack, name), source);
        }
    }

    fn icon(&self, target: &str) -> Option<&'static str> {
        let (pack, name) = target.split_once(':')?;
        self.icons.get(&(pack, name)).copied()
    }

    /// The layers, the strongest first.
    fn layers(&self) -> [&Mapping; 4] {
        [&self.user, &self.chosen, &self.app, &self.kit]
    }

    /// The `"pack:icon"` of the first of `layers` that names an icon there is.
    fn target(&self, layers: &[&Mapping], function: &str) -> Option<&'static str> {
        layers.iter().find_map(|layer| {
            let target = *layer.get(function)?;
            self.icon(target).map(|_| target)
        })
    }

    fn resolve(&self, function: &str) -> Option<&'static str> {
        self.layers()
            .into_iter()
            .find_map(|layer| self.icon(layer.get(function)?))
    }

    /// The entries of a layer that name no icon, as messages.
    fn unresolved(&self, layer: &Mapping) -> Vec<String> {
        layer
            .iter()
            .filter(|(_, target)| self.icon(target).is_none())
            .map(|(function, target)| format!("{function}: there is no icon \"{target}\""))
            .collect()
    }
}

fn read() -> std::sync::RwLockReadGuard<'static, Registry> {
    REGISTRY.read().unwrap_or_else(PoisonError::into_inner)
}

fn write() -> std::sync::RwLockWriteGuard<'static, Registry> {
    REGISTRY.write().unwrap_or_else(PoisonError::into_inner)
}

/// Adds a pack of icons: its name and the SVG sources by the names of the icons. Icons of a pack
/// that was added before are replaced.
pub fn register_pack(pack: &'static str, icons: &[(&'static str, &'static str)]) {
    write().add_pack(pack, icons);
}

/// Adds a pack read at run time (from files of the user). The texts are kept for as long as the
/// program runs, so add a pack once, not on every frame.
pub fn add_pack(pack: &str, icons: &[(String, String)]) {
    let pack = leak(pack);
    let icons: Vec<(&'static str, &'static str)> = icons
        .iter()
        .map(|(name, source)| (leak(name), leak(source)))
        .collect();
    write().add_pack(pack, &icons);
}

/// Takes a pack away again. Mapping entries that name its icons fall back to the layer below.
pub fn remove_pack(pack: &str) {
    write().icons.retain(|(p, _), _| *p != pack);
}

/// The packs there are, each with the names of its icons, both sorted. The icons an application
/// registered one by one are no pack.
pub fn packs() -> Vec<(&'static str, Vec<&'static str>)> {
    let registry = read();
    let mut packs: BTreeMap<&'static str, Vec<&'static str>> = BTreeMap::new();
    for &(pack, name) in registry.icons.keys() {
        if pack != APP_PACK {
            packs.entry(pack).or_default().push(name);
        }
    }
    packs
        .into_iter()
        .map(|(pack, mut names)| {
            names.sort_unstable();
            (pack, names)
        })
        .collect()
}

/// Sets the mapping of the pack the user chose for the interface (`None`: the standard icons).
pub fn set_chosen_mapping(text: Option<&str>) -> Result<Vec<String>, String> {
    let mapping = text.map(parse).transpose()?.unwrap_or_default();
    let mut registry = write();
    let problems = registry.unresolved(&mapping);
    registry.chosen = mapping;
    Ok(problems)
}

/// Adds the mapping of the application (the content of a mapping file) to what is there. Entries
/// that name no icon are returned as messages; register the packs first.
pub fn register_mapping(text: &str) -> Result<Vec<String>, String> {
    let mapping = parse(text)?;
    let mut registry = write();
    let problems = registry.unresolved(&mapping);
    registry.app.extend(mapping);
    Ok(problems)
}

/// Sets the mapping of the user (`None` removes it). Entries that name no icon are returned as
/// messages and have no effect.
pub fn set_user_mapping(text: Option<&str>) -> Result<Vec<String>, String> {
    let mapping = text.map(parse).transpose()?.unwrap_or_default();
    let mut registry = write();
    let problems = registry.unresolved(&mapping);
    registry.user = mapping;
    Ok(problems)
}

/// Adds icons of the application one by one: the function and the SVG source (`include_str!`).
/// A short way for an application with a few icons of its own, without packs and mapping files.
/// Call it before the icon is first drawn.
pub fn register(icons: &[(&'static str, &'static str)]) {
    let mut registry = write();
    for &(function, source) in icons {
        registry.icons.insert((APP_PACK, function), source);
        let target = leak(&format!("{APP_PACK}:{function}"));
        registry.app.insert(function, target);
    }
}

/// Every function that has an icon, sorted.
pub fn names() -> Vec<&'static str> {
    let registry = read();
    let mut names: Vec<&'static str> = registry
        .layers()
        .into_iter()
        .flat_map(|layer| layer.keys().copied())
        .filter(|function| registry.resolve(function).is_some())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The `"pack:icon"` of a function without the chosen pack and without the user's changes: what a
/// mapping of a pack is laid over.
pub fn standard_target(function: &str) -> Option<&'static str> {
    let registry = read();
    registry.target(&[&registry.app, &registry.kit], function)
}

/// The `"pack:icon"` of a function without the user's changes: what these are laid over.
pub fn chosen_target(function: &str) -> Option<&'static str> {
    let registry = read();
    registry.target(&[&registry.chosen, &registry.app, &registry.kit], function)
}

/// The SVG source for a function, or for one icon of a pack named as `"pack:icon"`.
pub fn svg(name: &str) -> Option<&'static str> {
    let registry = read();
    registry.resolve(name).or_else(|| registry.icon(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_of_the_kit_names_an_icon() {
        let registry = read();
        assert!(registry.kit.len() > 60);
        assert_eq!(registry.unresolved(&registry.kit), Vec::<String>::new());
    }

    #[test]
    fn a_later_layer_wins_and_a_missing_icon_falls_back() {
        let mut registry = Registry::default();
        registry.add_pack("a", &[("one", "<a/>"), ("two", "<b/>")]);
        registry.kit = parse(r#"{ "f": "a:one", "g": "a:one" }"#).unwrap();
        registry.app = parse(r#"{ "g": "a:two" }"#).unwrap();
        registry.user = parse("{ // mine\n \"f\": \"a:two\", \"g\": \"a:gone\", }").unwrap();
        assert_eq!(registry.resolve("f"), Some("<b/>"), "the user wins");
        assert_eq!(
            registry.resolve("g"),
            Some("<b/>"),
            "the user's entry is broken"
        );
        assert_eq!(registry.resolve("h"), None);
        assert_eq!(registry.unresolved(&registry.user).len(), 1);
    }

    #[test]
    fn a_file_that_is_no_mapping_is_refused() {
        assert!(parse("[1, 2]").is_err());
        assert!(set_user_mapping(Some("{ \"a\": 1 }")).is_err());
    }
}
