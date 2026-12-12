//! The packs on disk. Everything here reads or writes files: call it from a thread of its own.
//!
//! ```text
//! <root>/<id>/icons/<name>.svg
//! <root>/<id>/pack.jsonc       { "name": "...", "license": "..." }   (optional)
//! <root>/<id>/mapping.jsonc    function to icon                       (optional)
//! <root>/<id>/LICENSE*                                                (optional)
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::catalog::Download;

/// Larger files are no icons.
const MAX_BYTES: u64 = 256 * 1024;
/// More icons than any pack has; a folder with more is not one.
const MAX_ICONS: usize = 20_000;
/// How deep the icons of a pack may lie.
const DEPTH: usize = 6;
/// Larger downloads are not taken.
const MAX_DOWNLOAD: u64 = 64 * 1024 * 1024;
/// Names of packs the applications themselves bring along.
const RESERVED: [&str; 3] = ["codicons", "kit", "app"];

/// Function to `"pack:icon"`.
pub type Mapping = BTreeMap<String, String>;

/// The first line of a mapping file written here; a file without it was written by hand.
const WRITTEN: &str = "// Written by the settings of the icon mapping.\n";

/// What is known about a pack of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub name: String,
    /// What the pack says about its license, else the name of its license file.
    pub license: Option<String>,
    pub icons: usize,
    /// It has a mapping and can draw the interface.
    pub mapped: bool,
}

/// A pack with its pictures, ready to be registered.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub info: Info,
    /// Name and SVG source.
    pub icons: Vec<(String, String)>,
    /// The mapping file, each target with the name of the pack.
    pub mapping: Option<String>,
}

#[derive(Debug)]
pub enum AddError {
    /// Neither a folder nor a ZIP file.
    NotASource,
    /// There is no SVG file in it.
    NoIcons,
    /// A pack of this name is there already, or it is one of the applications'.
    Exists(String),
    /// `unzip` is missing or could not read the file.
    Unzip(String),
    /// `curl` is missing or could not get the file.
    Download(String),
    /// The downloaded file is not the expected one.
    Checksum,
    Io(io::Error),
}

impl From<io::Error> for AddError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// The folder of the packs, and the files of an application: which pack it chose, and the
/// changes of the user to the mapping.
#[derive(Clone, Debug)]
pub struct Library {
    root: PathBuf,
    config: PathBuf,
}

impl Library {
    /// `config` is the folder of the application with its settings, where `kit_app` looks for
    /// `icons.jsonc`.
    pub fn new(root: PathBuf, config: PathBuf) -> Self {
        Self { root, config }
    }

    /// The file of the chosen pack.
    pub fn choice_file(&self) -> PathBuf {
        self.config.join("iconpack")
    }

    /// The file of the user's changes to the mapping.
    pub fn user_file(&self) -> PathBuf {
        self.config.join("icons.jsonc")
    }

    /// The user's changes; empty if there are none or the file cannot be read.
    pub fn user_mapping(&self) -> Mapping {
        read_object(&self.user_file())
            .into_iter()
            .filter_map(|(function, target)| Some((function, target.as_str()?.to_owned())))
            .collect()
    }

    pub fn save_user_mapping(&self, mapping: &Mapping) -> io::Result<()> {
        write_mapping(&self.user_file(), mapping)
    }

    /// Writes the mapping of a pack. Icons of the pack itself are written without its name, so
    /// that the file still fits after the folder was renamed.
    pub fn save_pack_mapping(&self, id: &str, mapping: &Mapping) -> io::Result<()> {
        check_id(id)?;
        let own = format!("{id}:");
        let short: Mapping = mapping
            .iter()
            .map(|(function, target)| {
                let target = target.strip_prefix(&own).unwrap_or(target);
                (function.clone(), target.to_owned())
            })
            .collect();
        write_mapping(&self.root.join(id).join("mapping.jsonc"), &short)
    }

    /// The folder all applications of the kit share: `<data>/kit-iconpacks`.
    pub fn shared_root() -> Option<PathBuf> {
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
        Some(data.join("kit-iconpacks"))
    }

