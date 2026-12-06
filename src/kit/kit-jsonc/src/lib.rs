//! JSON with comments (`//`, `/* */`) and trailing commas.
//!
//! [`to_json`] turns this into valid JSON by replacing comments and superfluous commas with
//! spaces. Line breaks stay and everything else keeps its position, so that error messages
//! from `serde_json` point to the correct line and column of the original file.

use std::ops::Range;

/// Converts JSON with comments into valid JSON of the same length (in bytes).
pub fn to_json(text: &str) -> String {
    // All characters of the JSON syntax are ASCII. We therefore work on bytes and replace
    // comments byte by byte with spaces; multi-byte characters in comments then occupy
    // as many spaces, and all positions stay the same.
    let mut out: Vec<u8> = text.bytes().collect();
    let n = out.len();
    let blank = |b: u8| if b == b'\n' || b == b'\r' { b } else { b' ' };
    let mut i = 0;
    // Position of the last comma that has not yet been followed by a value (for trailing commas).
    let mut pending_comma: Option<usize> = None;
    while i < n {
        match out[i] {
            b'"' => {
                // String up to the closing quote; skip escape sequences.
                pending_comma = None;
                i += 1;
                while i < n {
                    match out[i] {
                        b'\\' => i += 2,
                        b'"' => break,
                        _ => i += 1,
                    }
                }
                i += 1;
            }
            b'/' if i + 1 < n && out[i + 1] == b'/' => {
                while i < n && out[i] != b'\n' {
                    out[i] = blank(out[i]);
                    i += 1;
                }
            }
            b'/' if i + 1 < n && out[i + 1] == b'*' => {
                let mut j = i + 2;
                while j + 1 < n && !(out[j] == b'*' && out[j + 1] == b'/') {
                    j += 1;
                }
                let end = (j + 2).min(n);
                for byte in &mut out[i..end] {
                    *byte = blank(*byte);
                }
                i = end;
            }
            b',' => {
                pending_comma = Some(i);
                i += 1;
            }
            b'}' | b']' => {
                // remove a comma directly before the closing bracket (trailing comma)
                if let Some(p) = pending_comma.take() {
                    out[p] = b' ';
                }
                i += 1;
            }
            b if b.is_ascii_whitespace() => i += 1,
            _ => {
                pending_comma = None;
                i += 1;
            }
        }
    }
    // Only whole comments (between ASCII boundaries) and ASCII commas were replaced: valid UTF-8.
    String::from_utf8(out).expect("only whole comments and ASCII characters were replaced")
}

