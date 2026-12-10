//! What goes over the socket: `KIT1`, the number of paths, then each path as length and bytes.
//! The answer is one byte. A path is bytes, not always text.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

const MAGIC: &[u8; 4] = b"KIT1";
const MAX_PATHS: u32 = 4096;
const MAX_LEN: u32 = 4096;

pub fn write_request(out: &mut impl Write, paths: &[PathBuf]) -> io::Result<()> {
    let count = u32::try_from(paths.len())
        .ok()
        .filter(|c| *c <= MAX_PATHS)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "too many paths"))?;
    let mut buf = Vec::new();
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&count.to_le_bytes());
    for path in paths {
        let bytes = path.as_os_str().as_bytes();
        let len = u32::try_from(bytes.len())
            .ok()
            .filter(|l| *l <= MAX_LEN)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path too long"))?;
        buf.extend_from_slice(&len.to_le_bytes());
        buf.extend_from_slice(bytes);
    }
    out.write_all(&buf)?;
    out.flush()
}

fn word(input: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    input.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

pub fn read_request(input: &mut impl Read) -> io::Result<Vec<PathBuf>> {
    let bad = |what| io::Error::new(io::ErrorKind::InvalidData, what);
    let mut magic = [0u8; 4];
    input.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(bad("not a request"));
    }
    let count = word(input)?;
    if count > MAX_PATHS {
        return Err(bad("too many paths"));
    }
    let mut paths = Vec::new();
    for _ in 0..count {
        let len = word(input)?;
        if len > MAX_LEN {
            return Err(bad("path too long"));
        }
        let mut bytes = vec![0u8; len as usize];
        input.read_exact(&mut bytes)?;
        paths.push(PathBuf::from(OsString::from_vec(bytes)));
    }
    Ok(paths)
}

pub fn write_ack(out: &mut impl Write) -> io::Result<()> {
    out.write_all(&[1])
}

pub fn read_ack(input: &mut impl Read) -> io::Result<()> {
    let mut b = [0u8; 1];
    input.read_exact(&mut b)?;
    if b[0] == 1 {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidData, "not accepted"))
    }
}
