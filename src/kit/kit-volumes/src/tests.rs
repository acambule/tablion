use std::path::{Path, PathBuf};

use crate::actions::mounted_at;
use crate::*;

const TABLE: &str = "\
22 1 259:2 / / rw,relatime shared:1 - btrfs /dev/nvme0n1p2 rw
23 22 0:21 / /proc rw - proc proc rw
24 22 0:5 / /run rw - tmpfs tmpfs rw
30 22 259:3 / /boot rw - ext4 /dev/nvme0n1p3 rw
31 22 259:4 / /mnt/Workspace rw - ext4 /dev/nvme0n1p4 rw
41 22 8:17 / /run/media/me/My\\040Stick rw - vfat /dev/sdb1 rw
42 22 0:50 / /run/media/me/share rw - cifs //nas/share rw
43 22 0:60 / /run/user/1000/doc rw - fuse.portal portal rw
44 22 0:61 / /mnt rw - tmpfs tmpfs rw
broken line
";

const LSBLK: &str = r#"{
  "blockdevices": [
    { "path": "/dev/sda", "pkname": null, "label": null, "fstype": null, "mountpoints": [null],
      "rm": false, "hotplug": false, "size": 1000, "type": "disk",
      "children": [
        { "path": "/dev/sda1", "pkname": "sda", "label": "Data", "fstype": "ntfs", "mountpoints": [null],
          "rm": false, "hotplug": false, "size": 900, "type": "part" },
        { "path": "/dev/sda2", "pkname": "sda", "label": null, "fstype": "swap", "mountpoints": ["[SWAP]"],
          "rm": false, "hotplug": false, "size": 100, "type": "part" } ] },
    { "path": "/dev/sdb", "pkname": null, "label": null, "fstype": null, "mountpoints": [null],
      "rm": true, "hotplug": true, "size": "8000", "type": "disk",
      "children": [
        { "path": "/dev/sdb1", "pkname": "sdb", "label": "My Stick", "fstype": "vfat", "mountpoints": ["/run/media/me/My Stick"],
          "rm": true, "hotplug": true, "size": "8000", "type": "part" } ] },
    { "path": "/dev/sdc", "pkname": null, "label": null, "fstype": null, "mountpoints": [null],
      "rm": "1", "hotplug": "1", "size": 4000, "type": "disk",
      "children": [
        { "path": "/dev/sdc1", "pkname": "sdc", "label": "CARD", "fstype": "exfat", "mountpoints": [null],
          "rm": "1", "hotplug": "1", "size": 4000, "type": "part" } ] },
    { "path": "/dev/loop0", "fstype": "squashfs", "mountpoints": ["/snap/x"], "rm": false, "type": "loop" }
  ] }"#;

#[test]
fn only_real_drives_are_taken_from_the_mount_table() {
    let mounts = parse_mountinfo(TABLE);
    let points: Vec<&Path> = mounts.iter().map(|m| m.point.as_path()).collect();
    assert_eq!(
        points,
        [
            Path::new("/"),
            Path::new("/mnt/Workspace"),
            Path::new("/run/media/me/My Stick"),
            Path::new("/run/media/me/share"),
        ]
    );
}

#[test]
fn a_mount_point_that_appears_twice_counts_once() {
    let text = "1 0 1:1 / /mnt/a rw - ext4 /dev/a rw\n2 1 1:2 / /mnt/a rw - xfs /dev/b rw\n";
    let mounts = parse_mountinfo(text);
    assert_eq!(mounts.len(), 1);
    assert_eq!(mounts[0].fs, "xfs");
}

#[test]
fn block_devices_without_files_are_left_out() {
    let blocks = parse_lsblk(LSBLK);
    let paths: Vec<&str> = blocks.iter().map(|b| b.path.as_str()).collect();
    assert_eq!(paths, ["/dev/sda1", "/dev/sdb1", "/dev/sdc1"]);
    let card = &blocks[2];
    assert!(card.removable && !card.mounted);
    assert_eq!(card.disk.as_deref(), Some("/dev/sdc"));
    assert_eq!(blocks[1].size, Some(8000));
    assert!(blocks[1].mounted);
    assert!(parse_lsblk("not json").is_empty());
}

#[test]
fn drives_are_sorted_classified_and_named() {
    let all = volumes(TABLE, &parse_lsblk(LSBLK));
    let names: Vec<String> = all.iter().map(Volume::name).collect();
    assert_eq!(names, ["", "Workspace", "My Stick", "share", "CARD"]);
    let kinds: Vec<Kind> = all.iter().map(|v| v.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Root,
            Kind::Fixed,
            Kind::Removable,
            Kind::Network,
            Kind::Removable
        ]
    );
    // The stick is known by lsblk: label and disk come from there.
    assert_eq!(all[2].label.as_deref(), Some("My Stick"));
    assert_eq!(all[2].disk.as_deref(), Some("/dev/sdb"));
    // The plugged-in card is not mounted; the fixed ntfs partition is not offered.
    assert!(!all[4].is_mounted());
    assert_eq!(all[4].device.as_deref(), Some("/dev/sdc1"));
    assert!(all.iter().all(|v| v.device.as_deref() != Some("/dev/sda1")));
    assert!(!all[0].can_unmount() && all[3].can_unmount());
}

#[test]
fn the_root_is_there_without_a_mount_table() {
    let all = volumes("", &[]);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].point.as_deref(), Some(Path::new("/")));
}

#[test]
fn without_lsblk_a_mount_below_run_media_counts_as_removable() {
    let all = volumes(TABLE, &[]);
    assert_eq!(all[2].kind, Kind::Removable);
    assert_eq!(all[1].kind, Kind::Fixed);
}

#[test]
fn the_place_of_a_new_mount_is_read_from_the_answer() {
    assert_eq!(
        mounted_at("Mounted /dev/sdb1 at /run/media/me/STICK."),
        Some(PathBuf::from("/run/media/me/STICK"))
    );
    assert_eq!(mounted_at("nonsense"), None);
}