    /// The packs, sorted by id. What cannot be read is left out.
    pub fn load(&self) -> Vec<Loaded> {
        let mut ids: Vec<String> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|id| !id.starts_with('.') && !RESERVED.contains(&id.as_str()))
            .collect();
        ids.sort();
        ids.iter().filter_map(|id| self.pack(id)).collect()
    }

    fn pack(&self, id: &str) -> Option<Loaded> {
        let folder = self.root.join(id);
        let mut icons = Vec::new();
        for (name, file) in icon_files(&folder.join("icons")) {
            if let Ok(source) = fs::read_to_string(&file)
                && source.contains("<svg")
            {
                icons.push((name, source));
            }
        }
        if icons.is_empty() {
            return None;
        }
        let about = read_object(&folder.join("pack.jsonc"));
        let mapping = read_mapping(&folder.join("mapping.jsonc"), id);
        let text = |key: &str| about.get(key).and_then(Value::as_str).map(str::to_owned);
        let info = Info {
            id: id.to_owned(),
            name: text("name").unwrap_or_else(|| id.to_owned()),
            license: text("license").or_else(|| license_files(&folder).into_iter().next()),
            icons: icons.len(),
            mapped: mapping.is_some(),
        };
        Some(Loaded {
            info,
            icons,
            mapping,
        })
    }

    /// Adds the pack in a folder or a ZIP file. `taken` are the ids of the packs the application
    /// has already.
    pub fn add(&self, source: &Path, taken: &[String]) -> Result<Loaded, AddError> {
        let id = id_of(source).ok_or(AddError::NotASource)?;
        self.check_free(&id, taken)?;
        if source.is_dir() {
            self.install(&id, source, &[])?;
        } else if source
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            let unpacked = self.work_folder("unpack", &id);
            let done = unzip(source, &unpacked).and_then(|()| self.install(&id, &unpacked, &[]));
            // What was unpacked is only a step on the way, whether it worked or not.
            let _ = fs::remove_dir_all(&unpacked);
            done?;
        } else {
            return Err(AddError::NotASource);
        }
        self.pack(&id).ok_or(AddError::NoIcons)
    }

    /// Downloads a pack of the list, checks it and adds it. `taken` as for [`Self::add`].
    pub fn download(&self, pack: &Download, taken: &[String]) -> Result<Loaded, AddError> {
        self.check_free(pack.id, taken)?;
        let work = self.work_folder("get", pack.id);
        let archive = work.join("archive");
        let done = fs::create_dir_all(&work)
            .map_err(AddError::from)
            .and_then(|()| fetch(pack.url, &archive))
            .and_then(|()| self.add_archive(pack, &archive, taken));
        let _ = fs::remove_dir_all(&work);
        done
    }

    /// Adds the pack of the list from its archive, which is checked first.
    pub(crate) fn add_archive(
        &self,
        pack: &Download,
        archive: &Path,
        taken: &[String],
    ) -> Result<Loaded, AddError> {
        self.check_free(pack.id, taken)?;
        if sha256(archive)? != pack.sha256 {
            return Err(AddError::Checksum);
        }
        let unpacked = self.work_folder("unpack", pack.id);
        let done = self.install_download(pack, archive, &unpacked);
        let _ = fs::remove_dir_all(&unpacked);
        done?;
        self.pack(pack.id).ok_or(AddError::NoIcons)
    }

    fn install_download(
        &self,
        pack: &Download,
        archive: &Path,
        unpacked: &Path,
    ) -> Result<(), AddError> {
        if pack.url.ends_with(".zip") {
            unzip(archive, unpacked)?;
        } else {
            untar(archive, unpacked)?;
        }
        let about = serde_json::json!({
            "name": pack.name,
            "license": pack.license,
            "version": pack.version,
        });
        let mut files = vec![("pack.jsonc".to_owned(), about.to_string())];
        // The license of an archive lies at its top, not beside the icons.
        for folder in folders(unpacked, 1) {
            for name in license_files(&folder) {
                if let Ok(text) = fs::read_to_string(folder.join(&name)) {
                    files.push((name, text));
                }
            }
        }
        self.install(pack.id, &unpacked.join(pack.folder), &files)
    }

    fn check_free(&self, id: &str, taken: &[String]) -> Result<(), AddError> {
        if RESERVED.contains(&id) || taken.iter().any(|t| t == id) || self.root.join(id).exists() {
            return Err(AddError::Exists(id.to_owned()));
        }
        fs::create_dir_all(&self.root)?;
        Ok(())
    }

    /// A folder for a step on the way; it starts with a dot and so is no pack.
    fn work_folder(&self, step: &str, id: &str) -> PathBuf {
        let folder = self
            .root
            .join(format!(".{step}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    /// Copies what belongs to a pack from `source` into the library; `files` are written beside
    /// the icons.
    fn install(&self, id: &str, source: &Path, files: &[(String, String)]) -> Result<(), AddError> {
        let icons = icon_files(source);
        if icons.is_empty() {
            return Err(AddError::NoIcons);
        }
        // Built aside and moved into place, so that there is never half a pack.
        let staging = self.work_folder("add", id);
        let copy = || -> io::Result<()> {
            fs::create_dir_all(staging.join("icons"))?;
            for (name, file) in &icons {
                fs::copy(file, staging.join("icons").join(format!("{name}.svg")))?;
            }
            for (name, content) in files {
                fs::write(staging.join(name), content)?;
            }
            // The files about the pack lie beside the icons or a few folders above them.
            for folder in folders(source, 2) {
                for name in ["pack.jsonc", "mapping.jsonc"]
                    .into_iter()
                    .map(str::to_owned)
                    .chain(license_files(&folder))
                {
                    let (from, to) = (folder.join(&name), staging.join(&name));
                    if is_plain_file(&from) && !to.exists() {
                        fs::copy(from, to)?;
                    }
                }
            }
            fs::rename(&staging, self.root.join(id))
        };
        let done = copy();
        if done.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        Ok(done?)
    }

    /// Removes a pack of the user with its files.
    pub fn remove(&self, id: &str) -> io::Result<()> {
        check_id(id)?;
        fs::remove_dir_all(self.root.join(id))
    }

    /// The pack the application chose for its interface.
    pub fn chosen(&self) -> Option<String> {
        let text = fs::read_to_string(self.choice_file()).ok()?;
        Some(text.trim().to_owned()).filter(|id| !id.is_empty())
    }

    /// Keeps which pack was chosen; `None` for the standard icons.
    pub fn choose(&self, id: Option<&str>) -> io::Result<()> {
        fs::create_dir_all(&self.config)?;
        fs::write(self.choice_file(), id.unwrap_or_default())
    }
}

/// The id of the pack in `source`: its file name, small letters, digits and dashes.
fn id_of(source: &Path) -> Option<String> {
    let name = source.file_name()?.to_string_lossy().to_lowercase();
    let name = name.strip_suffix(".zip").unwrap_or(&name);
    let mut id = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    let id = id.trim_end_matches('-').to_owned();
    (!id.is_empty()).then_some(id)
}

/// Only a folder directly in the library: an id is a single name. Folders put there by hand may
/// have any such name.
fn check_id(id: &str) -> io::Result<()> {
    let single = Path::new(id).file_name().is_some_and(|n| n == id) && !id.starts_with('.');
    if single {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidInput, "not a pack"))
    }
}

