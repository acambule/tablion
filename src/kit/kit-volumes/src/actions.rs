//! Mounting and ejecting through `udisksctl`, which asks the desktop for permission itself.

use std::path::PathBuf;
use std::process::Command;

use crate::Volume;

fn run(args: &[&str]) -> Result<String, String> {
    let output = Command::new("udisksctl")
        .args(args)
        .arg("--no-user-interaction")
        .output()
        .map_err(|e| format!("udisksctl: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        let err = String::from_utf8_lossy(&output.stderr);
        let text = err.trim();
        Err(if text.is_empty() {
            format!("udisksctl exited with {}", output.status)
        } else {
            text.to_owned()
        })
    }
}

/// Where `udisksctl mount` says the drive is now: `Mounted /dev/sdb1 at /run/media/me/STICK.`
pub(crate) fn mounted_at(output: &str) -> Option<PathBuf> {
    let (_, rest) = output.split_once(" at ")?;
    let path = rest.trim().trim_end_matches('.');
    let path = path.trim_matches(|c| c == '`' || c == '\'' || c == '"');
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// Mounts a device and returns where it is. Blocks until it is done.
pub fn mount(device: &str) -> Result<PathBuf, String> {
    let out = run(&["mount", "-b", device])?;
    mounted_at(&out).ok_or(out)
}

/// Unmounts a drive: with `udisksctl` if it has a device, else with `umount`.
pub fn unmount(volume: &Volume) -> Result<(), String> {
    if let Some(device) = &volume.device {
        return run(&["unmount", "-b", device]).map(|_| ());
    }
    let Some(point) = &volume.point else {
        return Ok(());
    };
    let output = Command::new("umount")
        .arg(point)
        .output()
        .map_err(|e| format!("umount: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

/// Unmounts and, for a disk that can be unplugged, powers it off so that it is safe to pull.
pub fn eject(volume: &Volume) -> Result<(), String> {
    if volume.is_mounted() {
        unmount(volume)?;
    }
    if let Some(disk) = &volume.disk {
        // Not every disk can be powered off (a partition of the internal disk): that is no error.
        let _ = run(&["power-off", "-b", disk]);
    }
    Ok(())
}