/// Replaces only the comments with whitespace (line breaks stay) and leaves everything else,
/// including commas, in place. All positions stay the same.
pub fn strip_comments(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = b.to_vec();
    let n = b.len();
    let blank = |c: u8| if c == b'\n' || c == b'\r' { c } else { b' ' };
    let mut i = 0;
    while i < n {
        match b[i] {
            b'"' => {
                i += 1;
                while i < n && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < n && b[i] != b'\n' {
                    out[i] = blank(b[i]);
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                let mut j = i + 2;
                while j + 1 < n && !(b[j] == b'*' && b[j + 1] == b'/') {
                    j += 1;
                }
                let end = (j + 2).min(n);
                for k in i..end {
                    out[k] = blank(b[k]);
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| to_json(text))
}

/// Deletes the parts at the positions `spans` (elements of an array, entries of an object) together
/// with the comma after them. If a part is alone on its line (with a line comment after it),
/// the whole line disappears. If an element is alone on its line (with a comma and a line
/// comment after it), the whole line disappears.
pub fn remove_spans(text: &str, spans: &[Range<usize>]) -> String {
    let mut spans = spans.to_vec();
    spans.sort_by_key(|r| r.start);
    let mut out = text.to_owned();
    for span in spans.into_iter().rev() {
        let bytes = out.as_bytes();
        // Only whitespace before it, up to the start of the line?
        let line_start = out[..span.start].rfind('\n').map_or(0, |i| i + 1);
        let alone_before = out[line_start..span.start].trim().is_empty();
        // After it: a comma, whitespace and at most one line comment?
        let mut end = span.end;
        while end < bytes.len() && (bytes[end] == b' ' || bytes[end] == b'\t') {
            end += 1;
        }
        let had_comma = bytes.get(end) == Some(&b',');
        if had_comma {
            end += 1;
        }
        let mut after = end;
        while after < bytes.len() && (bytes[after] == b' ' || bytes[after] == b'\t') {
            after += 1;
        }
        let line_end = out[after..].find('\n').map_or(out.len(), |i| after + i);
        let rest = out[after..line_end].trim();
        let alone_after = rest.is_empty() || (rest.starts_with("//") && !rest.contains("*/"));
        if alone_before && alone_after {
            // the whole line including its line break
            let cut_end = (line_end + 1).min(out.len());
            out.replace_range(line_start..cut_end, "");
        } else {
            // only the element, a comma after it and the whitespace up to the next one
            let mut cut_end = end;
            while cut_end < out.len() && matches!(out.as_bytes()[cut_end], b' ' | b'\t') {
                cut_end += 1;
            }
            out.replace_range(span.start..cut_end, "");
        }
    }
    out
}

/// Appends `item` to the end of a container (`[…]` or `{…}`) that starts at `open` and ends at
/// `close`; `last_end` is the end of the last part, if there is one. If the comma is missing
/// there, it is added. The new part gets its own line with the indentation `indent` and a comma
/// after it (trailing commas are allowed); if the closing bracket is on the same line,
/// everything stays on one line. Comments stay where they are.
pub fn append_item(
    text: &str,
    open: usize,
    close: usize,
    last_end: Option<usize>,
    item: &str,
    indent: &str,
) -> String {
    let mut out = text.to_owned();
    match last_end {
        None => {
            // empty container: before the closing bracket, on its own line
            let line_start = text[..close].rfind('\n').map_or(0, |i| i + 1);
            if text[line_start..close].trim().is_empty() && line_start > open {
                out.insert_str(line_start, &format!("{indent}{item},\n"));
            } else {
                out.insert_str(close, &format!("\n{indent}{item},\n"));
            }
        }
        Some(last_end) => {
            // make sure there is a comma after the last part
            let clean = strip_comments(text);
            let bytes = clean.as_bytes();
            let mut after = last_end;
            while after < close && bytes[after].is_ascii_whitespace() {
                after += 1;
            }
            let has_comma = bytes.get(after) == Some(&b',');
            let mut insert_at = if has_comma {
                after + 1
            } else {
                out.insert(last_end, ',');
                last_end + 1
            };
            // If the last part got a comma, all later positions are shifted by one.
            let close = close + usize::from(!has_comma);
            let line_end = out[insert_at..]
                .find('\n')
                .map_or(out.len(), |i| insert_at + i);
            if line_end > close {
                out.insert_str(insert_at, &format!(" {item},"));
            } else {
                insert_at = line_end;
                out.insert_str(insert_at, &format!("\n{indent}{item},"));
            }
        }
    }
    out
}

/// An entry of a JSON object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub key: String,
    /// The entry from the key to the end of the value.
    pub span: std::ops::Range<usize>,
    /// Only the value.
    pub value: std::ops::Range<usize>,
}

/// Where the parts of a JSON object are located in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectSpans {
    pub open: usize,
    pub close: usize,
    pub members: Vec<Member>,
}

/// Finds the top-level object and the positions of its entries.
pub fn object_spans(text: &str) -> Result<ObjectSpans, String> {
    let clean = strip_comments(text);
    let b = clean.as_bytes();
    let n = b.len();
    let mut i = 0;
    while i < n && b[i].is_ascii_whitespace() {
        i += 1;
    }
    if b.get(i) != Some(&b'{') {
        return Err("expected a JSON object (curly braces)".to_owned());
    }
    let open = i;
    i += 1;
    let mut members = Vec::new();
    loop {
        while i < n && (b[i].is_ascii_whitespace() || b[i] == b',') {
            i += 1;
        }
        match b.get(i) {
            None => return Err("the object is not closed".to_owned()),
            Some(b'}') => {
                return Ok(ObjectSpans {
                    open,
                    close: i,
                    members,
                });
            }
            Some(b'"') => {}
            Some(_) => return Err(format!("a key is expected at position {i}")),
        }
        let key_start = i;
        i += 1;
        while i < n && b[i] != b'"' {
            if b[i] == b'\\' {
                i += 1;
            }
            i += 1;
        }
        let key_end = i + 1;
        let key = unescape_key(&clean[key_start + 1..key_end.saturating_sub(1).max(key_start + 1)]);
        i = key_end;
        while i < n && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) != Some(&b':') {
            return Err(format!("the colon is missing after the key \"{key}\""));
        }
        i += 1;
        while i < n && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let (start, end, next) = scan_value(b, i)?;
        members.push(Member {
            key,
            span: key_start..end,
            value: start..end,
        });
        i = next;
    }
}

/// Sets the value at the path (`["editor.tabSize"]` or `["[<language-id>]", "editor.tabSize"]`),
/// replacing an existing one or creating the entry (and its object) at the end. `value` is JSON text.
pub fn set_member(text: &str, path: &[&str], value: &str) -> Result<String, String> {
    let (first, rest) = path.split_first().ok_or("empty path")?;
    let obj = object_spans(text)?;
    let existing = obj.members.iter().find(|m| m.key == *first);
    let indent = member_indent(text, &obj);
    if rest.is_empty() {
        return Ok(match existing {
            Some(m) => replace_range(text, m.value.clone(), value),
            None => append_item(
                text,
                obj.open,
                obj.close,
                obj.members.last().map(|m| m.span.end),
                &format!("{}: {value}", json_string(first)),
                &indent,
            ),
        });
    }
    match existing {
        Some(m) => {
            let inner = &text[m.value.clone()];
            let new_inner = set_member(inner, rest, value)
                .map_err(|e| format!("\"{first}\" is not an object: {e}"))?;
            Ok(replace_range(text, m.value.clone(), &new_inner))
        }
        None => {
            let nested = nested_object(rest, value);
            Ok(append_item(
                text,
                obj.open,
                obj.close,
                obj.members.last().map(|m| m.span.end),
                &format!("{}: {nested}", json_string(first)),
                &indent,
            ))
        }
    }
}

/// Removes the entry at the path. If that leaves an object without entries (e.g. `"[<language-id>]": {}`),
/// that disappears too. If the entry does not exist, the text stays unchanged.
pub fn remove_member(text: &str, path: &[&str]) -> Result<String, String> {
    let (first, rest) = path.split_first().ok_or("empty path")?;
    let obj = object_spans(text)?;
    let Some(m) = obj.members.iter().find(|m| m.key == *first) else {
        return Ok(text.to_owned());
    };
    if rest.is_empty() {
        return Ok(remove_spans(text, std::slice::from_ref(&m.span)));
    }
    let inner = &text[m.value.clone()];
    let Ok(inner_obj) = object_spans(inner) else {
        return Ok(text.to_owned());
    };
    let new_inner = remove_member(inner, rest)?;
    let still = object_spans(&new_inner).map_or(0, |o| o.members.len());
    if !inner_obj.members.is_empty() && still == 0 {
        // the object has become empty: remove it together with its key
        return Ok(remove_spans(text, std::slice::from_ref(&m.span)));
    }
    Ok(replace_range(text, m.value.clone(), &new_inner))
}

fn nested_object(path: &[&str], value: &str) -> String {
    match path.split_first() {
        None => value.to_owned(),
        Some((k, rest)) => format!("{{ {}: {} }}", json_string(k), nested_object(rest, value)),
    }
}

/// Text as a JSON string in quotes.
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The key without quotes, with the common escape sequences resolved.
fn unescape_key(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn replace_range(text: &str, range: std::ops::Range<usize>, with: &str) -> String {
    let mut out = text.to_owned();
    out.replace_range(range, with);
    out
}

/// Indentation of the entries of an object: that of the line of the last entry, otherwise two spaces
/// more than the line of the opening bracket.
fn member_indent(text: &str, obj: &ObjectSpans) -> String {
    let indent_of = |pos: usize| {
        let line_start = text[..pos].rfind('\n').map_or(0, |i| i + 1);
        text[line_start..pos]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect::<String>()
    };
    match obj.members.last() {
        Some(m)
            if text[..m.span.start]
                .rfind('\n')
                .is_some_and(|nl| text[nl + 1..m.span.start].trim().is_empty()) =>
        {
            indent_of(m.span.start)
        }
        _ => format!("{}  ", indent_of(obj.open)),
    }
}

/// Where the parts of a JSON array are located in the text (byte positions in the original).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArraySpans {
    /// Position of the opening bracket.
    pub open: usize,
    /// Position of the closing bracket.
    pub close: usize,
    /// Range of each element, without the comma and whitespace around it.
    pub elements: Vec<std::ops::Range<usize>>,
}

/// Finds the top-level array and the positions of its elements. Comments before, inside and
/// after it are skipped. This is the basis for inserting or removing elements without touching
/// the comments of the file.
pub fn array_spans(text: &str) -> Result<ArraySpans, String> {
    // Comments have become whitespace, all positions stay the same.
    let clean = strip_comments(text);
    let b = clean.as_bytes();
    let n = b.len();
    let skip_ws = |mut i: usize| {
        while i < n && b[i].is_ascii_whitespace() {
            i += 1;
        }
        i
    };
    let open = skip_ws(0);
    if b.get(open) != Some(&b'[') {
        return Err("expected a JSON array (square brackets)".to_owned());
    }
    let mut elements = Vec::new();
    let mut i = open + 1;
    loop {
        // commas and whitespace between the elements
        while i < n && (b[i].is_ascii_whitespace() || b[i] == b',') {
            i += 1;
        }
        match b.get(i) {
            None => return Err("the array is not closed".to_owned()),
            Some(b']') => {
                return Ok(ArraySpans {
                    open,
                    close: i,
                    elements,
                });
            }
            Some(_) => {}
        }
        let (start, end, next) = scan_value(b, i)?;
        i = next;
        elements.push(start..end);
    }
}

/// Reads a value starting at `i` (string, number, object, array …) and returns its start, its end
/// and the position after it (before the comma or the closing bracket).
fn scan_value(b: &[u8], mut i: usize) -> Result<(usize, usize, usize), String> {
    let n = b.len();
    let start = i;
    let mut depth = 0usize;
    let mut end = i;
    while i < n {
        match b[i] {
            b'"' => {
                i += 1;
                while i < n && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                end = i + 1;
            }
            b'{' | b'[' => {
                depth += 1;
                end = i + 1;
            }
            b'}' | b']' if depth > 0 => {
                depth -= 1;
                end = i + 1;
            }
            b',' | b']' | b'}' if depth == 0 => break,
            c if !c.is_ascii_whitespace() => end = i + 1,
            _ => {}
        }
        i += 1;
    }
    if depth > 0 || end <= start {
        return Err("a value is not terminated".to_owned());
    }
    Ok((start, end, i))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(text: &str) -> serde_like::Json {
        serde_like::parse(&to_json(text))
    }

    /// A very small JSON checker for the tests, without an extra dependency.
    mod serde_like {
        pub type Json = Result<(), String>;

        pub fn parse(s: &str) -> Json {
            let cs: Vec<char> = s.chars().collect();
            let mut i = 0;
            value(&cs, &mut i)?;
            skip(&cs, &mut i);
            if i == cs.len() {
                Ok(())
            } else {
                Err(format!("rest at {i}"))
            }
        }

        fn skip(cs: &[char], i: &mut usize) {
            while *i < cs.len() && cs[*i].is_whitespace() {
                *i += 1;
            }
        }

        fn value(cs: &[char], i: &mut usize) -> Json {
            skip(cs, i);
            match cs.get(*i) {
                Some('{') => {
                    *i += 1;
                    skip(cs, i);
                    if cs.get(*i) == Some(&'}') {
                        *i += 1;
                        return Ok(());
                    }
                    loop {
                        skip(cs, i);
                        string(cs, i)?;
                        skip(cs, i);
                        expect(cs, i, ':')?;
                        value(cs, i)?;
                        skip(cs, i);
                        match cs.get(*i) {
                            Some(',') => *i += 1,
                            Some('}') => {
                                *i += 1;
                                return Ok(());
                            }
                            _ => return Err(format!("object at {i}")),
                        }
                    }
                }
                Some('[') => {
                    *i += 1;
                    skip(cs, i);
                    if cs.get(*i) == Some(&']') {
                        *i += 1;
                        return Ok(());
                    }
                    loop {
                        value(cs, i)?;
                        skip(cs, i);
                        match cs.get(*i) {
                            Some(',') => *i += 1,
                            Some(']') => {
                                *i += 1;
                                return Ok(());
                            }
                            _ => return Err(format!("list at {i}")),
                        }
                    }
                }
                Some('"') => string(cs, i),
                Some(c) if c.is_ascii_digit() || *c == '-' || c.is_alphabetic() => {
                    while *i < cs.len() && (cs[*i].is_alphanumeric() || "-+.".contains(cs[*i])) {
                        *i += 1;
                    }
                    Ok(())
                }
                other => Err(format!("unexpected {other:?} at {i}")),
            }
        }

        fn string(cs: &[char], i: &mut usize) -> Json {
            expect(cs, i, '"')?;
            while *i < cs.len() {
                match cs[*i] {
                    '\\' => *i += 2,
                    '"' => {
                        *i += 1;
                        return Ok(());
                    }
                    _ => *i += 1,
                }
            }
            Err("string not terminated".into())
        }

        fn expect(cs: &[char], i: &mut usize, c: char) -> Json {
            if cs.get(*i) == Some(&c) {
                *i += 1;
                Ok(())
            } else {
                Err(format!("expected {c:?} at {i}"))
            }
        }
    }

    #[test]
    fn comments_become_blanks_and_positions_stay() {
        let text = "{\n  // line\n  \"a\": 1, /* block\n over two lines */ \"b\": 2\n}";
        let json = to_json(text);
        assert_eq!(json.len(), text.len());
        assert_eq!(json.lines().count(), text.lines().count(), "lines stay");
        assert!(!json.contains("line") && !json.contains("block"));
        // positions outside the comments are unchanged
        assert_eq!(&json[text.find("\"a\"").unwrap()..][..6], "\"a\": 1");
        assert_eq!(same(text), Ok(()));
    }

    #[test]
    fn comment_markers_inside_strings_are_kept() {
        let text =
            r#"{ "url": "http://x.test/*a*/", "comment": "// not a comment", "q": "a\"//b" }"#;
        assert_eq!(to_json(text), text);
        assert_eq!(same(text), Ok(()));
    }

    #[test]
    fn trailing_commas_are_removed() {
        for text in [
            "{ \"a\": 1, }",
            "[1, 2, ]",
            "{ \"a\": [1, 2, ], \"b\": { \"c\": 3, }, }",
            "[\n  1, // one\n  2, // two\n]",
            "{ \"a\": 1 , /* c */ }",
        ] {
            assert_eq!(same(text), Ok(()), "{text}");
            assert_eq!(to_json(text).len(), text.len());
        }
        // commas between values stay
        assert!(to_json("[1, 2]").contains(','));
        // a comma inside a string before `}` stays
        assert_eq!(to_json(r#"{"a": ",}"}"#), r#"{"a": ",}"}"#);
    }

    #[test]
    fn plain_json_and_edge_cases_are_untouched() {
        for text in [
            "",
            "{}",
            "[]",
            "[1,2,3]",
            "{\"a\":{\"b\":[true,null]}}",
            "  \n",
        ] {
            assert_eq!(to_json(text), text);
        }
        // unfinished comments and strings must not crash
        for text in [
            "/* open",
            "// comment only",
            "\"open",
            "{ \"a\": \"b\\",
            "/",
            "/*",
            "a/",
        ] {
            let _ = to_json(text);
        }
        assert_eq!(to_json("// comment only").trim(), "");
        // Umlauts and emoji, also inside comments, do not shift any position: the length in bytes stays the same
        let text = "{ \"ä😀\": 1 /* ü😀 */, \"b\": 2 }";
        assert_eq!(to_json(text).len(), text.len());
        assert_eq!(same(text), Ok(()));
        let pos = text.find("\"b\"").unwrap();
        assert_eq!(
            &to_json(text)[pos..pos + 3],
            "\"b\"",
            "position after the comment unchanged"
        );
    }

    #[test]
    fn strip_comments_blanks_only_comments_and_keeps_commas() {
        let text = "[1, // a, b\n 2, /* c, */ 3,]";
        let out = strip_comments(text);
        assert_eq!(out.len(), text.len());
        assert!(!out.contains("a, b") && !out.contains("c,"));
        assert_eq!(out.matches(',').count(), 3, "{out:?}");
        // Kommentarzeichen in Strings bleiben
        assert_eq!(strip_comments("\"a // b\""), "\"a // b\"");
        assert_eq!(strip_comments("// x\n"), "    \n");
    }

    #[test]
    fn array_spans_find_elements_around_comments_and_commas() {
        let text = "// head\n[\n  { \"a\": [1, 2] }, // one\n  /* two */ \"x]y\",\n  3,\n]\n// end";
        let spans = array_spans(text).unwrap();
        assert_eq!(&text[spans.open..=spans.open], "[");
        assert_eq!(&text[spans.close..=spans.close], "]");
        let parts: Vec<&str> = spans.elements.iter().map(|r| &text[r.clone()]).collect();
        assert_eq!(parts, ["{ \"a\": [1, 2] }", "\"x]y\"", "3"]);
    }

    #[test]
    fn array_spans_handle_empty_arrays_and_report_broken_ones() {
        let spans = array_spans("[ ]").unwrap();
        assert!(spans.elements.is_empty());
        let spans = array_spans("// comment only\n[\n]\n").unwrap();
        assert!(spans.elements.is_empty());
        assert!(array_spans("{}").is_err());
        assert!(array_spans("").is_err());
        assert!(array_spans("[1, 2").is_err());
        assert!(array_spans("[{ \"a\": 1 ").is_err());
        // Umlauts in comments and strings do not shift any position
        let text = "[ /* äöü */ { \"k\": \"ß\" }, 2 ]";
        let spans = array_spans(text).unwrap();
        assert_eq!(&text[spans.elements[0].clone()], "{ \"k\": \"ß\" }");
        assert_eq!(&text[spans.elements[1].clone()], "2");
    }

    const SETTINGS: &str = "{\n  // Settings\n  //\n  // \"editor.fontSize\": 14,\n  \"editor.tabSize\": 2, // tab width\n  /* block */ \"[rust]\": {\n    \"editor.tabSize\": 4,\n  },\n}\n";

    fn members(text: &str) -> Vec<String> {
        object_spans(text)
            .unwrap()
            .members
            .into_iter()
            .map(|m| m.key)
            .collect()
    }

    #[test]
    fn object_spans_find_members_around_comments() {
        let spans = object_spans(SETTINGS).unwrap();
        let keys: Vec<&str> = spans.members.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(keys, ["editor.tabSize", "[rust]"]);
        assert_eq!(&SETTINGS[spans.members[0].value.clone()], "2");
        assert!(SETTINGS[spans.members[1].value.clone()].starts_with('{'));
        assert!(object_spans("[]").is_err());
        assert!(object_spans("{ \"a\" 1 }").is_err());
        assert!(object_spans("{ \"a\": 1").is_err());
        assert!(object_spans("{ 5: 1 }").is_err());
        assert!(object_spans("{}").unwrap().members.is_empty());
        // keys with escape sequences
        assert_eq!(members("{ \"a\\\"b\": 1 }"), ["a\"b"]);
    }

    #[test]
    fn set_member_replaces_in_place_and_keeps_every_comment() {
        let out = set_member(SETTINGS, &["editor.tabSize"], "8").unwrap();
        assert!(out.contains("\"editor.tabSize\": 8, // tab width"), "{out}");
        assert_eq!(out.matches("//").count(), SETTINGS.matches("//").count());
        assert_eq!(same(&out), Ok(()));
        // in a language section
        let out = set_member(SETTINGS, &["[rust]", "editor.tabSize"], "3").unwrap();
        assert!(out.contains("\"editor.tabSize\": 3,"), "{out}");
        assert!(
            out.contains("\"editor.tabSize\": 2, // tab width"),
            "general value untouched"
        );
        assert_eq!(same(&out), Ok(()));
    }

    #[test]
    fn set_member_appends_new_entries_and_new_language_sections() {
        let out = set_member(SETTINGS, &["editor.fontSize"], "16").unwrap();
        assert!(out.contains("  \"editor.fontSize\": 16,"), "{out}");
        assert!(
            out.contains("// \"editor.fontSize\": 14,"),
            "the commented-out hint stays"
        );
        assert_eq!(same(&out), Ok(()));
        assert_eq!(
            members(&out),
            ["editor.tabSize", "[rust]", "editor.fontSize"]
        );
        // new language section
        let out = set_member(SETTINGS, &["[xml]", "editor.insertSpaces"], "false").unwrap();
        assert!(
            out.contains("\"[xml]\": { \"editor.insertSpaces\": false },"),
            "{out}"
        );
        assert_eq!(same(&out), Ok(()));
        // new entry in an existing language section
        let out = set_member(SETTINGS, &["[rust]", "editor.wordWrap"], "true").unwrap();
        assert!(
            out.contains("    \"editor.wordWrap\": true,"),
            "indented like its neighbor: {out}"
        );
        assert_eq!(same(&out), Ok(()));
        // into an empty file
        let empty = "{\n  // nothing\n}\n";
        let out = set_member(empty, &["a"], "1").unwrap();
        assert_eq!(out, "{\n  // nothing\n  \"a\": 1,\n}\n");
        assert_eq!(set_member("{}", &["a"], "1").unwrap(), "{\n  \"a\": 1,\n}");
        // text with special characters
        let out = set_member("{}", &["a\"b"], &json_string("x\\y\n")).unwrap();
        assert_eq!(same(&out), Ok(()), "{out}");
    }

    #[test]
    fn set_member_without_a_trailing_comma_and_on_one_line() {
        let out = set_member("{\n  \"a\": 1\n}", &["b"], "2").unwrap();
        assert_eq!(out, "{\n  \"a\": 1,\n  \"b\": 2,\n}");
        let out = set_member("{ \"a\": 1 }", &["b"], "2").unwrap();
        assert!(!out.contains('\n'), "{out}");
        assert_eq!(same(&out), Ok(()));
        assert_eq!(members(&out), ["a", "b"]);
        // a value that is not itself an object cannot be searched as a path
        assert!(set_member("{ \"a\": 1 }", &["a", "b"], "2").is_err());
        assert!(set_member("{}", &[], "1").is_err());
    }

    #[test]
    fn remove_member_deletes_the_line_but_not_the_comments_around_it() {
        let out = remove_member(SETTINGS, &["editor.tabSize"]).unwrap();
        assert!(
            !out.contains("tab width"),
            "the line comment goes with it: {out}"
        );
        assert!(out.contains("// Settings") && out.contains("// \"editor.fontSize\": 14,"));
        assert_eq!(members(&out), ["[rust]"]);
        assert_eq!(same(&out), Ok(()));
        // not present: unchanged
        assert_eq!(
            remove_member(SETTINGS, &["does.not.exist"]).unwrap(),
            SETTINGS
        );
        assert_eq!(remove_member(SETTINGS, &["[xml]", "x"]).unwrap(), SETTINGS);
    }

    #[test]
    fn removing_the_last_entry_of_a_language_section_removes_the_section() {
        let out = remove_member(SETTINGS, &["[rust]", "editor.tabSize"]).unwrap();
        assert!(!out.contains("[rust]"), "{out}");
        assert!(out.contains("\"editor.tabSize\": 2, // tab width"));
        assert_eq!(same(&out), Ok(()));
        // with several entries the section stays
        let two = set_member(SETTINGS, &["[rust]", "editor.wordWrap"], "true").unwrap();
        let out = remove_member(&two, &["[rust]", "editor.tabSize"]).unwrap();
        assert!(out.contains("[rust]") && out.contains("editor.wordWrap"));
        assert_eq!(same(&out), Ok(()));
    }

    #[test]
    fn json_string_escapes_what_json_needs() {
        assert_eq!(json_string("a\"b\\c\n\t"), "\"a\\\"b\\\\c\\n\\t\"");
        assert_eq!(json_string("ä😀"), "\"ä😀\"");
        assert_eq!(json_string("\u{1}"), "\"\\u0001\"");
    }

    #[test]
    fn remove_spans_and_append_item_work_for_plain_lists() {
        let text = "[\n  1, // one\n  2,\n  3\n]";
        let spans = array_spans(text).unwrap();
        let out = remove_spans(text, &[spans.elements[0].clone()]);
        assert_eq!(out, "[\n  2,\n  3\n]");
        let out = append_item(
            text,
            spans.open,
            spans.close,
            spans.elements.last().map(|r| r.end),
            "4",
            "  ",
        );
        assert_eq!(out, "[\n  1, // one\n  2,\n  3,\n  4,\n]");
    }
}
