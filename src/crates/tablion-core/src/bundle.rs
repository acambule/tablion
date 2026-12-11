//! The session as a file the user keeps: the groups and tabs, wrapped with a format name and a
//! version so that a later Tablion knows what it reads. The groups are the text that is saved
//! as `workspaces.json`; a bundle holds it as it is.

use serde_json::{Value, json};

use crate::Groups;

/// The name of the format, in the field `format` of the file.
pub const FORMAT: &str = "tablion-session";
/// The version of the format.
pub const VERSION: u64 = 1;

/// Why a file is no bundle of this Tablion.
#[derive(Debug, PartialEq, Eq)]
pub enum BundleError {
    NotJson(String),
    /// JSON, but not a bundle (other format or none).
    NotABundle,
    /// Written by a later version.
    TooNew(u64),
    /// The groups inside cannot be read.
    BadGroups(String),
}

impl std::fmt::Display for BundleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotJson(e) => write!(f, "not JSON: {e}"),
            Self::NotABundle => f.write_str("not a session of Tablion"),
            Self::TooNew(v) => write!(f, "a session of a newer version ({v})"),
            Self::BadGroups(e) => write!(f, "the groups cannot be read: {e}"),
        }
    }
}

/// The bundle for `groups`, made at `created` (seconds since 1970, shown as UTC).
pub fn write(groups: &Groups, created: u64) -> String {
    let inner: Value = serde_json::from_str(&groups.to_json()).unwrap_or(Value::Null);
    let bundle = json!({
        "format": FORMAT,
        "bundle_version": VERSION,
        "created_at": stamp(created),
        "groups": inner,
    });
    serde_json::to_string_pretty(&bundle).unwrap_or_default()
}

/// The groups of a bundle. `Ok(None)` for JSON that names another format (the caller may
/// try the session of the old version).
pub fn read(text: &str) -> Result<Option<Groups>, BundleError> {
    let v: Value = serde_json::from_str(text).map_err(|e| BundleError::NotJson(e.to_string()))?;
    if v.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Ok(None);
    }
    let version = v.get("bundle_version").and_then(Value::as_u64).unwrap_or(0);
    if version == 0 {
        return Err(BundleError::NotABundle);
    }
    if version > VERSION {
        return Err(BundleError::TooNew(version));
    }
    let inner = v.get("groups").ok_or(BundleError::NotABundle)?;
    Groups::from_json(&inner.to_string())
        .map(Some)
        .map_err(|e| BundleError::BadGroups(format!("{e:?}")))
}

/// The name offered when a session is exported: `tablion-session-20261211-093000.json`.
pub fn suggested_name(secs: u64) -> String {
    let text = stamp(secs);
    let compact: String = text
        .trim_end_matches('Z')
        .chars()
        .filter(|c| *c != '-' && *c != ':')
        .map(|c| if c == 'T' { '-' } else { c })
        .collect();
    format!("tablion-session-{compact}.json")
}

/// Writes the bundle so that a crash leaves the old file or the new one, never half of one.
pub fn save(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    kit_session::write_text(path, text, 0)
}

/// `2026-12-11T09:30:00Z` for seconds since 1970.
pub fn stamp(secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Days since 1970-01-01 to a calendar date (the civil-from-days algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::fresh;

    #[test]
    fn a_bundle_brings_the_groups_back() {
        let groups = fresh("Main", PathBuf::from("/tmp"));
        let text = write(&groups, 0);
        assert!(text.contains(r#""format": "tablion-session""#));
        assert!(text.contains("1970-01-01T00:00:00Z"));
        let back = read(&text).unwrap().expect("a bundle");
        assert_eq!(back.to_json(), groups.to_json());
    }

    #[test]
    fn other_files_are_told_apart_from_bundles_of_a_newer_version() {
        assert_eq!(read(r#"{"version": 1, "groups": []}"#), Ok(None));
        assert!(matches!(read("{"), Err(BundleError::NotJson(_))));
        assert_eq!(
            read(r#"{"format":"tablion-session","bundle_version":9,"groups":{}}"#),
            Err(BundleError::TooNew(9))
        );
        assert_eq!(
            read(r#"{"format":"tablion-session","groups":{}}"#),
            Err(BundleError::NotABundle)
        );
        assert!(matches!(
            read(r#"{"format":"tablion-session","bundle_version":1,"groups":{"x":1}}"#),
            Err(BundleError::BadGroups(_))
        ));
    }

    #[test]
    fn the_time_is_a_date_in_utc() {
        assert_eq!(stamp(1_797_000_000), "2026-12-11T14:40:00Z");
        assert_eq!(stamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(
            suggested_name(1_797_000_000),
            "tablion-session-20261211-144000.json"
        );
    }
}