/// Writes a mapping file, or removes it when nothing is mapped. A file written by hand is kept
/// beside it as `.bak`: its comments would be lost.
fn write_mapping(file: &Path, mapping: &Mapping) -> io::Result<()> {
    match fs::read_to_string(file) {
        Ok(old) if !old.starts_with(WRITTEN) => {
            let mut backup = file.as_os_str().to_owned();
            backup.push(".bak");
            fs::write(backup, old)?;
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        // What cannot be read is not written over.
        Err(e) => return Err(e),
    }
    if mapping.is_empty() {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let text = serde_json::to_string_pretty(mapping).map_err(io::Error::other)?;
    // Moved into place, so that there is never half a file.
    let new = file.with_extension("new");
    fs::write(&new, format!("{WRITTEN}{text}\n"))?;
    fs::rename(new, file)
}

/// A file itself, not a link to one: a link in a pack could point anywhere.
fn is_plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES)
}

/// `folder` and the folders in it, down to `deeper`, the upper ones first. Links are not followed.
fn folders(folder: &Path, deeper: usize) -> Vec<PathBuf> {
    let mut found = vec![folder.to_owned()];
    let mut level = vec![folder.to_owned()];
    for _ in 0..deeper {
        let mut next: Vec<PathBuf> = level
            .iter()
            .flat_map(|f| fs::read_dir(f).into_iter().flatten().flatten())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect();
        next.sort();
        found.extend(next.iter().cloned());
        level = next;
    }
    found
}

