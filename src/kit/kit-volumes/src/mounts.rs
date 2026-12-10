//! The mount table (`/proc/self/mountinfo`).

use std::path::PathBuf;

/// One line of the mount table that is of interest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub point: PathBuf,
    pub fs: String,
    pub source: String,
}

/// File systems that are not drives.
const PSEUDO: &[&str] = &[
    "proc",
    "sysfs",
    "tmpfs",
    "devtmpfs",
    "devpts",
    "cgroup",
    "cgroup2",
    "overlay",
    "squashfs",
    "autofs",
    "bpf",
    "tracefs",
    "debugfs",
    "securityfs",
    "pstore",
    "mqueue",
    "hugetlbfs",
    "configfs",
    "fusectl",
    "efivarfs",
    "binfmt_misc",
    "rpc_pipefs",
    "nsfs",
    "ramfs",
    "fuse.portal",
    "fuse.gvfsd-fuse",
    "fuse.gvfs-fuse-daemon",
];

/// The folders where drives are mounted besides `/`.
const BASES: &[&str] = &["/mnt", "/media", "/run/media"];

/// The drives in the text of the mount table: `/`, and what is mounted below `/mnt`, `/media`
/// and `/run/media`, without the pseudo file systems. Lines that do not fit are skipped. A
/// mount point that appears twice counts once (the later line is the one in effect).
pub fn parse_mountinfo(text: &str) -> Vec<Mount> {
    let mut out: Vec<Mount> = Vec::new();
    for line in text.lines() {
        let Some((before, after)) = line.split_once(" - ") else {
            continue;
        };
        let Some(point) = before.split(' ').nth(4) else {
            continue;
        };
        let mut rest = after.split(' ');
        let (Some(fs), Some(source)) = (rest.next(), rest.next()) else {
            continue;
        };
        let point = PathBuf::from(unescape(point));
        let wanted = point == std::path::Path::new("/")
            || BASES
                .iter()
                .any(|b| point.starts_with(b) && point != std::path::Path::new(b));
        if !wanted || PSEUDO.contains(&fs) {
            continue;
        }
        let mount = Mount {
            point,
            fs: fs.to_owned(),
            source: unescape(source),
        };
        match out.iter_mut().find(|m| m.point == mount.point) {
            Some(old) => *old = mount,
            None => out.push(mount),
        }
    }
    out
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
