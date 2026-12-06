//! Translations for the application.
//!
//! * Texts live in flat JSON catalogs (`catalogs/<code>.json`, comments allowed), one per
//!   language. Every crate that shows text ships its own catalogs and registers them with
//!   [`register`]; this crate ships only the common ones.
//! * English is the fallback language: a key missing in the current language is looked up in
//!   English, and a key missing everywhere is returned as it is (so gaps are visible, never fatal).
//! * Code never contains display text, only keys (`"command.app.save"`). Placeholders are written
//!   `{name}` and filled in by [`tf`].
//! * [`check_parity`] lets each crate test that its English and German catalogs match.

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{OnceLock, RwLock};

/// A supported language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    En,
    De,
}

impl Language {
    /// All languages, English first (the fallback).
    pub const ALL: [Language; 2] = [Language::En, Language::De];

    /// The two-letter code used in files and settings.
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::De => "de",
        }
    }

    /// The language by its code (`"en"`, `"de"`; case does not matter).
    pub fn from_code(code: &str) -> Option<Language> {
        Self::ALL
            .into_iter()
            .find(|l| l.code().eq_ignore_ascii_case(code.trim()))
    }

    /// The name of the language in the language itself, for a language picker.
    pub fn native_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::De => "Deutsch",
        }
    }

    /// The language for the value of the setting `window.language`: `"auto"` follows the
    /// environment, an unknown value falls back to English.
    pub fn from_setting(value: &str) -> Language {
        if value.trim().eq_ignore_ascii_case("auto") {
            Self::detect()
        } else {
            Self::from_code(value).unwrap_or(Language::En)
        }
    }

    /// The language of the environment (`LC_ALL`, `LC_MESSAGES`, `LANG`); English if there is none
    /// or it is not supported.
    pub fn detect() -> Language {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty())
            .map(|v| Self::from_locale(&v))
            .unwrap_or(Language::En)
    }

    /// The language for a locale such as `de_DE.UTF-8`; English if it is not supported.
    pub fn from_locale(locale: &str) -> Language {
        let code: String = locale
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        Self::from_code(&code).unwrap_or(Language::En)
    }

    fn index(self) -> usize {
        self as usize
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Sets the language for [`t`] and [`tf`]; takes effect immediately.
pub fn set_language(language: Language) {
    CURRENT.store(language.index() as u8, Ordering::Relaxed);
}

/// The language for [`t`] and [`tf`] (English until [`set_language`] is called).
pub fn language() -> Language {
    Language::ALL[usize::from(CURRENT.load(Ordering::Relaxed)).min(Language::ALL.len() - 1)]
}

type Catalog = HashMap<String, &'static str>;

fn store() -> &'static RwLock<[Catalog; 2]> {
    static STORE: OnceLock<RwLock<[Catalog; 2]>> = OnceLock::new();
    STORE.get_or_init(|| {
        let store = RwLock::new([Catalog::new(), Catalog::new()]);
        {
            let mut guard = store.write().expect("catalog store");
            for (lang, json) in [
                (Language::En, include_str!("../catalogs/en.json")),
                (Language::De, include_str!("../catalogs/de.json")),
            ] {
                guard[lang.index()] = parse(json).expect("built-in catalog is valid");
            }
        }
        store
    })
}

/// Reads a catalog: a flat JSON object (comments allowed) with text values.
pub fn parse(json: &str) -> Result<Catalog, String> {
    let value: serde_json::Value =
        serde_json::from_str(&kit_jsonc::to_json(json)).map_err(|e| e.to_string())?;
    let object = value.as_object().ok_or("a catalog must be an object")?;
    let mut catalog = Catalog::new();
    for (key, value) in object {
        let text = value
            .as_str()
            .ok_or_else(|| format!("\"{key}\": the value must be a text"))?;
        // Catalogs are registered once at start-up and live as long as the program.
        catalog.insert(key.clone(), Box::leak(text.to_owned().into_boxed_str()));
    }
    Ok(catalog)
}

/// Adds the texts of a catalog for a language; an existing key is replaced. Returns the number of
/// keys read. Call it at start-up, before the first frame.
pub fn register(language: Language, json: &str) -> Result<usize, String> {
    let catalog = parse(json)?;
    let n = catalog.len();
    store().write().expect("catalog store")[language.index()].extend(catalog);
    Ok(n)
}

/// Looks `key` up in one language, without fallback.
pub fn lookup(language: Language, key: &str) -> Option<&'static str> {
    store().read().expect("catalog store")[language.index()]
        .get(key)
        .copied()
}

/// The text for `key` in `language`, else in English, else the key itself.
pub fn t_in(language: Language, key: &str) -> &str {
    lookup(language, key)
        .or_else(|| lookup(Language::En, key))
        .unwrap_or(key)
}

/// The text for `key` in the current language (see [`t_in`]).
pub fn t(key: &str) -> &str {
    t_in(language(), key)
}

/// Replaces `{name}` placeholders in `text`; a placeholder without a value stays as it is.
pub fn fill(text: &str, args: &[(&str, &str)]) -> String {
    let mut out = text.to_owned();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// The text for `key` in `language` with placeholders filled in.
pub fn tf_in(language: Language, key: &str, args: &[(&str, &str)]) -> String {
    fill(t_in(language, key), args)
}

/// The text for `key` in the current language with placeholders filled in.
pub fn tf(key: &str, args: &[(&str, &str)]) -> String {
    tf_in(language(), key, args)
}

/// All keys known in a language.
pub fn keys(language: Language) -> BTreeSet<String> {
    store().read().expect("catalog store")[language.index()]
        .keys()
        .cloned()
        .collect()
}

fn placeholders(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                found.insert(after[..end].to_owned());
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    found
}

/// Compares two catalogs and lists what does not match: keys missing on one side, empty texts and
/// different placeholders. An empty list means the catalogs are in step.
pub fn check_parity(a: &str, b: &str) -> Vec<String> {
    let (a, b) = match (parse(a), parse(b)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return vec![format!("unreadable catalog: {e}")],
    };
    let mut problems = Vec::new();
    for (key, text) in &a {
        match b.get(key) {
            None => problems.push(format!("\"{key}\" is missing in the second catalog")),
            Some(other) => {
                if text.trim().is_empty() || other.trim().is_empty() {
                    problems.push(format!("\"{key}\" is empty"));
                }
                if placeholders(text) != placeholders(other) {
                    problems.push(format!("\"{key}\" has different placeholders"));
                }
            }
        }
    }
    for key in b.keys().filter(|k| !a.contains_key(*k)) {
        problems.push(format!("\"{key}\" is missing in the first catalog"));
    }
    problems.sort();
    problems
}

#[cfg(test)]
mod tests;
