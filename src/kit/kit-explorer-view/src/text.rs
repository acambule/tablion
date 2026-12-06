//! Errors of the file operations in words.

use kit_app::{t, tf};
use kit_explorer::FsError;

pub(crate) fn error_text(error: &FsError) -> String {
    match error {
        FsError::EmptyName => t("explorer.error.empty").to_owned(),
        FsError::ReservedName(name) => tf("explorer.error.reserved", &[("name", name)]),
        FsError::Separator => t("explorer.error.separator").to_owned(),
        FsError::ControlCharacter => t("explorer.error.control").to_owned(),
        FsError::TooLong => t("explorer.error.too_long").to_owned(),
        FsError::OuterSpace => t("explorer.error.outer_space").to_owned(),
        FsError::Exists(name) => tf("explorer.error.exists", &[("name", name)]),
        FsError::Missing(path) => tf(
            "explorer.error.missing",
            &[("path", &path.display().to_string())],
        ),
        FsError::IntoItself => t("explorer.error.into_itself").to_owned(),
        FsError::System(path, reason) => tf(
            "explorer.error.system",
            &[("path", &path.display().to_string()), ("reason", reason)],
        ),
    }
}
