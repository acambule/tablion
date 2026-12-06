//! Mount points, so that a hanging drive only uses up its own workers: every mount point is a
//! lane of the background tasks.

use std::path::{Path, PathBuf};

/// The mount points of the system, longest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mounts {
    points: Vec<PathBuf>,
}

impl Mounts {
    /// Reads the text of `/proc/self/mountinfo`. Lines that do not fit are skipped.
    pub fn parse(text: &str) -> Self {
        let mut points: Vec<PathBuf> = text
            .lines()
            .filter_map(|line| line.split(' ').nth(4))
            .map(|raw| PathBuf::from(unescape(raw)))
            .collect();
        points.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
        points.dedup();
        Self { points }
    }

    /// All mount points, longest first.
    pub fn points(&self) -> &[PathBuf] {
        &self.points
    }

    /// The mount point that holds `path`, judged by the text of the path alone: asking the disk
    /// could hang. A link into another drive is not noticed.
    pub fn of(&self, path: &Path) -> Option<&Path> {
        self.points
            .iter()
            .find(|p| path.starts_with(p))
            .map(PathBuf::as_path)
    }

    /// The name of the lane for `path`.
    pub fn lane(&self, path: &Path) -> String {
        match self.of(path) {
            Some(point) => format!("fs:{}", point.display()),
            None => "fs".to_owned(),
        }
    }
}

/// `\040` is a space in the mount table.
fn unescape(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let octal = (b == b'\\')
            .then(|| bytes.get(i + 1..i + 4))
            .flatten()
            .filter(|d| d.iter().all(|c| (b'0'..=b'7').contains(c)))
            .and_then(|d| {
                let v = d.iter().fold(0u32, |acc, c| acc * 8 + u32::from(c - b'0'));
                u8::try_from(v).ok()
            });
        match octal {
            Some(v) => {
                out.push(v);
                i += 4;
            }
            None => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
30 22 259:3 / /home rw,relatime shared:2 - ext4 /dev/nvme0n1p3 rw
41 30 0:35 / /home/me/My\\040Drive rw - fuseblk /dev/sdb1 rw
broken line
";

    #[test]
    fn the_longest_mount_point_wins() {
        let m = Mounts::parse(TABLE);
        assert_eq!(m.of(Path::new("/etc/hosts")), Some(Path::new("/")));
        assert_eq!(m.of(Path::new("/home/me/x")), Some(Path::new("/home")));
        assert_eq!(
            m.of(Path::new("/home/me/My Drive/a/b")),
            Some(Path::new("/home/me/My Drive"))
        );
        assert_eq!(
            m.of(Path::new("/home/me/My Drive2/a")),
            Some(Path::new("/home"))
        );
    }

    #[test]
    fn unknown_mounts_share_a_lane() {
        let m = Mounts::default();
        assert_eq!(m.lane(Path::new("/x")), "fs");
        let m = Mounts::parse(TABLE);
        assert_eq!(m.lane(Path::new("/home/a")), "fs:/home");
    }

    #[test]
    fn escapes_are_decoded_and_stray_backslashes_stay() {
        assert_eq!(unescape("a\\040b"), "a b");
        assert_eq!(unescape("a\\9b\\"), "a\\9b\\");
    }
}
