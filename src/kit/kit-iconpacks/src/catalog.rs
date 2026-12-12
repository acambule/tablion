//! The packs that can be downloaded: a fixed list, each with a fixed version, the checksum of its
//! archive, its license and the mapping shipped for it.

/// A pack that can be downloaded.
#[derive(Clone, Copy, Debug)]
pub struct Download {
    /// The id the pack gets; its folder and the pack part of `"pack:icon"`.
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    /// The SPDX id of the license of the icons.
    pub license: &'static str,
    /// An `https` address of a `.zip` or `.tgz` file that never changes.
    pub url: &'static str,
    /// Of the file behind `url`, in small hexadecimal letters.
    pub sha256: &'static str,
    /// The folder of the icons in the archive.
    pub folder: &'static str,
    /// Function to `"pack:icon"`, for the functions of the kit.
    pub mapping: &'static str,
}

/// The packs offered.
pub const DOWNLOADS: &[Download] = &[
    Download {
        id: "bootstrap-icons",
        name: "Bootstrap Icons",
        version: "1.13.2",
        license: "MIT",
        url: "https://github.com/twbs/icons/releases/download/v1.13.2/bootstrap-icons-1.13.2.zip",
        sha256: "37d3a6afa8156002ad14d93c3e9b5efcd2744a6982995566c8f754fc10d18832",
        folder: "bootstrap-icons-1.13.2",
        mapping: include_str!("../mappings/bootstrap-icons.jsonc"),
    },
    Download {
        id: "lucide",
        name: "Lucide",
        version: "1.91.0",
        license: "ISC",
        url: "https://github.com/lucide-icons/lucide/releases/download/1.91.0/lucide-icons-1.91.0.zip",
        sha256: "533deedc372b9b0da1c1b44254793597be2e8cee5091a1cf4710db7718aac8a1",
        folder: "icons",
        mapping: include_str!("../mappings/lucide.jsonc"),
    },
    Download {
        id: "tabler",
        name: "Tabler Icons",
        version: "3.57.0",
        license: "MIT",
        url: "https://registry.npmjs.org/@tabler/icons/-/icons-3.57.0.tgz",
        sha256: "2f8ece2bc721a92e5211f614dd1f14aed18e54627a0f285efc98ed2971b23d0f",
        folder: "package/icons/outline",
        mapping: include_str!("../mappings/tabler.jsonc"),
    },
];
