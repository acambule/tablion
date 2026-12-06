//! Editing the file with custom bindings without touching its comments.
//!
//! The default mapping stays unchanged inside the program. A custom binding consists only of
//! entries in the user's file: `{ "key": ..., "command": ... }` binds a shortcut (replacing a
//! default binding of that shortcut), `"command": "-command"` removes the binding. Whoever deletes
//! an entry gets the default binding back; therefore "Reset" does not write anything new but
//! deletes entries.

use std::ops::Range;

use kit_jsonc::{ArraySpans, append_item, array_spans, remove_spans, to_json};
use serde::Deserialize;

use crate::{Keymap, Keys, When};

#[derive(Deserialize)]
struct Raw {
    key: String,
    command: String,
    #[serde(default)]
    when: Option<String>,
}

/// A readable entry of the file.
struct Item {
    span: Range<usize>,
    keys: Keys,
    when: Option<When>,
    /// The command as written (with a leading `-` for a removal).
    command: String,
}

impl Item {
    fn removes(&self) -> bool {
        self.command.starts_with('-')
    }

    fn target(&self) -> &str {
        self.command.strip_prefix('-').unwrap_or(&self.command)
    }
}

/// Reads the entries. Entries that cannot be read are left untouched and do not appear here.
fn read(text: &str) -> Result<(ArraySpans, Vec<Item>), String> {
    let spans = array_spans(text).map_err(|e| format!("file not readable: {e}"))?;
    let items = spans
        .elements
        .iter()
        .filter_map(|span| {
            let raw: Raw = serde_json::from_str(&to_json(&text[span.clone()])).ok()?;
            let keys = Keys::parse(&raw.key).ok()?;
            let when = raw
                .when
                .as_deref()
                .filter(|w| !w.trim().is_empty())
                .map(When::parse)
                .transpose()
                .ok()?;
            Some(Item {
                span: span.clone(),
                keys,
                when,
                command: raw.command,
            })
        })
        .collect();
    Ok((spans, items))
}

/// The effective mapping after this file: defaults plus entries.
pub fn effective(text: &str) -> Keymap {
    effective_on(Keymap::builtin(), text)
}

/// Like [`effective`] on a different base (for example the mapping of a layout).
pub fn effective_on(base: &Keymap, text: &str) -> Keymap {
    let mut map = base.clone();
    map.apply_user(text);
    map
}

/// The text of an entry, in the style of the bundled file.
fn entry_text(keys: &Keys, when: Option<&When>, command: &str) -> String {
    let when = when.map_or_else(String::new, |w| {
        format!(
            ", \"when\": {}",
            serde_json::to_string(w.text()).expect("text")
        )
    });
    format!(
        "{{ \"key\": {}, \"command\": {}{when} }}",
        serde_json::to_string(&keys.storage()).expect("text"),
        serde_json::to_string(command).expect("text")
    )
}

/// Appends an entry to the end of the array. Comments stay where they are.
fn append_entry(
    text: &str,
    keys: &Keys,
    when: Option<&When>,
    command: &str,
) -> Result<String, String> {
    let spans = array_spans(text).map_err(|e| format!("file not readable: {e}"))?;
    Ok(append_item(
        text,
        spans.open,
        spans.close,
        spans.elements.last().map(|r| r.end),
        &entry_text(keys, when, command),
        "  ",
    ))
}

/// Binds `chord` to `command`. A custom binding of the same shortcut (for another command) is
/// deleted in the process, a default binding is replaced. If the shortcut already is the default
/// binding of this command, only the entry that had cancelled it is removed.
pub fn assign(
    text: &str,
    keys: impl Into<Keys>,
    when: Option<&When>,
    command: &str,
) -> Result<String, String> {
    assign_on(Keymap::builtin(), text, keys, when, command)
}

/// Like [`assign`] on a different base (the mapping of the selected layout).
pub fn assign_on(
    base: &Keymap,
    text: &str,
    keys: impl Into<Keys>,
    when: Option<&When>,
    command: &str,
) -> Result<String, String> {
    let keys: Keys = keys.into();
    let (_, items) = read(text)?;
    let doomed: Vec<Range<usize>> = items
        .iter()
        .filter(|i| i.keys == keys && i.when.as_ref() == when)
        .map(|i| i.span.clone())
        .collect();
    let cleaned = remove_spans(text, &doomed);
    if effective_on(base, &cleaned)
        .lookup_exact_keys(&keys, when)
        .is_some_and(|b| b.command == command)
    {
        return Ok(cleaned);
    }
    append_entry(&cleaned, &keys, when, command)
}

