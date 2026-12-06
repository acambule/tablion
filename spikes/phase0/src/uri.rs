//! `file://` URIs over raw bytes, so that names that are not UTF-8 survive.

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

pub fn to_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// Decodes one line of a URI list. The path is returned as written: never canonicalized.
pub fn from_uri(line: &str) -> Option<PathBuf> {
    let rest = line.strip_prefix("file://")?;
    let rest = &rest[rest.find('/')?..];
    let mut bytes = Vec::new();
    let mut input = rest.bytes();
    while let Some(byte) = input.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let hex = [input.next()?, input.next()?];
        let text = std::str::from_utf8(&hex).ok()?;
        bytes.push(u8::from_str_radix(text, 16).ok()?);
    }
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_names_survive_the_round_trip() {
        for raw in [&b"/a b/%41#?.txt"[..], b"/line\nbreak ", b"/not-utf8-\xff"] {
            let path = PathBuf::from(OsString::from_vec(raw.to_vec()));
            assert_eq!(from_uri(&to_uri(&path)), Some(path));
        }
    }

    #[test]
    fn only_file_uris_are_paths() {
        assert_eq!(from_uri("https://example.org/a"), None);
        assert_eq!(from_uri("file://host/a"), Some(PathBuf::from("/a")));
        assert_eq!(from_uri("file:///a%4"), None);
    }
}
