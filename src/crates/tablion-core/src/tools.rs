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
use kit_tools::{Chosen, Registry};
pub use kit_tools::{
    ConfigStore, Finished, Origin, Provider, ProviderInfo, Resolution, RunError, TemplateError,
    Value,
};

pub const EXTRACT_HERE: &str = "archive.extractHere";
pub const EXTRACT_TO: &str = "archive.extractTo";
pub const COMPRESS: &str = "archive.compress";
pub const COMPRESS_ZIP: &str = "archive.compressZip";
pub const COMPRESS_TAR_GZ: &str = "archive.compressTarGz";

/// Asks the user for an existing file: the program shows its window and prints the choice.
pub const DIALOG_OPEN: &str = "dialog.openFile";
/// Asks the user for the name of a file to write.
pub const DIALOG_SAVE: &str = "dialog.saveFile";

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
    // The file dialogs print the chosen path and exit with 1 when the user gives up. `{start}` is
    // a folder or a file to start from, `{title}` the title of the window.
    let kdialog = |mode: &str| {
        command(&[
            "kdialog",
            "--title",
            "{title}",
            mode,
            "{start}",
            "*.json|JSON (*.json)",
        ])
    };
    let zenity = |save: bool| {
        let mut line = vec![
            "zenity",
            "--file-selection",
            "--title={title}",
            "--filename={start}",
            "--file-filter=JSON | *.json",
        ];
        if save {
            line.extend(["--save", "--confirm-overwrite"]);
        }
        command(&line)
    };
    let dialogs = |id: &str, name: &str, open: Vec<String>, save: Vec<String>| Provider {
        id: id.into(),
        name: name.into(),
        program: id.into(),
        commands: [(DIALOG_OPEN, open), (DIALOG_SAVE, save)]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    };
    vec![
        Provider {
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
        },
        dialogs(
            "kdialog",
            "KDialog",
            kdialog("--getopenfilename"),
            kdialog("--getsavefilename"),
        ),
        dialogs("zenity", "Zenity", zenity(false), zenity(true)),
    ]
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

    /// Which programs of the providers are installed (for the page of the settings). Looks at the
    /// file system: call it from a task.
    pub fn installed_programs(&self) -> std::collections::BTreeMap<String, bool> {
        let installed = self.installed();
        self.registry
            .providers()
            .iter()
            .map(|info| {
                (
                    info.provider.program.clone(),
                    installed(&info.provider.program),
                )
            })
            .collect()
    }

    /// Whether some installed program can show a file dialog.
    pub fn can_choose_file(&self) -> bool {
        let installed = self.installed();
        [DIALOG_OPEN, DIALOG_SAVE]
            .iter()
            .all(|c| matches!(self.registry.resolve(c, &installed), Resolution::Ready(_)))
    }

    /// Lets the user choose a file (`DIALOG_OPEN`) or a name to write (`DIALOG_SAVE`) in the
    /// window of an installed program, starting at `start`. `None` if the user gave up. Waits
    /// until the window is closed: call it from a task.
    pub fn choose_file(
        &self,
        capability: &str,
        start: &std::path::Path,
        title: &str,
    ) -> Result<Option<std::path::PathBuf>, ToolError> {
        let done = self.run(
            capability,
            &[
                ("start", Value::Path(start.to_owned())),
                ("title", Value::Text(title.to_owned())),
            ],
        )?;
        let chosen = done.finished.stdout.lines().next().unwrap_or_default();
        Ok((done.finished.success() && !chosen.is_empty()).then(|| chosen.into()))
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
