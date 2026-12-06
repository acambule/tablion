//! Extracting files that were dragged out of an archive in Ark. Ark does not offer the files:
//! it offers the name of its D-Bus service and the path of an object, and the target asks the
//! object to extract into a folder.

use std::process::{Command, Stdio};

use crate::Error;

/// The interface and method of Ark's drag extraction.
const INTERFACE: &str = "org.kde.ark.DndExtract";
const METHOD: &str = "extractSelectedFilesTo";

/// How long Ark may take to extract (seconds).
const TIMEOUT: &str = "3600";

/// Asks Ark to extract the dragged files into `destination`, and waits until it is done. Runs
/// `busctl`; call it from a task, not from the window thread.
pub fn extract(service: &str, path: &str, destination: &std::path::Path) -> Result<(), Error> {
    // The names come from another program: they are only passed as arguments, never read as
    // options.
    if service.starts_with('-') || path.starts_with('-') {
        return Err(Error::Io("bad name".into()));
    }
    let output = Command::new("busctl")
        .args(["--user", "--timeout", TIMEOUT, "call", service, path])
        .args([INTERFACE, METHOD, "s"])
        .arg(destination)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::Io(format!("busctl: {e}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::Io(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}
