//! The icons of the sidebar: a pack of drawings of our own (16 points, tinted when drawn) and the
//! mapping that says which function of Tablion each stands for.

use kit_app::IconPack;

pub const PACKS: &[IconPack] = &[(
    "tablion",
    &[
        ("cloud", include_str!("../icons/cloud.svg")),
        ("code", include_str!("../icons/code.svg")),
        ("desktop", include_str!("../icons/desktop.svg")),
        ("documents", include_str!("../icons/documents.svg")),
        ("downloads", include_str!("../icons/downloads.svg")),
        ("drive", include_str!("../icons/drive.svg")),
        ("home", include_str!("../icons/home.svg")),
        ("music", include_str!("../icons/music.svg")),
        ("pictures", include_str!("../icons/pictures.svg")),
        ("star", include_str!("../icons/star.svg")),
        ("usb", include_str!("../icons/usb.svg")),
        ("videos", include_str!("../icons/videos.svg")),
    ],
)];

pub const MAPPING: &str = include_str!("../icons/mapping.jsonc");

#[cfg(test)]
mod tests {
    #[test]
    fn every_function_of_the_mapping_has_an_icon_that_draws() {
        for &(pack, icons) in super::PACKS {
            kit_icons::register_pack(pack, icons);
        }
        let problems = kit_icons::register_mapping(super::MAPPING).expect("a mapping file");
        assert_eq!(problems, Vec::<String>::new());
        for &(_, icons) in super::PACKS {
            for (name, _) in icons {
                let function = format!("place.{name}");
                let svg = kit_icons::svg(&function).unwrap_or_else(|| panic!("{function}"));
                let raster = kit_icons::render(svg, 32).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert!(raster.rgba.iter().any(|p| *p != 0), "{name} draws nothing");
            }
        }
    }
}

/// What the downloadable packs show for the functions of Tablion, by pack.
pub const DOWNLOAD_MAPPINGS: &[(&str, &str)] = &[
    (
        "bootstrap-icons",
        include_str!("../icons/bootstrap-icons.jsonc"),
    ),
    ("lucide", include_str!("../icons/lucide.jsonc")),
    ("tabler", include_str!("../icons/tabler.jsonc")),
];

#[cfg(test)]
mod download_tests {
    use super::*;

    #[test]
    fn every_download_has_the_functions_of_tablion() {
        for pack in kit_iconpacks::DOWNLOADS {
            let (_, text) = DOWNLOAD_MAPPINGS
                .iter()
                .find(|(id, _)| *id == pack.id)
                .unwrap_or(&("", ""));
            for line in MAPPING.lines().filter(|l| l.trim().starts_with('"')) {
                let function = line.split('"').nth(1).unwrap_or_default();
                assert!(
                    text.contains(&format!("\"{function}\": \"{}:", pack.id)),
                    "{}: {function}",
                    pack.id
                );
            }
        }
    }
}
