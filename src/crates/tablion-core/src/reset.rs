//! Back to the factory state: the files Tablion keeps are put aside, not deleted. They get the
//! ending `.before-reset` (an older copy of that name is replaced), so that nothing the user
//! built is lost to one wrong click.

use std::path::{Path, PathBuf};

/// The ending of a file that was put aside.
pub const ASIDE: &str = "before-reset";

fn aside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ASIDE);
    PathBuf::from(name)
}

/// Puts each of the files aside; a file that is not there is skipped. Stops at the first one
/// that cannot be moved (the ones before it stay aside) and names it with the reason. Returns
/// how many were moved. Reads and writes the disk: call it on a task.
pub fn put_aside(files: &[PathBuf]) -> Result<usize, String> {
    let mut moved = 0;
    for file in files {
        match std::fs::symlink_metadata(file) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{}: {e}", file.display())),
        }
        std::fs::rename(file, aside(file)).map_err(|e| format!("{}: {e}", file.display()))?;
        moved += 1;
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_moved_aside_and_an_older_copy_is_replaced() {
        let dir = std::env::temp_dir().join(format!("tablion-reset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, gone) = (
            dir.join("a.json"),
            dir.join("b.json"),
            dir.join("gone.json"),
        );
        std::fs::write(&a, "new a").unwrap();
        std::fs::write(&b, "b").unwrap();
        std::fs::write(aside(&a), "old a").unwrap();
        assert_eq!(put_aside(&[a.clone(), gone, b.clone()]), Ok(2));
        assert!(!a.exists() && !b.exists());
        assert_eq!(std::fs::read_to_string(aside(&a)).unwrap(), "new a");
        assert_eq!(std::fs::read_to_string(aside(&b)).unwrap(), "b");
        // Nothing there any more: nothing to do, no error.
        assert_eq!(put_aside(&[a, b]), Ok(0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
