//! Reads the license file that is built into the program (`cargo xtask licenses`) back into one
//! entry per component.

use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The license texts of everything that is part of the program.
const FILE: &str = include_str!("../../../packaging/THIRD-PARTY-LICENSES.txt");

/// One component that comes from others.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Component {
    /// Name and version.
    pub name: String,
    pub license: String,
    /// Where it lives; only known for a component whose package has no license text.
    pub repository: Option<String>,
    pub texts: Vec<String>,
}

impl Component {
    /// The name without the version.
    fn package(&self) -> &str {
        self.name.split(' ').next().unwrap_or_default()
    }

    /// The index in [`GROUPS`] of the theme it belongs to; the last one collects the rest.
    pub fn group(&self) -> usize {
        let package = self.package();
        GROUPS
            .iter()
            .position(|(_, names)| names.split_whitespace().any(|n| n == package))
            .unwrap_or(GROUPS.len() - 1)
    }

    /// The catalog key of the line that says what it is and what Tablion uses it for.
    pub fn description_key(&self) -> String {
        format!("component.{}", self.package())
    }
}

/// The themes the components are shown under, in the order of the list: the catalog key of
/// the heading and the packages. The last one collects the technical rest.
pub const GROUPS: &[(&str, &str)] = &[
    ("about.group.interface", "eframe egui emath ecolor epaint"),
    (
        "about.group.windows",
        "winit egui-winit dpi raw-window-handle cursor-icon sctk-adwaita smithay-client-toolkit \
         calloop calloop-wayland-source wayland-backend wayland-client wayland-csd-frame \
         wayland-cursor wayland-protocols wayland-protocols-experimental wayland-protocols-misc \
         wayland-protocols-plasma wayland-protocols-wlr wayland-sys xcursor xkbcommon-dl \
         xkeysym as-raw-xcb-connection gethostname glutin_glx_sys x11-dl x11rb x11rb-protocol",
    ),
    (
        "about.group.graphics",
        "ash bit-set bit-vec codespan-reporting egui-wgpu egui_glow glow glutin glutin-winit \
         glutin_egl_sys gpu-allocator half khronos-egl naga naga-types ordered-float presser \
         renderdoc-sys spirv termcolor type-map unicode-width wgpu wgpu-core \
         wgpu-core-deps-windows-linux-android wgpu-hal wgpu-naga-bridge wgpu-types",
    ),
    (
        "about.group.fonts",
        "ab_glyph ab_glyph_rasterizer owned_ttf_parser ttf-parser epaint_default_fonts \
         fearless_simd font-types glifo guillotiere harfrust linebender_resource_handle peniko \
         read-fonts self_cell skrifa unicode-general-category unicode-segmentation vello_common \
         vello_cpu",
    ),
    (
        "about.group.symbols",
        "Icons arrayref color data-url euclid float-cmp imagesize kurbo pico-args polycool \
         resvg rgb roxmltree simplecss siphasher strict-num svgtypes tiny-skia tiny-skia-path \
         usvg",
    ),
    (
        "about.group.images",
        "adler2 byteorder-lite crc32fast fax fdeflate flate2 image miniz_oxide moxcms png pxfm \
         quick-error simd-adler32 tiff weezl zlib-rs zune-core zune-jpeg arboard \
         smithay-clipboard",
    ),
    (
        "about.group.accessibility",
        "accesskit accesskit_atspi_common accesskit_consumer accesskit_unix accesskit_winit \
         atspi atspi-common atspi-proxies async-broadcast async-channel async-executor async-io \
         async-lock async-process async-signal async-task atomic-waker blocking \
         concurrent-queue endi enumflags2 event-listener event-listener-strategy futures-core \
         futures-io futures-lite futures-task futures-util hex ordered-stream parking phf \
         phf_shared pin-project-lite piper polling signal-hook-registry uuid zbus zbus-lockstep \
         zbus_names zbus_xml zcheapstr zvariant",
    ),
    (
        "about.group.internet",
        "form_urlencoded icu_collections icu_locale_core icu_normalizer icu_normalizer_data \
         icu_properties icu_properties_data icu_provider idna idna_adapter litemap \
         percent-encoding potential_utf stable_deref_trait tinystr url utf8_iter utf_types \
         webbrowser writeable yoke zerofrom zerotrie zerovec",
    ),
    (
        "about.group.log",
        "crossbeam-channel deranged lazy_static log matchers nu-ansi-term num-conv powerfmt \
         sharded-slab symlink thread_local time time-core tracing tracing-appender tracing-core \
         tracing-subscriber",
    ),
    ("about.group.data", "itoa serde serde_core serde_json zmij"),
    (
        "about.group.search",
        "aho-corasick memchr regex regex-automata regex-syntax",
    ),
    (
        "about.group.other",
        "ahash allocator-api2 arrayvec async-recursion async-trait bitflags bytemuck \
         bytemuck_derive cfg-if crossbeam-utils displaydoc dlib document-features downcast-rs \
         either enumflags2_derive equivalent errno fastrand foldhash futures-macro getrandom \
         hashbrown indexmap itertools libc libloading libm linux-raw-sys litrs lock_api memmap2 \
         nohash-hasher num-traits once_cell parking_lot parking_lot_core phf_generator \
         phf_macros pollster proc-macro-crate proc-macro2 profiling quick-xml quote rfd \
         rustc-hash rustix scoped-tls scopeguard serde_derive serde_repr slab smallvec smol_str \
         static_assertions syn synstructure thiserror thiserror-impl time-macros toml_datetime \
         toml_edit toml_parser tracing-attributes unicode-ident wayland-scanner web-time winnow \
         yoke-derive zbus-lockstep-macros zbus_macros zerocopy zerocopy-derive zerofrom-derive \
         zerovec-derive zvariant_derive zvariant_utils",
    ),
];

