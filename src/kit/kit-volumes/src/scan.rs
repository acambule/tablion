//! Putting the mount table and the block devices together.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::blocks::{LSBLK_ARGS, parse_lsblk};
use crate::mounts::parse_mountinfo;
use crate::{Block, Kind, Mount, Volume};

/// File systems of shares.
const NETWORK: &[&str] = &[
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "smbfs",
    "davfs",
    "9p",
    "fuse.sshfs",
    "fuse.rclone",
    "fuse.curlftpfs",
    "fuse.davfs2",
];

/// How long what `lsblk` said is trusted when the mount table has not changed.
const BLOCKS_FRESH: Duration = Duration::from_secs(20);

/// The drives from the text of the mount table and the devices `lsblk` knows. The mounted
/// ones come first (`/` at the top, then by mount point), then the plugged-in ones that are
/// not mounted.
pub fn volumes(mountinfo: &str, blocks: &[Block]) -> Vec<Volume> {
    let mut mounts = parse_mountinfo(mountinfo);
    mounts.sort_by(|a, b| {
        (a.point != Path::new("/"), &a.point).cmp(&(b.point != Path::new("/"), &b.point))
    });
    let mut out: Vec<Volume> = Vec::new();
    for mount in &mounts {
        out.push(mounted(mount, blocks));
    }
    // The root is always there, also where the table does not show it (a container).
    if !out.iter().any(|v| v.kind == Kind::Root) {
        out.insert(
            0,
            Volume {
                device: None,
                disk: None,
                point: Some("/".into()),
                label: None,
                fs: String::new(),
                kind: Kind::Root,
                size: None,
            },
        );
    }
    for block in blocks {
        if block.mounted
            || !block.removable
            || out.iter().any(|v| v.device.as_deref() == Some(&block.path))
        {
            continue;
        }
        out.push(Volume {
            device: Some(block.path.clone()),
            disk: block.disk.clone(),
            point: None,
            label: block.label.clone(),
            fs: block.fs.clone().unwrap_or_default(),
            kind: Kind::Removable,
            size: block.size,
        });
    }
    out
}

fn mounted(mount: &Mount, blocks: &[Block]) -> Volume {
    let block = blocks.iter().find(|b| b.path == mount.source);
    let kind = if mount.point == Path::new("/") {
        Kind::Root
    } else if NETWORK.contains(&mount.fs.as_str()) {
        Kind::Network
    } else if block.is_some_and(|b| b.removable)
        || (block.is_none()
            && (mount.point.starts_with("/run/media") || mount.point.starts_with("/media")))
    {
        Kind::Removable
    } else {
        Kind::Fixed
    };
    Volume {
        device: mount
            .source
            .starts_with("/dev/")
            .then(|| mount.source.clone()),
        disk: block.and_then(|b| b.disk.clone()),
        point: Some(mount.point.clone()),
        label: block.and_then(|b| b.label.clone()),
        fs: mount.fs.clone(),
        kind,
        size: block.and_then(|b| b.size),
    }
}

/// Finds the drives again and again, and says when something changed. Keep one and call
/// [`Scanner::scan`] from a background task every few seconds: reading the mount table is
/// cheap, `lsblk` is only started when the table changed or after a while.
#[derive(Default)]
pub struct Scanner {
    table: String,
    blocks: Vec<Block>,
    blocks_at: Option<Instant>,
    last: Option<Vec<Volume>>,
}

impl Scanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// The drives if they differ from the ones the last call returned (the first call always
    /// returns them). `force` asks `lsblk` again.
    pub fn scan(&mut self, force: bool) -> Option<Vec<Volume>> {
        let table = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        let stale = self.blocks_at.is_none_or(|t| t.elapsed() > BLOCKS_FRESH);
        if force || stale || table != self.table {
            self.blocks = read_blocks();
            self.blocks_at = Some(Instant::now());
        }
        self.table = table;
        let now = volumes(&self.table, &self.blocks);
        if self.last.as_ref() == Some(&now) {
            return None;
        }
        self.last = Some(now.clone());
        Some(now)
    }
}

/// Asks `lsblk`. Without it (or if it fails) only the mounted drives are known.
fn read_blocks() -> Vec<Block> {
    Command::new("lsblk")
        .args(LSBLK_ARGS)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_lsblk(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}
