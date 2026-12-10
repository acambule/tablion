//! The icons of the sidebar: drawings of our own, 16 points, tinted when drawn.

pub const ICONS: &[(&str, &str)] = &[
    ("place.cloud", include_str!("../icons/cloud.svg")),
    ("place.code", include_str!("../icons/code.svg")),
    ("place.desktop", include_str!("../icons/desktop.svg")),
    ("place.documents", include_str!("../icons/documents.svg")),
    ("place.downloads", include_str!("../icons/downloads.svg")),
    ("place.drive", include_str!("../icons/drive.svg")),
    ("place.home", include_str!("../icons/home.svg")),
    ("place.music", include_str!("../icons/music.svg")),
    ("place.pictures", include_str!("../icons/pictures.svg")),
    ("place.star", include_str!("../icons/star.svg")),
    ("place.usb", include_str!("../icons/usb.svg")),
    ("place.videos", include_str!("../icons/videos.svg")),
];

#[cfg(test)]
mod tests {
    #[test]
    fn every_icon_draws() {
        for (name, svg) in super::ICONS {
            let raster = kit_icons::render(svg, 32).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(raster.rgba.iter().any(|p| *p != 0), "{name} draws nothing");
        }
    }
}
