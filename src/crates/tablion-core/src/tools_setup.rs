//! What the user can change about the programs Tablion leaves work to: which provider serves a
//! function, the command of a provider, providers of their own. The changes are kept in the
//! [`Config`] as differences from the built-in providers (see `kit-tools`); this module only
//! edits that value. Saving it is the caller's business, on a task.

use kit_tools::{Config, Provider, TemplateError, Value};

use crate::tools::{ARCHIVE, DIALOG_OPEN, DIALOG_SAVE};

/// Every function a command can be given for.
pub const FUNCTIONS: [&str; 7] = [
    ARCHIVE[0],
    ARCHIVE[1],
    ARCHIVE[2],
    ARCHIVE[3],
    ARCHIVE[4],
    DIALOG_OPEN,
    DIALOG_SAVE,
];

/// The group a function is listed under (the part of its name before the dot).
pub fn group_of(function: &str) -> &str {
    function.split('.').next().unwrap_or(function)
}

/// The words of a command written as one line, with the quotes of a shell (nothing runs a shell).
pub fn parse_command(text: &str) -> Option<Vec<String>> {
    crate::editor::split_command(text)
}

/// The command as one line that [`parse_command`] reads back to the same words.
pub fn join_command(words: &[String]) -> String {
    let plain = |w: &str| {
        !w.is_empty()
            && !w
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '\'' | '"' | '\\' | '$' | '`'))
    };
    words
        .iter()
        .map(|w| {
            if plain(w) {
                w.clone()
            } else {
                let mut quoted = String::from("\"");
                for c in w.chars() {
                    if matches!(c, '"' | '\\' | '$' | '`') {
                        quoted.push('\\');
                    }
                    quoted.push(c);
                }
                quoted.push('"');
                quoted
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the command can be filled in: every placeholder is one that a function gives.
pub fn check(words: &[String]) -> Result<(), TemplateError> {
    let values = [
        ("files", Value::Paths(vec!["/a".into()])),
        ("start", Value::Path("/a".into())),
        ("title", Value::Text("a".into())),
        ("dest", Value::Path("/a".into())),
    ];
    kit_tools::expand(words, &values).map(|_| ())
}

/// The entry of the user for a provider, made if it is not there yet.
fn entry<'a>(config: &'a mut Config, id: &str) -> Option<&'a mut Provider> {
    if !config.providers.iter().any(|p| p.id == id) {
        config.providers.push(Provider {
            id: id.to_owned(),
            ..Provider::default()
        });
    }
    config.providers.iter_mut().find(|p| p.id == id)
}

/// An entry that says nothing is dropped, so the file only holds differences.
fn tidy(config: &mut Config, builtin: &[Provider]) {
    config.providers.retain(|p| {
        let known = builtin.iter().any(|b| b.id == p.id);
        !known || !p.name.is_empty() || !p.program.is_empty() || !p.commands.is_empty()
    });
}

/// The provider that serves a function; `None` goes back to "the first one that is installed".
pub fn set_choice(config: &mut Config, function: &str, provider: Option<&str>) {
    match provider {
        Some(id) => {
            config.choices.insert(function.to_owned(), id.to_owned());
        }
        None => {
            config.choices.remove(function);
        }
    }
}

/// Gives a provider the command for a function; `None` takes it away (a built-in provider gets
/// its own command back). A command equal to the built-in one is not stored.
pub fn set_command(
    config: &mut Config,
    builtin: &[Provider],
    id: &str,
    function: &str,
    words: Option<Vec<String>>,
) {
    let original = builtin
        .iter()
        .find(|b| b.id == id)
        .and_then(|b| b.commands.get(function));
    match words {
        Some(words) if original != Some(&words) => {
            if let Some(p) = entry(config, id) {
                p.commands.insert(function.to_owned(), words);
            }
        }
        _ => {
            if let Some(p) = config.providers.iter_mut().find(|p| p.id == id) {
                p.commands.remove(function);
            }
        }
    }
    tidy(config, builtin);
}

/// Changes the program that has to be installed; empty gives a built-in provider its own again.
pub fn set_program(config: &mut Config, builtin: &[Provider], id: &str, program: &str) {
    let original = builtin.iter().find(|b| b.id == id).map(|b| &b.program);
    if original == Some(&program.to_owned()) || (original.is_some() && program.is_empty()) {
        if let Some(p) = config.providers.iter_mut().find(|p| p.id == id) {
            p.program.clear();
        }
    } else {
        if let Some(p) = entry(config, id) {
            p.program = program.to_owned();
        }
    }
    tidy(config, builtin);
}

/// Takes back everything the user changed about a built-in provider, or removes a provider of
/// their own, and forgets the choices that named it.
pub fn reset_provider(config: &mut Config, id: &str) {
    config.providers.retain(|p| p.id != id);
    config.choices.retain(|_, chosen| chosen != id);
}

/// Why a provider of the user was not added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddError {
    /// The name or the program is empty.
    Empty,
}

/// Adds a provider of the user with no commands yet (they are given with [`set_command`]).
/// Its id is made from the name and made unique. Returns the id.
pub fn add_provider(
    config: &mut Config,
    builtin: &[Provider],
    name: &str,
    program: &str,
) -> Result<String, AddError> {
    let (name, program) = (name.trim(), program.trim());
    if name.is_empty() || program.is_empty() {
        return Err(AddError::Empty);
    }
    let base: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_owned();
    let base = if base.is_empty() {
        "custom".into()
    } else {
        base
    };
    let taken = |id: &str| {
        builtin.iter().any(|b| b.id == id) || config.providers.iter().any(|p| p.id == id)
    };
    let mut id = base.clone();
    let mut n = 2;
    while taken(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    config.providers.push(Provider {
        id: id.clone(),
        name: name.to_owned(),
        program: program.to_owned(),
        commands: Default::default(),
    });
    Ok(id)
}
