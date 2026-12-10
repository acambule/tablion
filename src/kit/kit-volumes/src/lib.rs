//! The drives of the machine and what can be done with them.
//!
//! [`Scanner`] finds them (mount table and `lsblk`), [`mount`], [`unmount`] and [`eject`] act
//! on them through `udisksctl`. The parsing is separate from the reading, so that it can be
//! tested with text.

mod actions;
mod blocks;
mod mounts;
mod scan;

pub use actions::{eject, mount, unmount};
pub use blocks::{Block, parse_lsblk};
pub use mounts::{Mount, parse_mountinfo};
pub use scan::{Scanner, volumes};

use std::path::PathBuf;

/// What sort of drive it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `/`.
    Root,
    /// A disk of the machine.
    Fixed,
    /// A stick, a card, an external disk.
    Removable,
    /// A network share (NFS, SMB, SSHFS …).
    Network,
}

/// One drive, mounted or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// The device node (`/dev/sdb1`), if there is one (shares have none).
    pub device: Option<String>,
    /// The disk it is on (`/dev/sdb`), for powering it off.
    pub disk: Option<String>,
    /// Where it is mounted; `None` if it is not.
    pub point: Option<PathBuf>,
    pub label: Option<String>,
    /// File system type.
    pub fs: String,
    pub kind: Kind,
    pub size: Option<u64>,
}

impl Volume {
    pub fn is_mounted(&self) -> bool {
        self.point.is_some()
    }

    /// A name to show: the label, else the last part of the mount point, else the device.
    /// Empty for the root, which the application names itself.
    pub fn name(&self) -> String {
        if self.kind == Kind::Root {
            return String::new();
        }
        self.label
            .clone()
            .filter(|l| !l.is_empty())
            .or_else(|| {
                self.point
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .or_else(|| {
                self.device
                    .as_ref()
                    .and_then(|d| d.rsplit('/').next())
                    .map(str::to_owned)
            })
            .unwrap_or_default()
    }

    /// Whether the user may unmount it: not the root, not a mount of the system.
    pub fn can_unmount(&self) -> bool {
        self.is_mounted() && self.kind != Kind::Root
    }
}

#[cfg(test)]
mod tests;
