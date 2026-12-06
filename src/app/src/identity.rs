//! Who the application is. `cargo xtask init` rewrites this file.

use kit_app::Identity;

pub const IDENTITY: Identity = Identity {
    // Folders and window class: lower case, digits and "-".
    id: "tablion",
    // The name the user reads.
    name: "Tablion",
    version: env!("CARGO_PKG_VERSION"),
};
