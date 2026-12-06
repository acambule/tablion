use std::collections::HashSet;
use std::sync::{Mutex, RwLock};

use serde::Deserialize;

use crate::chord::{Chord, Keys};
use crate::when::{Context, When, overlap};

/// Name and category of a command as shown in the overview. Titles are plain English strings for now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandInfo {
    pub id: String,
    pub title: String,
    pub category: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Built-in binding.
    Default,
    /// From the user's file.
    User,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// The (first) key stroke.
    pub chord: Chord,
    /// The second stroke if the binding is a sequence (`ctrl+k ctrl+c`).
    pub then: Option<Chord>,
    pub command: String,
    /// Where it applies; without a condition, everywhere.
    pub when: Option<When>,
    pub source: Source,
}

impl Binding {
    /// The whole key sequence of this binding.
    pub fn keys(&self) -> Keys {
        Keys {
            first: self.chord,
            second: self.then,
        }
    }
}

/// Mapping shortcut -> command. The binding entered later wins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keymap {
    bindings: Vec<Binding>,
}

#[derive(Deserialize)]
struct Entry {
    key: String,
    command: String,
    #[serde(default)]
    when: Option<String>,
}

fn parse_when(e: &Entry) -> Result<Option<When>, String> {
    e.when
        .as_deref()
        .filter(|w| !w.trim().is_empty())
        .map(When::parse)
        .transpose()
}

const DEFAULTS: &str = include_str!("../keybindings.json");

/// The assembled built-in mapping (rebuilt when extra defaults are registered).
static BUILTIN: RwLock<Option<&'static Keymap>> = RwLock::new(None);
static EXTRA_DEFAULTS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

