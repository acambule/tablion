//! The formats in which programs on Linux pass files through the clipboard.
//!
//! * `text/uri-list` (RFC 2483) with `application/x-kde-cutselection` (`1` = cut): KDE and Qt.
//! * `x-special/gnome-copied-files` (`copy` or `cut`, then one URI per line): GNOME and GTK.
//! * `text/plain`: the paths, for programs that only know text.
//!
//! This module is pure: it turns a [`FileList`] into bytes and bytes into a [`FileList`].

use std::path::PathBuf;

use crate::uri::{from_uri, to_uri};

pub const URI_LIST: &str = "text/uri-list";
pub const GNOME_FILES: &str = "x-special/gnome-copied-files";
pub const KDE_CUT: &str = "application/x-kde-cutselection";
pub const PLAIN_TEXT: &str = "text/plain;charset=utf-8";

/// The most bytes read from another program for one format.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// The most entries taken from one clipboard.
pub const MAX_FILES: usize = 100_000;

/// What happens to the files when they are pasted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Copy,
    Cut,
}

/// Files in the clipboard, in the order they were put there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileList {
    pub mode: Mode,
    pub paths: Vec<PathBuf>,
}

/// Every format of a file list, as the bytes to send. A path that is not text is left out of the
/// plain text (it would not survive), and the plain text is left out altogether then.
pub fn payload(list: &FileList) -> Vec<(String, Vec<u8>)> {
    let uris: Vec<String> = list.paths.iter().map(|p| to_uri(p)).collect();
    let cut = list.mode == Mode::Cut;
    let mut out = Vec::with_capacity(4);

    let mut uri_list = String::new();
    for uri in &uris {
        uri_list.push_str(uri);
        uri_list.push_str("\r\n");
    }
    out.push((URI_LIST.to_owned(), uri_list.into_bytes()));

    out.push((KDE_CUT.to_owned(), if cut { b"1" } else { b"0" }.to_vec()));

    let mut gnome = String::from(if cut { "cut" } else { "copy" });
    for uri in &uris {
        gnome.push('\n');
        gnome.push_str(uri);
    }
    out.push((GNOME_FILES.to_owned(), gnome.into_bytes()));

    let texts: Option<Vec<&str>> = list.paths.iter().map(|p| p.to_str()).collect();
    if let Some(texts) = texts {
        out.push((PLAIN_TEXT.to_owned(), texts.join("\n").into_bytes()));
    }
    out
}

/// Whether the formats an offer lists can hold files.
pub fn offers_files(mimes: &[String]) -> bool {
    mimes.iter().any(|m| m == URI_LIST || m == GNOME_FILES)
}

/// Which of the offered formats to ask for.
pub fn wanted(mimes: &[String]) -> Vec<String> {
    [GNOME_FILES, URI_LIST, KDE_CUT]
        .into_iter()
        .filter(|w| mimes.iter().any(|m| m == w))
        .map(str::to_owned)
        .collect()
}

/// Why a clipboard content is not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    TooMany,
}

fn lines(bytes: &[u8]) -> impl Iterator<Item = &str> {
    bytes
        .split(|&b| b == b'\n')
        .filter_map(|l| std::str::from_utf8(l).ok())
        .map(|l| l.trim_end_matches('\r'))
}

fn uris(lines: impl Iterator<Item = impl AsRef<str>>) -> Result<Vec<PathBuf>, ParseError> {
    let mut paths = Vec::new();
    for line in lines {
        let line = line.as_ref();
        // Comments and empty lines are part of the format; a line that is no `file:` URI of
        // this machine is not a file we can paste.
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(path) = from_uri(line) {
            if paths.len() >= MAX_FILES {
                return Err(ParseError::TooMany);
            }
            paths.push(path);
        }
    }
    Ok(paths)
}

