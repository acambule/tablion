//! The functions that Tablion leaves to other programs, and the providers it brings. Archives
//! come first: packing and unpacking are done by Ark (or whatever the user sets up), not by
//! Tablion. The mechanism (providers, commands, the user's choice) is `kit-tools`; this module
//! only says which functions Tablion needs and how Ark does them.
//!
//! Looking for a program and running it are file and process access: call [`Tools::available`]
//! and [`Tools::run`] from a task.

use std::collections::BTreeSet;
use std::ffi::OsString;

pub use kit_tools::Config;
use kit_tools::{Chosen, Provider, Registry, Resolution};
pub use kit_tools::{ConfigStore, Finished, RunError, TemplateError, Value};

pub const EXTRACT_HERE: &str = "archive.extractHere";
pub const EXTRACT_TO: &str = "archive.extractTo";
pub const COMPRESS: &str = "archive.compress";
pub const COMPRESS_ZIP: &str = "archive.compressZip";
pub const COMPRESS_TAR_GZ: &str = "archive.compressTarGz";

/// Every function of the archive group; the commands of the same names run them.
pub const ARCHIVE: [&str; 5] = [
    EXTRACT_HERE,
    EXTRACT_TO,
    COMPRESS,
    COMPRESS_ZIP,
    COMPRESS_TAR_GZ,
];

/// Whether a function takes archives (it unpacks), as opposed to any files (it packs).
pub fn extracts(capability: &str) -> bool {
    matches!(capability, EXTRACT_HERE | EXTRACT_TO)
}

const ARCHIVE_ENDINGS: &[&str] = &[
    ".zip",
    ".tar",
    ".tar.gz",
    ".tgz",
    ".tar.bz2",
    ".tbz2",
    ".tbz",
    ".tar.xz",
    ".txz",
    ".tar.zst",
    ".tzst",
    ".tar.lz",
    ".tar.lzma",
    ".gz",
    ".bz2",
    ".xz",
    ".zst",
    ".7z",
    ".rar",
    ".jar",
    ".war",
    ".cab",
    ".iso",
    ".cpio",
    ".ar",
    ".lha",
    ".lzh",
];

/// Whether the name looks like an archive (by its ending: the window thread must not open files).
pub fn is_archive_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    ARCHIVE_ENDINGS
        .iter()
        .any(|end| lower.len() > end.len() && lower.ends_with(end))
}

fn command(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// The providers that come with Tablion.
pub fn builtin_providers() -> Vec<Provider> {
    let ark = |items: &[&str]| {
        let mut line = vec!["ark"];
        line.extend_from_slice(items);
        line.push("{files}");
        command(&line)
    };
    vec![Provider {
        id: "ark".into(),
        name: "Ark".into(),
        program: "ark".into(),
        commands: [
            (
                EXTRACT_HERE,
                ark(&["--batch", "--autodestination", "--autosubfolder"]),
            ),
            // Ark asks for the folder itself, so Tablion needs no folder dialog for this.
            (EXTRACT_TO, ark(&["--batch", "--dialog"])),
            (COMPRESS, ark(&["--add", "--changetofirstpath"])),
            (
                COMPRESS_ZIP,
                ark(&[
                    "--batch",
                    "--add",
                    "--autofilename",
                    "zip",
                    "--changetofirstpath",
                ]),
            ),
            (
                COMPRESS_TAR_GZ,
                ark(&[
                    "--batch",
                    "--add",
                    "--autofilename",
                    "tar.gz",
                    "--changetofirstpath",
                ]),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect(),
    }]
}

/// Why a function could not be carried out.
#[derive(Debug)]
pub enum ToolError {
    /// No provider offers it, or none is installed.
    NoProvider,
    /// The provider the user chose is not installed.
    NotInstalled { provider: String, program: String },
    /// The command of the provider cannot be filled in.
    Template(TemplateError),
    /// The program did not start.
    Run(RunError),
}

/// A program that ran.
#[derive(Debug)]
pub struct Done {
    /// The name of the provider.
    pub provider: String,
    pub finished: Finished,
}

/// The providers and the choices of the user.
#[derive(Debug, Clone)]
pub struct Tools {
    registry: Registry,
    path: OsString,
}

impl Tools {
    /// The built-in providers changed by what the user set up, looking for programs in `PATH`.
    pub fn new(config: &Config) -> Self {
        Self::with_path(config, std::env::var_os("PATH").unwrap_or_default())
    }

    pub fn with_path(config: &Config, path: OsString) -> Self {
        Self {
            registry: Registry::new(builtin_providers(), config),
            path,
        }
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    fn installed(&self) -> impl Fn(&str) -> bool + '_ {
        |program| kit_tools::find_program(program, &self.path).is_some()
    }

    /// The functions of the archive group that some installed provider can carry out.
    pub fn available(&self) -> BTreeSet<String> {
        let installed = self.installed();
        ARCHIVE
            .iter()
            .filter(|c| matches!(self.registry.resolve(c, &installed), Resolution::Ready(_)))
            .map(|c| (*c).to_owned())
            .collect()
    }

    /// Carries out a function and waits for the program.
    pub fn run(&self, capability: &str, values: &[(&str, Value)]) -> Result<Done, ToolError> {
        let installed = self.installed();
        let Chosen { name, template, .. } = match self.registry.resolve(capability, &installed) {
            Resolution::Ready(chosen) => chosen,
            Resolution::NotInstalled { provider, program } => {
                return Err(ToolError::NotInstalled { provider, program });
            }
            Resolution::NoProvider => return Err(ToolError::NoProvider),
        };
        let mut argv = kit_tools::expand(&template, values).map_err(ToolError::Template)?;
        // The program found in our search path is the one that was announced as installed.
        if let Some(first) = argv.first_mut()
            && !first.as_encoded_bytes().contains(&b'/')
            && let Some(found) = first
                .to_str()
                .and_then(|name| kit_tools::find_program(name, &self.path))
        {
            *first = found.into_os_string();
        }
        let finished = kit_tools::run(&argv).map_err(ToolError::Run)?;
        Ok(Done {
            provider: name,
            finished,
        })
    }
}
