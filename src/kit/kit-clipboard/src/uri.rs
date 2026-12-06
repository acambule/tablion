//! `file://` URIs over raw bytes, so that names that are not UTF-8 survive.

use std::ffi::OsString;
use std::fmt::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// The URI of a path.
pub fn to_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            // Writing to a string cannot fail.
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// The path of one line of a URI list. It is returned as written: never canonicalized, never
/// resolved (rule R7). Anything that is not a `file:` URI of this machine gives `None`.
pub fn from_uri(line: &str) -> Option<PathBuf> {
    let rest = line.strip_prefix("file://")?;
    let slash = rest.find('/')?;
    let (host, rest) = rest.split_at(slash);
    if !host.is_empty() && host != "localhost" {
        return None;
    }
    let mut bytes = Vec::with_capacity(rest.len());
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
    if bytes.contains(&0) {
        return None;
    }
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_names_survive_the_round_trip() {
        for raw in [
            &b"/a b/%41#?.txt"[..],
            b"/line\nbreak ",
            b"/not-utf8-\xff",
            "/Übung/日本語.txt".as_bytes(),
        ] {
            let path = PathBuf::from(OsString::from_vec(raw.to_vec()));
            assert_eq!(from_uri(&to_uri(&path)), Some(path));
        }
    }

    #[test]
    fn only_file_uris_of_this_machine_are_paths() {
        assert_eq!(from_uri("https://example.org/a"), None);
        assert_eq!(from_uri("file:///a"), Some(PathBuf::from("/a")));
        assert_eq!(from_uri("file://localhost/a"), Some(PathBuf::from("/a")));
        assert_eq!(from_uri("file://other-host/a"), None);
        assert_eq!(from_uri("file:///a%4"), None);
        assert_eq!(from_uri("file:///a%00b"), None);
        assert_eq!(from_uri("file://"), None);
    }
}