impl Keymap {
    /// The built-in mapping: the core one plus any registered extra defaults.
    pub fn builtin() -> &'static Keymap {
        if let Some(map) = *BUILTIN.read().expect("default keymap") {
            return map;
        }
        // Always lock the list of registrations first, then the mapping (same order as when
        // registering), so that concurrent calls cannot deadlock.
        let extra = EXTRA_DEFAULTS.lock().expect("registrations");
        let mut guard = BUILTIN.write().expect("default keymap");
        let map: &'static Keymap = guard.get_or_insert_with(|| Self::build_builtin(&extra));
        map
    }

    fn build_builtin(extra: &[&'static str]) -> &'static Keymap {
        let mut map = Keymap::parse_defaults(DEFAULTS).expect("built-in keymap is valid");
        for json in extra {
            let more = Keymap::parse_defaults(json).expect("registered keymap is valid");
            map.bindings.extend(more.bindings);
        }
        Box::leak(Box::new(map))
    }

    /// Registers additional default bindings (JSON like `keybindings.json`). They rank behind the
    /// core ones; registering the same text several times counts once.
    pub fn register_defaults(json: &'static str) {
        let mut extra = EXTRA_DEFAULTS.lock().expect("registrations");
        if extra.contains(&json) {
            return;
        }
        extra.push(json);
        *BUILTIN.write().expect("default keymap") = Some(Self::build_builtin(&extra));
    }

    /// Text of the built-in keybindings file (e.g. for display or as a template).
    pub fn builtin_json() -> &'static str {
        DEFAULTS
    }

    /// Reads a keybindings file strictly: every problem is an error.
    pub fn parse_defaults(json: &str) -> Result<Keymap, String> {
        let entries: Vec<Entry> =
            serde_json::from_str(&kit_jsonc::to_json(json)).map_err(|e| e.to_string())?;
        let mut map = Keymap::default();
        let mut seen: Vec<(Keys, Option<When>, String)> = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            let keys = Keys::parse(&e.key).map_err(|err| format!("entry {}: {err}", i + 1))?;
            let when = parse_when(e).map_err(|err| format!("entry {}: {err}", i + 1))?;
            if let Some((_, _, other)) = seen.iter().find(|(k, w, _)| *k == keys && *w == when) {
                return Err(format!(
                    "entry {}: {} is already bound to {other}, not to {}",
                    i + 1,
                    keys.text(),
                    e.command
                ));
            }
            seen.push((keys, when.clone(), e.command.clone()));
            map.bindings.push(Binding {
                chord: keys.first,
                then: keys.second,
                command: e.command.clone(),
                when,
                source: Source::Default,
            });
        }
        Ok(map)
    }

    /// Applies the user's file: entries replace identical shortcuts, a command prefixed with `-`
    /// removes that shortcut's binding. Valid entries apply even if others are faulty; the errors
    /// are returned as messages.
    pub fn apply_user(&mut self, json: &str) -> Vec<String> {
        self.apply_entries(json, Source::User)
    }

    /// Like [`apply_user`](Self::apply_user), with the origin of the bindings (layouts count as
    /// defaults, the user's file as `User`).
    pub(crate) fn apply_entries(&mut self, json: &str, source: Source) -> Vec<String> {
        let entries: Vec<Entry> = match serde_json::from_str(&kit_jsonc::to_json(json)) {
            Ok(e) => e,
            Err(e) => return vec![format!("file not readable: {e}")],
        };
        let mut errors = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            let keys = match Keys::parse(&e.key) {
                Ok(k) => k,
                Err(err) => {
                    errors.push(format!("entry {}: {err}", i + 1));
                    continue;
                }
            };
            let when = match parse_when(e) {
                Ok(w) => w,
                Err(err) => {
                    errors.push(format!("entry {}: {err}", i + 1));
                    continue;
                }
            };
            if let Some(command) = e.command.strip_prefix('-') {
                // Without a condition, the entry removes the shortcut for the command everywhere.
                self.bindings.retain(|b| {
                    !(b.keys() == keys
                        && b.command == command
                        && (when.is_none() || b.when == when))
                });
            } else {
                self.bindings
                    .retain(|b| !(b.keys() == keys && b.when == when));
                self.bindings.push(Binding {
                    chord: keys.first,
                    then: keys.second,
                    command: e.command.clone(),
                    when,
                    source,
                });
            }
        }
        errors
    }

    /// Removes bindings for commands that do not exist and reports them.
    pub fn retain_known(&mut self, known: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut errors = Vec::new();
        self.bindings.retain(|b| {
            let ok = known(&b.command);
            if !ok {
                errors.push(format!(
                    "{} is bound to the unknown command \"{}\"",
                    b.keys().text(),
                    b.command
                ));
            }
            ok
        });
        errors
    }

    /// Removes bindings for commands that do not exist, without a message (layouts may know
    /// commands that only later stages provide). Returns the number removed.
    pub fn retain_known_quiet(&mut self, known: &dyn Fn(&str) -> bool) -> usize {
        let before = self.bindings.len();
        self.bindings.retain(|b| known(&b.command));
        before - self.bindings.len()
    }

    /// Strictly checks the entries of a list (shortcut notation, conditions); `-command` for
    /// removal is allowed. The message names the first error with the entry number.
    pub(crate) fn check_entries(json: &str) -> Result<usize, String> {
        let entries: Vec<Entry> =
            serde_json::from_str(&kit_jsonc::to_json(json)).map_err(|e| e.to_string())?;
        for (i, e) in entries.iter().enumerate() {
            Keys::parse(&e.key).map_err(|err| format!("entry {}: {err}", i + 1))?;
            parse_when(e).map_err(|err| format!("entry {}: {err}", i + 1))?;
            if e.command.trim().trim_start_matches('-').is_empty() {
                return Err(format!("entry {}: no command", i + 1));
            }
        }
        Ok(entries.len())
    }

    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    /// Which command does this shortcut trigger when no special condition holds (bindings with a
    /// condition do not count then)?
    pub fn lookup(&self, chord: &Chord) -> Option<&Binding> {
        self.lookup_in(chord, &Context::default())
    }

    /// Which command does this shortcut trigger in the context? Of several matching ones, the one
    /// entered last wins.
    pub fn lookup_in(&self, chord: &Chord, ctx: &Context) -> Option<&Binding> {
        self.bindings.iter().rev().find(|b| {
            b.then.is_none() && b.chord == *chord && b.when.as_ref().is_none_or(|w| w.eval(ctx))
        })
    }

    /// Does this key stroke begin a sequence in the context (is there a binding `first second`)?
    /// Then it triggers nothing by itself, even if it is bound alone: the sequence takes precedence.
    pub fn starts_sequence(&self, first: &Chord, ctx: &Context) -> bool {
        self.bindings.iter().any(|b| {
            b.then.is_some() && b.chord == *first && b.when.as_ref().is_none_or(|w| w.eval(ctx))
        })
    }

    /// Which command does the sequence `first second` trigger in the context?
    pub fn lookup_pair(&self, first: &Chord, second: &Chord, ctx: &Context) -> Option<&Binding> {
        self.bindings.iter().rev().find(|b| {
            b.chord == *first
                && b.then.as_ref() == Some(second)
                && b.when.as_ref().is_none_or(|w| w.eval(ctx))
        })
    }

    /// Which second strokes exist after `first` in the context, with their command (for display in
    /// the status bar)?
    pub fn continuations(&self, first: &Chord, ctx: &Context) -> Vec<(Chord, &str)> {
        let mut out: Vec<(Chord, &str)> = Vec::new();
        for b in self.bindings.iter().rev() {
            let Some(second) = b.then else { continue };
            if b.chord == *first
                && b.when.as_ref().is_none_or(|w| w.eval(ctx))
                && !out.iter().any(|(c, _)| *c == second)
            {
                out.push((second, b.command.as_str()));
            }
        }
        out.reverse();
        out
    }

    /// The binding of exactly this shortcut with exactly this condition.
    pub fn lookup_exact(&self, chord: &Chord, when: Option<&When>) -> Option<&Binding> {
        self.lookup_exact_keys(&Keys::single(*chord), when)
    }

    /// Like [`lookup_exact`](Self::lookup_exact) for a key sequence.
    pub fn lookup_exact_keys(&self, keys: &Keys, when: Option<&When>) -> Option<&Binding> {
        self.bindings
            .iter()
            .rev()
            .find(|b| b.keys() == *keys && b.when.as_ref() == when)
    }

    /// A binding of the same shortcut for another command that overlaps with `when`.
    pub fn clash(&self, chord: &Chord, when: Option<&When>, command: &str) -> Option<&Binding> {
        self.clash_keys(&Keys::single(*chord), when, command)
    }

    /// Like [`clash`](Self::clash) for a key sequence. It is also a conflict if a stroke is bound
    /// alone and the same key begins a sequence (or vice versa): the sequence takes precedence, so
    /// the single stroke would never trigger again.
    pub fn clash_keys(&self, keys: &Keys, when: Option<&When>, command: &str) -> Option<&Binding> {
        self.bindings.iter().rev().find(|b| {
            b.command != command
                && overlap(b.when.as_ref(), when)
                && (b.keys() == *keys
                    || (b.chord == keys.first && b.then.is_some() != keys.second.is_some()))
        })
    }

    /// All shortcuts of a command in file order.
    pub fn bindings_for<'a>(&'a self, command: &'a str) -> impl Iterator<Item = &'a Binding> {
        self.bindings.iter().filter(move |b| b.command == command)
    }

    /// Commands that have at least one shortcut.
    pub fn commands(&self) -> HashSet<&str> {
        self.bindings.iter().map(|b| b.command.as_str()).collect()
    }

    /// Writes the mapping in the form of the keybindings file (for user entries; `source`
    /// restricts the output).
    pub fn to_json(&self, source: Option<Source>) -> String {
        let entries: Vec<serde_json::Value> = self
            .bindings
            .iter()
            .filter(|b| source.is_none_or(|s| b.source == s))
            .map(|b| match &b.when {
                Some(w) => {
                    serde_json::json!({ "key": b.keys().storage(), "command": b.command, "when": w.text() })
                }
                None => serde_json::json!({ "key": b.keys().storage(), "command": b.command }),
            })
            .collect();
        serde_json::to_string_pretty(&entries).expect("serializable")
    }
}
