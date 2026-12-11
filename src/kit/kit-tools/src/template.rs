use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// What a placeholder stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Path(PathBuf),
    /// Many paths: only as a whole argument (`{files}`), which becomes one argument per path.
    Paths(Vec<PathBuf>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateError {
    /// The command has no argument at all.
    Empty,
    /// `{name}` has no value in this call.
    Missing(String),
    /// `{` without `}`, or an empty name.
    Malformed(String),
    /// A list of paths is mixed with other text (`--in={files}`).
    ListInside(String),
    /// A path that begins with `-` would be taken for an option. Pass absolute paths.
    OptionLike(PathBuf),
}

impl std::fmt::Display for TemplateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => write!(f, "the command is empty"),
            Self::Missing(n) => write!(f, "no value for {{{n}}}"),
            Self::Malformed(a) => write!(f, "malformed placeholder in {a:?}"),
            Self::ListInside(n) => write!(f, "{{{n}}} must be an argument of its own"),
            Self::OptionLike(p) => write!(f, "{} looks like an option", p.display()),
        }
    }
}

impl std::error::Error for TemplateError {}

/// One piece of an argument: text as written, or a placeholder.
enum Piece<'a> {
    Text(&'a str),
    Name(&'a str),
}

fn pieces(arg: &str) -> Result<Vec<Piece<'_>>, TemplateError> {
    let mut out = Vec::new();
    let mut rest = arg;
    while let Some(start) = rest.find('{') {
        let (before, after) = rest.split_at(start);
        if !before.is_empty() {
            out.push(Piece::Text(before));
        }
        let inner = after.get(1..).unwrap_or_default();
        let Some(end) = inner.find('}') else {
            return Err(TemplateError::Malformed(arg.to_owned()));
        };
        let name = inner.get(..end).unwrap_or_default();
        if name.is_empty() || name.contains('{') {
            return Err(TemplateError::Malformed(arg.to_owned()));
        }
        out.push(Piece::Name(name));
        rest = inner.get(end + 1..).unwrap_or_default();
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest));
    }
    Ok(out)
}

/// The names of the placeholders of a command, in order (for checking what the user typed).
pub fn placeholders(template: &[String]) -> Result<Vec<String>, TemplateError> {
    let mut names = Vec::new();
    for arg in template {
        for piece in pieces(arg)? {
            if let Piece::Name(name) = piece {
                names.push(name.to_owned());
            }
        }
    }
    Ok(names)
}

fn checked(path: &std::path::Path) -> Result<OsString, TemplateError> {
    if path.as_os_str().as_encoded_bytes().first() == Some(&b'-') {
        return Err(TemplateError::OptionLike(path.to_path_buf()));
    }
    Ok(path.as_os_str().to_owned())
}

/// Fills the placeholders. An argument that is exactly `{name}` with a list of paths becomes one
/// argument per path; elsewhere a placeholder is replaced inside its argument. Nothing is split
/// at spaces and nothing goes through a shell.
pub fn expand(
    template: &[String],
    values: &[(&str, Value)],
) -> Result<Vec<OsString>, TemplateError> {
    if template.is_empty() {
        return Err(TemplateError::Empty);
    }
    let find = |name: &str| {
        values
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v)
            .ok_or_else(|| TemplateError::Missing(name.to_owned()))
    };
    let mut out = Vec::new();
    for arg in template {
        let parts = pieces(arg)?;
        if let [Piece::Name(name)] = parts.as_slice()
            && let Value::Paths(list) = find(name)?
        {
            for path in list {
                out.push(checked(path)?);
            }
            continue;
        }
        let mut text = OsString::new();
        for piece in &parts {
            match piece {
                Piece::Text(t) => text.push(OsStr::new(t)),
                Piece::Name(name) => match find(name)? {
                    Value::Text(t) => text.push(OsStr::new(t)),
                    Value::Path(p) if parts.len() == 1 => text.push(&checked(p)?),
                    Value::Path(p) => text.push(p.as_os_str()),
                    Value::Paths(_) => return Err(TemplateError::ListInside((*name).to_owned())),
                },
            }
        }
        out.push(text);
    }
    Ok(out)
}