/// Detaches `chord` from `command`. A custom binding is deleted; a default binding (including one
/// that a custom binding had covered) gets an entry with `-`, so that the shortcut is free
/// afterwards.
pub fn unassign(
    text: &str,
    keys: impl Into<Keys>,
    when: Option<&When>,
    command: &str,
) -> Result<String, String> {
    unassign_on(Keymap::builtin(), text, keys, when, command)
}

/// Like [`unassign`] on a different base (the mapping of the selected layout).
pub fn unassign_on(
    base: &Keymap,
    text: &str,
    keys: impl Into<Keys>,
    when: Option<&When>,
    command: &str,
) -> Result<String, String> {
    let keys: Keys = keys.into();
    let (_, items) = read(text)?;
    let doomed: Vec<Range<usize>> = items
        .iter()
        .filter(|i| {
            i.keys == keys && i.when.as_ref() == when && !i.removes() && i.command == command
        })
        .map(|i| i.span.clone())
        .collect();
    let mut out = remove_spans(text, &doomed);
    for _ in 0..3 {
        let Some(bound) = effective_on(base, &out)
            .lookup_exact_keys(&keys, when)
            .map(|b| b.command.clone())
        else {
            break;
        };
        out = append_entry(&out, &keys, when, &format!("-{bound}"))?;
    }
    Ok(out)
}

/// What was taken from another command when a command was reset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Displaced {
    pub keys: Keys,
    pub when: Option<When>,
    pub command: String,
}

/// Restores the default binding of a command: all entries for this command disappear. If the user
/// has meanwhile given a default shortcut of the command to another command, it goes back; the
/// other command loses that custom binding (and is listed in the return value).
pub fn reset_command(text: &str, command: &str) -> Result<(String, Vec<Displaced>), String> {
    reset_command_on(Keymap::builtin(), text, command)
}

/// Like [`reset_command`] on a different base: the "default" is the layout's mapping.
pub fn reset_command_on(
    base: &Keymap,
    text: &str,
    command: &str,
) -> Result<(String, Vec<Displaced>), String> {
    let (_, items) = read(text)?;
    let defaults: Vec<(Keys, Option<When>)> = base
        .bindings_for(command)
        .map(|b| (b.keys(), b.when.clone()))
        .collect();
    let mut doomed = Vec::new();
    let mut displaced = Vec::new();
    for item in &items {
        if item.target() == command {
            doomed.push(item.span.clone());
        } else if defaults.contains(&(item.keys, item.when.clone())) {
            doomed.push(item.span.clone());
            if !item.removes() {
                displaced.push(Displaced {
                    keys: item.keys,
                    when: item.when.clone(),
                    command: item.command.clone(),
                });
            }
        }
    }
    Ok((remove_spans(text, &doomed), displaced))
}

/// Deletes all custom bindings; the comments of the file stay.
pub fn reset_all(text: &str) -> Result<String, String> {
    let (spans, _) = read(text)?;
    Ok(remove_spans(text, &spans.elements))
}

/// How many (readable) entries the file has.
pub fn entry_count(text: &str) -> usize {
    read(text).map_or(0, |(_, items)| items.len())
}

/// The readable entries of the file as a JSON list (without comments), for example as the content
/// of a layout.
pub fn entries_json(text: &str) -> Result<String, String> {
    let (spans, _) = read(text)?;
    let values: Vec<serde_json::Value> = spans
        .elements
        .iter()
        .filter_map(|span| serde_json::from_str(&to_json(&text[span.clone()])).ok())
        .collect();
    Ok(serde_json::to_string(&values).expect("serializable"))
}

/// Does the command have custom entries (binding or removal)?
pub fn is_customized(text: &str, command: &str) -> bool {
    read(text).is_ok_and(|(_, items)| items.iter().any(|i| i.target() == command))
}

/// Another command that currently triggers this shortcut.
pub fn conflict<'a>(
    keymap: &'a Keymap,
    keys: impl Into<Keys>,
    when: Option<&When>,
    command: &str,
) -> Option<&'a str> {
    keymap
        .clash_keys(&keys.into(), when, command)
        .map(|b| b.command.as_str())
}