/// The components, the icons first, then by name.
pub static COMPONENTS: LazyLock<Vec<Component>> = LazyLock::new(|| parse(FILE));

const ICONS: &str = "Icons (Codicons, Microsoft Corporation)";
const ICONS_LICENSE: &str = "CC-BY-4.0, MIT";
const BARE: &str = "Components whose package has no license text of its own";

/// A block starts with a line of this many `=`, its components and as many `-`. Texts have
/// rules of their own, of other lengths or without the second line.
const RULE: usize = 64;

fn is_rule(line: &str, with: char) -> bool {
    line.len() == RULE && line.chars().all(|c| c == with)
}

/// `name version (license)`.
fn component(line: &str) -> Option<(&str, &str)> {
    let (name, license) = line.split_once(" (")?;
    Some((name.trim(), license.strip_suffix(')')?))
}

/// The blocks of the file: the lines that name components, and the lines of the text.
fn blocks<'a>(lines: &'a [&'a str]) -> Vec<(&'a [&'a str], &'a [&'a str])> {
    // (first name line, the line of `-`)
    let mut starts = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !is_rule(line, '=') {
            continue;
        }
        let names = lines
            .iter()
            .skip(i + 1)
            .take_while(|l| component(l).is_some())
            .count();
        let rule = i + 1 + names;
        if names > 0 && lines.get(rule).is_some_and(|l| is_rule(l, '-')) {
            starts.push((i + 1, rule));
        }
    }
    let ends = starts
        .iter()
        .skip(1)
        .map(|(first, _)| first - 1)
        .chain([lines.len()]);
    starts
        .iter()
        .zip(ends)
        .filter_map(|(&(first, rule), end)| {
            Some((lines.get(first..rule)?, lines.get(rule + 1..end)?))
        })
        .collect()
}

fn parse(file: &str) -> Vec<Component> {
    let lines: Vec<&str> = file.lines().collect();
    let mut found: BTreeMap<String, Component> = BTreeMap::new();
    for (names, text) in blocks(&lines) {
        let text = text.join("\n").trim_end().to_owned();
        for (name, license) in names.iter().filter_map(|l| component(l)) {
            let entry = found.entry(name.to_lowercase()).or_default();
            entry.name = name.to_owned();
            entry.license = license.to_owned();
            entry.texts.push(text.clone());
        }
    }
    // The list of the components without a text: `  name version (license) repository`.
    let bare = lines
        .iter()
        .skip_while(|l| **l != BARE)
        .skip_while(|l| !l.starts_with("  "))
        .take_while(|l| l.starts_with("  "));
    for line in bare {
        let Some((head, repository)) = line.trim().rsplit_once(' ') else {
            continue;
        };
        let Some((name, license)) = component(head) else {
            continue;
        };
        let entry = found.entry(name.to_lowercase()).or_default();
        entry.name = name.to_owned();
        entry.license = license.to_owned();
        entry.repository = (repository != "-").then(|| repository.to_owned());
    }

    let mut components = Vec::with_capacity(found.len() + 1);
    // The icons come before the first block, with their texts.
    let icons: Vec<&str> = lines
        .iter()
        .skip_while(|l| **l != ICONS)
        .skip(2)
        .take_while(|l| **l != BARE && !is_rule(l, '='))
        .copied()
        .collect();
    if !icons.is_empty() {
        components.push(Component {
            name: ICONS.to_owned(),
            license: ICONS_LICENSE.to_owned(),
            repository: None,
            texts: vec![icons.join("\n").trim_end().to_owned()],
        });
    }
    components.extend(found.into_values());
    components
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_become_one_entry_per_component() {
        let rule = "=".repeat(RULE);
        let line = "-".repeat(RULE);
        let file = format!(
            "{ICONS}\n----\nicon text\n\n{BARE}\n----\nwhy\n\n  c 1.0 (MIT OR Apache-2.0) https://c\n\n\n\
             {rule}\nb 2.0 (MIT)\na 1.0 (MIT)\n{line}\nfirst\n{rule}\nstill first\n\n\n\
             {rule}\na 1.0 (MIT)\n{line}\nsecond\n"
        );
        let all = parse(&file);
        let names: Vec<&str> = all.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, [ICONS, "a 1.0", "b 2.0", "c 1.0"]);
        assert_eq!(all[1].texts.len(), 2);
        assert_eq!(all[1].texts[1], "second");
        assert!(all[2].texts[0].ends_with("still first"), "{:?}", all[2]);
        assert_eq!(all[3].repository.as_deref(), Some("https://c"));
        assert_eq!(all[3].license, "MIT OR Apache-2.0");
        assert_eq!(all[0].texts, ["icon text"]);
    }

    #[test]
    fn every_component_of_the_built_in_file_has_a_license_and_a_text_or_a_place() {
        assert!(COMPONENTS.len() > 300, "{}", COMPONENTS.len());
        for c in COMPONENTS.iter() {
            assert!(!c.license.is_empty(), "{}", c.name);
            assert!(!c.texts.is_empty() || c.repository.is_some(), "{}", c.name);
        }
        assert!(COMPONENTS.iter().any(|c| c.name.starts_with("egui ")));
    }

    /// A new dependency has to be put under a theme, and a removed one taken out.
    #[test]
    fn every_component_is_listed_in_exactly_one_group() {
        let listed: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, names)| names.split_whitespace())
            .collect();
        for c in COMPONENTS.iter() {
            let count = listed.iter().filter(|n| **n == c.package()).count();
            assert_eq!(count, 1, "{}", c.name);
        }
        let stale: Vec<&&str> = listed
            .iter()
            .filter(|n| COMPONENTS.iter().all(|c| c.package() != **n))
            .collect();
        assert!(stale.is_empty(), "{stale:?}");
    }

    /// A new dependency needs its line in both catalogs.
    #[test]
    fn every_component_is_described_in_both_languages() {
        use kit_app::Application;
        let catalogs = crate::application::Tablion::default().catalogs();
        for (language, catalog) in [("en", catalogs.en), ("de", catalogs.de)] {
            let missing: Vec<String> = COMPONENTS
                .iter()
                .map(Component::description_key)
                .filter(|key| !catalog.contains(&format!("\"{key}\":")))
                .collect();
            assert!(missing.is_empty(), "{language}: {missing:?}");
        }
    }
}
