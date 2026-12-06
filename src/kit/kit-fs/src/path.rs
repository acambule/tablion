//! Cleaning paths without asking the disk.

use std::path::{Component, Path, PathBuf};

/// Removes `.` and resolves `..` purely in the text (`a/b/../c` becomes `a/c`). Symbolic links
/// are not followed; a `..` at the start of a relative path stays. A path ending in `..` has no
/// file name, so the tree would show the whole path as the name.
pub fn clean_path(path: &Path) -> PathBuf {
    // The trash location is a name, not a path: nothing to clean.
    if crate::trash::is_location(path) {
        return path.to_owned();
    }
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                let can_pop = matches!(out.components().next_back(), Some(Component::Normal(_)));
                if can_pop {
                    out.pop();
                } else if !matches!(
                    out.components().next_back(),
                    Some(Component::RootDir | Component::Prefix(_))
                ) {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() && !path.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// The number of the device a path is on, or `None` if it cannot be read. With `follow`, a
/// link is followed (the device of the folder it leads to), else it is the link itself.
/// Reads the file system: not for the window thread.
pub fn device(path: &Path, follow: bool) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    let meta = if follow {
        std::fs::metadata(path)
    } else {
        std::fs::symlink_metadata(path)
    };
    meta.ok().map(|m| m.dev())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> String {
        clean_path(Path::new(s)).display().to_string()
    }

    #[test]
    fn dots_are_resolved_textually() {
        assert_eq!(c("/a/b/../c"), "/a/c");
        assert_eq!(c("/a/./b/./c"), "/a/b/c");
        assert_eq!(c("/a/b/../../c"), "/c");
        assert_eq!(
            c("/src/tool/../../samples/sample.txt"),
            "/samples/sample.txt"
        );
        assert_eq!(c("/a/b/.."), "/a");
    }

    #[test]
    fn the_root_cannot_be_left_and_relative_paths_keep_leading_parents() {
        assert_eq!(c("/.."), "/");
        assert_eq!(c("/a/../../b"), "/b");
        assert_eq!(c("../a"), "../a");
        assert_eq!(c("a/../../b"), "../b");
        assert_eq!(c("a/.."), ".");
        assert_eq!(c("."), ".");
    }

    #[test]
    fn clean_paths_stay_the_same_and_have_a_file_name() {
        for p in ["/a/b/c.txt", "a/b", "/", "/a"] {
            assert_eq!(c(p), p);
        }
        assert_eq!(clean_path(Path::new("/x/y/..")).file_name().unwrap(), "x");
    }

    #[test]
    fn it_is_idempotent_on_samples() {
        for p in [
            "/a/../b/./c/..",
            "../../x/./y/..",
            "a//b",
            "/a/b/../../../c",
        ] {
            let once = clean_path(Path::new(p));
            assert_eq!(clean_path(&once), once, "{p}");
        }
    }
}