/// The files in what another program sent. `None` if there are no files in it (a text, a picture,
/// or only URIs of other machines). GNOME's format is preferred: it says copy or cut itself.
pub fn parse(parts: &[(String, Vec<u8>)]) -> Result<Option<FileList>, ParseError> {
    let find = |mime: &str| {
        parts
            .iter()
            .find(|(m, _)| m == mime)
            .map(|(_, bytes)| bytes.as_slice())
    };
    let list = if let Some(bytes) = find(GNOME_FILES) {
        let mut all = lines(bytes);
        let mode = match all.next().map(str::trim) {
            Some("cut") => Mode::Cut,
            _ => Mode::Copy,
        };
        FileList {
            mode,
            paths: uris(all)?,
        }
    } else if let Some(bytes) = find(URI_LIST) {
        let cut = find(KDE_CUT).is_some_and(|b| b.trim_ascii() == b"1");
        FileList {
            mode: if cut { Mode::Cut } else { Mode::Copy },
            paths: uris(lines(bytes))?,
        }
    } else {
        return Ok(None);
    };
    Ok((!list.paths.is_empty()).then_some(list))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    fn list(mode: Mode, names: &[&[u8]]) -> FileList {
        FileList {
            mode,
            paths: names
                .iter()
                .map(|n| PathBuf::from(OsString::from_vec(n.to_vec())))
                .collect(),
        }
    }

    fn named(parts: Vec<(String, Vec<u8>)>, keep: &[&str]) -> Vec<(String, Vec<u8>)> {
        parts
            .into_iter()
            .filter(|(m, _)| keep.contains(&m.as_str()))
            .collect()
    }

    #[test]
    fn what_we_offer_is_what_we_read_back_in_every_format() {
        let sent = list(Mode::Cut, &[b"/a b.txt", b"/new\nline", b"/not-utf8-\xff"]);
        let all = payload(&sent);
        assert_eq!(parse(&all), Ok(Some(sent.clone())));
        // KDE's way alone, and GNOME's way alone.
        assert_eq!(
            parse(&named(all.clone(), &[URI_LIST, KDE_CUT])),
            Ok(Some(sent.clone()))
        );
        assert_eq!(parse(&named(all, &[GNOME_FILES])), Ok(Some(sent)));
        let copied = list(Mode::Copy, &[b"/x"]);
        let all = payload(&copied);
        assert_eq!(
            parse(&named(all.clone(), &[URI_LIST, KDE_CUT])),
            Ok(Some(copied.clone()))
        );
        assert_eq!(parse(&all), Ok(Some(copied)));
    }

    #[test]
    fn the_formats_look_like_those_of_dolphin_and_nautilus() {
        let all = payload(&list(Mode::Cut, &[b"/a b", b"/c"]));
        let get = |m: &str| {
            String::from_utf8(
                all.iter()
                    .find(|(k, _)| k == m)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default(),
            )
            .unwrap_or_default()
        };
        assert_eq!(get(URI_LIST), "file:///a%20b\r\nfile:///c\r\n");
        assert_eq!(get(KDE_CUT), "1");
        assert_eq!(get(GNOME_FILES), "cut\nfile:///a%20b\nfile:///c");
        assert_eq!(get(PLAIN_TEXT), "/a b\n/c");
    }

    #[test]
    fn a_name_that_is_not_text_is_left_out_of_the_plain_text() {
        let all = payload(&list(Mode::Copy, &[b"/ok", b"/bad-\xff"]));
        assert!(all.iter().all(|(m, _)| m != PLAIN_TEXT));
        assert!(all.iter().any(|(m, _)| m == URI_LIST));
    }

    #[test]
    fn comments_blank_lines_and_foreign_uris_are_skipped() {
        let text =
            b"# a comment\r\n\r\nfile:///a\r\nhttps://example.org/x\r\nfile://other/b\r\nfile:///c"
                .to_vec();
        let got = parse(&[(URI_LIST.to_owned(), text)]);
        assert_eq!(got, Ok(Some(list(Mode::Copy, &[b"/a", b"/c"]))));
    }

    #[test]
    fn something_that_holds_no_file_is_no_file_list() {
        assert_eq!(parse(&[]), Ok(None));
        assert_eq!(
            parse(&[(PLAIN_TEXT.to_owned(), b"hello".to_vec())]),
            Ok(None)
        );
        assert_eq!(
            parse(&[(URI_LIST.to_owned(), b"https://example.org/x\r\n".to_vec())]),
            Ok(None)
        );
        assert_eq!(
            parse(&[(GNOME_FILES.to_owned(), b"copy".to_vec())]),
            Ok(None)
        );
    }

    #[test]
    fn an_endless_list_is_refused() {
        let mut text = String::new();
        for i in 0..=MAX_FILES {
            text.push_str(&format!("file:///f{i}\n"));
        }
        assert_eq!(
            parse(&[(URI_LIST.to_owned(), text.into_bytes())]),
            Err(ParseError::TooMany)
        );
    }

    #[test]
    fn only_the_wanted_formats_are_asked_for() {
        let offered: Vec<String> = ["text/html", URI_LIST, KDE_CUT, "image/png"]
            .map(str::to_owned)
            .into();
        assert_eq!(
            wanted(&offered),
            vec![URI_LIST.to_owned(), KDE_CUT.to_owned()]
        );
        assert!(offers_files(&offered));
        assert!(!offers_files(&["text/plain".to_owned()]));
    }
}