/// The SVG files of a pack by name. Of several with one name, the one lying higher wins.
fn icon_files(source: &Path) -> BTreeMap<String, PathBuf> {
    let mut icons = BTreeMap::new();
    for folder in folders(source, DEPTH) {
        let mut files: Vec<PathBuf> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")))
            .filter(|p| is_plain_file(p))
            .collect();
        files.sort();
        for file in files {
            if icons.len() >= MAX_ICONS {
                return icons;
            }
            let name = file.file_stem().map(|s| s.to_string_lossy().into_owned());
            // A colon separates the pack from the icon.
            if let Some(name) = name.filter(|n| !n.contains(':')) {
                icons.entry(name).or_insert(file);
            }
        }
    }
    icons
}

fn license_files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| is_plain_file(&e.path()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            let upper = n.to_uppercase();
            upper.starts_with("LICENSE") || upper.starts_with("LICENCE") || upper == "COPYING"
        })
        .collect();
    names.sort();
    names
}

fn read_object(file: &Path) -> serde_json::Map<String, Value> {
    fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&kit_jsonc::to_json(&text)).ok())
        .unwrap_or_default()
}

/// The mapping of a pack, ready for [`kit_icons`]: a target without a pack is one of this pack.
fn read_mapping(file: &Path, id: &str) -> Option<String> {
    let mapping: serde_json::Map<String, Value> = read_object(file)
        .into_iter()
        .filter_map(|(function, target)| {
            let target = target.as_str()?;
            let target = if target.contains(':') {
                target.to_owned()
            } else {
                format!("{id}:{target}")
            };
            Some((function, Value::String(target)))
        })
        .collect();
    (!mapping.is_empty()).then(|| Value::Object(mapping).to_string())
}

/// Unpacks a ZIP file with the program of the system, which refuses paths that lead outside.
fn unzip(file: &Path, into: &Path) -> Result<(), AddError> {
    let mut unzip = Command::new("unzip");
    unzip.arg("-q").arg("-d").arg(into).arg(file);
    run(unzip).map(drop).map_err(AddError::Unzip)
}

/// Gets a file with the program of the system, over `https` only.
fn fetch(url: &str, into: &Path) -> Result<(), AddError> {
    let mut curl = Command::new("curl");
    // `-q` first: no settings of the user's `.curlrc`.
    curl.args([
        "-q",
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
    ])
    .args(["--connect-timeout", "20", "--max-time", "300"])
    .args(["--max-filesize", &MAX_DOWNLOAD.to_string()])
    .arg("-o")
    .arg(into)
    .arg(url);
    run(curl).map(drop).map_err(AddError::Download)
}

fn sha256(file: &Path) -> Result<String, AddError> {
    let mut sum = Command::new("sha256sum");
    sum.arg("--").arg(file);
    let said = run(sum).map_err(AddError::Download)?;
    Ok(said.split_whitespace().next().unwrap_or("").to_owned())
}

fn untar(file: &Path, into: &Path) -> Result<(), AddError> {
    fs::create_dir_all(into)?;
    let mut tar = Command::new("tar");
    tar.args(["--no-same-owner", "--no-same-permissions", "-xzf"])
        .arg(file)
        .arg("-C")
        .arg(into);
    run(tar).map(drop).map_err(AddError::Unzip)
}

/// What the program wrote, or the first line of why it failed.
fn run(mut command: Command) -> Result<String, String> {
    let output = command.output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let said = String::from_utf8_lossy(&output.stderr);
        Err(said.lines().next().unwrap_or("").to_owned())
    }
}
