//! `cargo xtask licenses`: collects the license texts of everything that ends up in the program
//! (the Rust libraries it links, the icons and the fonts) into one file, `packaging/THIRD-PARTY-
//! LICENSES.txt`, which the package carries. The libraries are the normal (not build or dev)
//! dependencies of the application on Linux; each one's own license files are taken from its
//! source folder. Texts that are the same are written once, with the list of crates that share it.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// A crate whose package carries no license text. Listed at the top of the file and in the output
/// of the task, so that it is seen.
struct Bare {
    name: String,
    version: String,
    license: String,
    repository: String,
}

pub fn run(root: &Path, _args: &[String]) -> Result<String, String> {
    let output = Command::new("cargo")
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--filter-platform",
            "x86_64-unknown-linux-gnu",
        ])
        .current_dir(root)
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let meta: Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let used = used_packages(&meta, "app").ok_or("the application is not in the metadata")?;

    // text -> the crates it belongs to
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut bare = Vec::new();
    let mut count = 0;
    for package in meta["packages"].as_array().into_iter().flatten() {
        let id = package["id"].as_str().unwrap_or_default();
        // Only what comes from a registry; the crates of the project are the project's own.
        if !used.contains(&id) || package["source"].is_null() {
            continue;
        }
        count += 1;
        let name = package["name"].as_str().unwrap_or_default();
        let version = package["version"].as_str().unwrap_or_default();
        let license = package["license"].as_str().unwrap_or("(none given)");
        let dir = package["manifest_path"]
            .as_str()
            .and_then(|p| Path::new(p).parent())
            .ok_or("a package without a folder")?;
        let files = license_files(dir);
        if files.is_empty() {
            bare.push(Bare {
                name: name.to_owned(),
                version: version.to_owned(),
                license: license.to_owned(),
                repository: package["repository"].as_str().unwrap_or("-").to_owned(),
            });
        }
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let who = format!("{name} {version} ({license})");
            let list = texts.entry(normalize(&text)).or_default();
            if !list.contains(&who) {
                list.push(who);
            }
        }
    }

    let mut out = String::new();
    out.push_str(
        "Licenses of the components that Tablion brings along\n\
         ====================================================\n\n\
         Tablion itself is under the European Union Public Licence 1.2 (see LICENSE).\n\
         The parts below come from others and are under their own licenses. Each text is\n\
         given once, with the components it belongs to.\n\n",
    );
    out.push_str(&assets(root)?);
    if !bare.is_empty() {
        out.push_str("\nComponents whose package has no license text of its own\n");
        out.push_str("---------------------------------------------------------\n");
        out.push_str(
            "Their packages carry no copy of the text; they name their license in the manifest.\n\
             The license texts (MIT, Apache-2.0) are given below as other components bring\n\
             them; the copyright notice of each is in its repository:\n\n",
        );
        for b in &bare {
            let _ = writeln!(
                out,
                "  {} {} ({}) {}",
                b.name, b.version, b.license, b.repository
            );
        }
    }
    for (text, who) in &texts {
        out.push_str("\n\n================================================================\n");
        for w in who {
            let _ = writeln!(out, "{w}");
        }
        out.push_str("----------------------------------------------------------------\n");
        out.push_str(text);
        out.push('\n');
    }
    let target = root
        .parent()
        .ok_or("the project has no parent folder")?
        .join("packaging")
        .join("THIRD-PARTY-LICENSES.txt");
    std::fs::write(&target, &out).map_err(|e| format!("{}: {e}", target.display()))?;
    Ok(format!(
        "{}: {count} libraries, {} different texts, {} without a text of their own.",
        target.display(),
        texts.len(),
        bare.len()
    ))
}

/// The ids of the packages the application needs to run (normal dependencies, transitively).
fn used_packages<'a>(meta: &'a Value, root_name: &str) -> Option<Vec<&'a str>> {
    let root = meta["packages"]
        .as_array()?
        .iter()
        .find(|p| p["name"] == root_name && p["source"].is_null())?["id"]
        .as_str()?;
    let nodes: BTreeMap<&str, &Value> = meta["resolve"]["nodes"]
        .as_array()?
        .iter()
        .filter_map(|n| Some((n["id"].as_str()?, n)))
        .collect();
    let mut seen = vec![root];
    let mut todo = vec![root];
    while let Some(id) = todo.pop() {
        for dep in nodes.get(id)?["deps"].as_array().into_iter().flatten() {
            // A dependency counts if it is a normal one for some kind of use.
            let normal = dep["dep_kinds"]
                .as_array()
                .is_some_and(|k| k.iter().any(|k| k["kind"].is_null()));
            let Some(dep_id) = dep["pkg"].as_str() else {
                continue;
            };
            if normal && !seen.contains(&dep_id) {
                seen.push(dep_id);
                todo.push(dep_id);
            }
        }
    }
    Some(seen)
}

/// The files of a package that are license texts: in its folder and in a `fonts` folder.
fn license_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for folder in [dir.to_path_buf(), dir.join("fonts")] {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = name.to_lowercase();
            let (stem, ext) = lower.rsplit_once('.').unwrap_or((&lower, ""));
            let plain = matches!(ext, "" | "txt" | "md");
            let is_license = ["license", "licence", "copying", "notice", "unlicense"]
                .iter()
                .any(|w| stem.contains(w))
                || matches!(stem, "ofl" | "ufl");
            // A font's own text lies next to it in `fonts/` (Hack-Regular.txt).
            let font_text = folder.ends_with("fonts") && ext == "txt";
            if path.is_file() && plain && (is_license || font_text) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Line ends and trailing space do not make a text another one.
fn normalize(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim().to_owned()
}

/// The icons of the application and the texts that go with them.
fn assets(root: &Path) -> Result<String, String> {
    let folder = root
        .join("kit")
        .join("kit-icons")
        .join("packs")
        .join("codicons");
    let read = |name: &str| {
        std::fs::read_to_string(folder.join(name))
            .map(|t| normalize(&t))
            .map_err(|e| format!("{}: {e}", folder.join(name).display()))
    };
    let mut out = String::new();
    out.push_str("Icons (Codicons, Microsoft Corporation)\n");
    out.push_str("----------------------------------------\n");
    out.push_str(
        "The icons are for the most part from https://github.com/microsoft/vscode-codicons.\n",
    );
    out.push_str("The icons: Creative Commons Attribution 4.0 International. The code: MIT.\n");
    out.push_str("The icons of the places in the sidebar and a few more are own drawings of the project.\n\n");
    out.push_str(&read("LICENSE")?);
    out.push_str("\n\n");
    out.push_str(&read("LICENSE-CODE")?);
    out.push('\n');
    Ok(out)
}
