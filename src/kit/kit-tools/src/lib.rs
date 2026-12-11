//! Functions that an application does not carry out itself but hands to another program.
//!
//! * A **capability** is a name the application chooses (`archive.extractHere`). The kit does not
//!   know any; the application decides what it needs.
//! * A **provider** is a program with a command for some capabilities ([`Provider`]). The
//!   application brings the built-in ones; the user may change them or add their own
//!   ([`Config`], kept in a file that is never overwritten with defaults).
//! * A command is a **list of arguments**, never text for a shell ([`expand`]): a file name with
//!   spaces, quotes or odd bytes stays one argument and cannot start another program.
//! * [`Registry::resolve`] says which provider is used for a capability: the one the user chose,
//!   or the first that is installed.
//! * [`run`] starts the command, waits and reports the exit code and what the program said on its
//!   error output.
//!
//! Looking for programs and running them is process and file access: call it from a task.

mod config;
mod provider;
mod run;
mod template;

pub use config::{Config, ConfigError, ConfigStore, VERSION};
pub use provider::{Chosen, Origin, Provider, ProviderInfo, Registry, Resolution};
pub use run::{Finished, RunError, find_program, run};
pub use template::{TemplateError, Value, expand, placeholders};

#[cfg(test)]
mod tests;
