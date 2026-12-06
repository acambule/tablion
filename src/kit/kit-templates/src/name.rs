//! Validation of names that end up as one component of a file path.

use crate::error::NameError;

/// Maximum length of one name in bytes (the common file system limit).
pub const MAX_NAME_BYTES: usize = 255;

const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Checks one path component: non-empty, not `.`/`..`, no separators, no characters illegal on
/// common platforms, no Windows reserved names, no trailing dot/space, at most 255 bytes.
/// Unicode letters are fine. The name is checked as given (no trimming).
pub fn validate_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name == "." || name == ".." {
        return Err(NameError::DotComponent);
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(NameError::TooLong {
            max: MAX_NAME_BYTES,
        });
    }
    for c in name.chars() {
        if c == '/' || c == '\\' {
            return Err(NameError::PathSeparator);
        }
        if c.is_control() || "<>:\"|?*".contains(c) {
            return Err(NameError::IllegalChar(c));
        }
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err(NameError::TrailingDotOrSpace);
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
        return Err(NameError::Reserved(name.to_owned()));
    }
    Ok(())
}
