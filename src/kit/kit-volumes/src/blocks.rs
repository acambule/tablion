//! The block devices as `lsblk` lists them.

use serde_json::Value;

/// A device with a file system on it (or a disk that may have one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub path: String,
    /// The disk this is a partition of.
    pub disk: Option<String>,
    pub label: Option<String>,
    pub fs: Option<String>,
    pub mounted: bool,
    pub removable: bool,
    pub size: Option<u64>,
}

/// The arguments for `lsblk` that [`parse_lsblk`] reads.
pub const LSBLK_ARGS: &[&str] = &[
    "-J",
    "-b",
    "-o",
    "PATH,PKNAME,LABEL,FSTYPE,MOUNTPOINTS,RM,HOTPLUG,SIZE,TYPE",
];

/// File systems that hold no files of the user.
const NOT_FILES: &[&str] = &[
    "swap",
    "LVM2_member",
    "crypto_LUKS",
    "linux_raid_member",
    "zfs_member",
    "bcache",
    "ceph_bluestore",
];

/// Reads the JSON of `lsblk`. Devices without a file system are left out, and so are the
/// ones that hold none of the user's files (swap, volume members, loop devices).
/// Anything that does not fit gives an empty list.
pub fn parse_lsblk(json: &str) -> Vec<Block> {
    let Ok(root) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(list) = root.get("blockdevices").and_then(Value::as_array) {
        for device in list {
            collect(device, &mut out);
        }
    }
    out
}

fn collect(device: &Value, out: &mut Vec<Block>) {
    let text = |key: &str| {
        device
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    if let (Some(path), kind) = (text("path"), text("type")) {
        let fs = text("fstype");
        let usable = fs.as_deref().is_some_and(|f| !NOT_FILES.contains(&f))
            && kind.as_deref() != Some("loop");
        if usable {
            let mounted = device
                .get("mountpoints")
                .and_then(Value::as_array)
                .map(|l| l.iter().any(|m| m.as_str().is_some_and(|s| !s.is_empty())))
                .or_else(|| device.get("mountpoint").map(|m| m.as_str().is_some()))
                .unwrap_or(false);
            let disk = text("pkname")
                .map(|n| format!("/dev/{n}"))
                .or_else(|| (kind.as_deref() == Some("disk")).then(|| path.clone()));
            out.push(Block {
                path,
                disk,
                label: text("label"),
                fs,
                mounted,
                removable: flag(device.get("rm")) || flag(device.get("hotplug")),
                size: number(device.get("size")),
            });
        }
    }
    if let Some(children) = device.get("children").and_then(Value::as_array) {
        for child in children {
            collect(child, out);
        }
    }
}

/// Old versions of `lsblk` write `"1"` and `"0"`, new ones `true` and `false`.
fn flag(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => s == "1" || s == "true",
        Some(Value::Number(n)) => n.as_u64() == Some(1),
        _ => false,
    }
}

fn number(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}
