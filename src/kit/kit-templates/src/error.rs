//! Structured errors; the application can map them to translated texts later.

use std::fmt;
use std::path::PathBuf;

/// Why a name (or one path component of a file name) is not acceptable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameError {
    Empty,
    /// `.` or `..`.
    DotComponent,
    PathSeparator,
    /// A character that is illegal in file names on some platform (also control characters).
    IllegalChar(char),
    /// A name reserved on Windows (`CON`, `NUL`, `COM1`, ...), with or without extension.
    Reserved(String),
    TrailingDotOrSpace,
    /// Longer than the allowed number of bytes.
    TooLong {
        max: usize,
    },
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "The name must not be empty."),
            Self::DotComponent => write!(f, "\".\" and \"..\" are not allowed as names."),
            Self::PathSeparator => write!(f, "The name must not contain path separators."),
            Self::IllegalChar(c) => write!(f, "The character {c:?} is not allowed in names."),
            Self::Reserved(n) => write!(f, "\"{n}\" is a reserved name."),
            Self::TrailingDotOrSpace => write!(f, "The name must not end with a dot or a space."),
            Self::TooLong { max } => write!(f, "The name is longer than {max} bytes."),
        }
    }
}

impl std::error::Error for NameError {}

/// Everything that can go wrong with templates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateError {
    /// The name entered by the user.
    InvalidName {
        name: String,
        reason: NameError,
    },
    /// A file name produced by a template.
    InvalidFileName {
        file_name: String,
        reason: NameError,
    },
    /// `{{` without `}}`.
    UnclosedTag,
    UnknownPlaceholder(String),
    UnknownDirective(String),
    ElseWithoutIf,
    EndIfWithoutIf,
    IfWithoutEndIf,
    NotADirectory(PathBuf),
    /// The file already exists; it is never overwritten.
    AlreadyExists(String),
    /// Two files of one template resolve to the same path.
    DuplicatePath(String),
    Io {
        path: PathBuf,
        message: String,
    },
    /// The manifest is not valid JSON / has the wrong shape.
    Manifest(String),
    NoFiles,
    /// `open` does not name a file of the template.
    OpenOutOfRange,
    /// `from` points outside the template folder (or is used without a folder).
    FromOutsideFolder(String),
}

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName { name, reason } => {
                write!(f, "\"{name}\" is not a valid name: {reason}")
            }
            Self::InvalidFileName { file_name, reason } => {
                write!(f, "\"{file_name}\" is not a valid file name: {reason}")
            }
            Self::UnclosedTag => write!(f, "A \"{{{{\" without \"}}}}\"."),
            Self::UnknownPlaceholder(n) => write!(f, "Unknown placeholder \"{n}\"."),
            Self::UnknownDirective(d) => write!(f, "Unknown directive \"{{{{{d}}}}}\"."),
            Self::ElseWithoutIf => write!(f, "{{{{else}}}} without {{{{#if}}}}."),
            Self::EndIfWithoutIf => write!(f, "{{{{/if}}}} without {{{{#if}}}}."),
            Self::IfWithoutEndIf => write!(f, "{{{{#if}}}} without {{{{/if}}}}."),
            Self::NotADirectory(p) => write!(f, "{} is not a folder.", p.display()),
            Self::AlreadyExists(n) => write!(f, "\"{n}\" already exists here."),
            Self::DuplicatePath(n) => write!(f, "The template creates \"{n}\" more than once."),
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::Manifest(m) => write!(f, "Invalid template manifest: {m}"),
            Self::NoFiles => write!(f, "The template has no files."),
            Self::OpenOutOfRange => write!(f, "\"open\" does not name a file of the template."),
            Self::FromOutsideFolder(p) => {
                write!(f, "\"{p}\" is outside the template folder.")
            }
        }
    }
}

impl std::error::Error for TemplateError {}

/// A template folder entry that could not be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadProblem {
    pub path: PathBuf,
    pub error: TemplateError,
}

impl fmt::Display for LoadProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.error)
    }
}
