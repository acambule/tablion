//! Tasks around the project itself, run with `cargo xtask <task>`.
//!
//! * `init --id note-app --name "Note App"` gives this copy of the template its identity.
//! * `new <folder> --id note-app --name "Note App"` copies the template into a new folder and
//!   does the same there.
//!
//! * `kit status|add|update` compares the crates in `kit/` with a central crate library and
//!   copies from it (see `library.rs`).
//!
//! * `licenses` collects the license texts of everything the program contains into
//!   `packaging/THIRD-PARTY-LICENSES.txt` (see `licenses.rs`).
//!
//! Only the application gets a name. The crates in `kit/` are copied as they are, so that they
//! can later be compared with newer versions.

mod library;
mod licenses;
mod sweep;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage:
  cargo xtask init --id <technical-name> --name <\"Display Name\">
  cargo xtask new <folder> --id <technical-name> --name <\"Display Name\">
  cargo xtask kit status [--library <folder>]
  cargo xtask kit add <crate>... [--library <folder>]
  cargo xtask kit update [<crate>...] [--force] [--library <folder>]
  cargo xtask kit remove <crate>... [--force]
  cargo xtask licenses
  cargo xtask sweep [--dry-run]";

/// What is never copied into a new project.
const SKIP: &[&str] = &["dist", "target", ".git", library::PLACE];

/// README.md and CLAUDE.md of a new application.
const README: &str = include_str!("../templates/README.md");
const GUIDE: &str = include_str!("../templates/CLAUDE.md");

#[derive(Debug, PartialEq, Eq)]
struct Names {
    id: String,
    name: String,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lies inside the project");
    match run(root, &args) {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(root: &Path, args: &[String]) -> Result<String, String> {
    match args.first().map(String::as_str) {
        Some("init") => {
            let names = names(&args[1..])?;
            init(root, &names)?;
            // For a folder copied by hand: note the crates as they came.
            if !root.join(library::LOCK).exists() {
                library::note_all(root)?;
            }
            Ok(format!(
                "This project is now \"{}\" ({}).",
                names.name, names.id
            ))
        }
        Some("new") => {
            let folder = args.get(1).filter(|a| !a.starts_with("--")).ok_or(USAGE)?;
            let names = names(&args[2..])?;
            // A relative folder counts from where the command was typed.
            let target = std::path::absolute(folder).map_err(|e| e.to_string())?;
            create(root, &target, &names)?;
            Ok(format!(
                "Created \"{}\" in {}.\nNext: cd there, `git init`, `cargo run`.",
                names.name,
                target.display()
            ))
        }
        Some("kit") => library::run(root, &args[1..]),
        Some("licenses") => licenses::run(root, &args[1..]),
        Some("sweep") => sweep::run(root, &args[1..]),
        _ => Err(USAGE.to_owned()),
    }
}

fn names(args: &[String]) -> Result<Names, String> {
    let mut id = None;
    let mut name = None;
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let slot = match flag.as_str() {
            "--id" => &mut id,
            "--name" => &mut name,
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        };
        *slot = Some(rest.next().ok_or(USAGE)?.clone());
    }
    let (Some(id), Some(name)) = (id, name) else {
        return Err(USAGE.to_owned());
    };
    check_id(&id)?;
    let name = name.trim().to_owned();
    if name.is_empty()
        || name
            .chars()
            .any(|c| c.is_control() || c == '"' || c == '\\')
    {
        return Err(
            "the name must not be empty or contain quotes, backslashes or line breaks".into(),
        );
    }
    Ok(Names { id, name })
}

/// The technical name becomes a program name and a folder name.
fn check_id(id: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    let starts = id.starts_with(|c: char| c.is_ascii_lowercase());
    if !starts || !id.chars().all(allowed) || id.ends_with('-') {
        return Err(format!(
            "\"{id}\" is not a technical name: lower case letters, digits and \"-\", starting with a letter"
        ));
    }
    if id == "xtask" || id.starts_with("kit-") || id == "test" {
        return Err(format!("\"{id}\" is reserved"));
    }
    Ok(())
}

/// The program name as it stands in `app/Cargo.toml`.
fn program_name(manifest: &str) -> Option<&str> {
    let after = manifest.split_once("[[bin]]")?.1;
    let line = after.lines().find(|l| l.trim_start().starts_with("name"))?;
    line.split('"').nth(1)
}

fn init(root: &Path, names: &Names) -> Result<(), String> {
    let manifest_path = root.join("app/Cargo.toml");
    let manifest = read(&manifest_path)?;
    let old = program_name(&manifest)
        .ok_or("app/Cargo.toml has no [[bin]] name")?
        .to_owned();
    let manifest = manifest.replacen(
        &format!("[[bin]]\nname = \"{old}\""),
        &format!("[[bin]]\nname = \"{}\"", names.id),
        1,
    );
    write(&manifest_path, &manifest)?;

    let identity_path = root.join("app/src/identity.rs");
    let identity = read(&identity_path)?;
    let old_name = field(&identity, "name")
        .ok_or("app/src/identity.rs has no line for name")?
        .to_owned();
    let identity = set_field(&identity, "id", &names.id)?;
    let identity = set_field(&identity, "name", &names.name)?;
    write(&identity_path, &identity)?;

    // The debug configurations of the editor name the program.
    let launch_path = root.join(".vscode/launch.json");
    if launch_path.is_file() {
        let launch = read(&launch_path)?
            .replace(&format!("--bin={old}\""), &format!("--bin={}\"", names.id))
            .replace(
                &format!("\"name\": \"{old}\", \"kind\""),
                &format!("\"name\": \"{}\", \"kind\"", names.id),
            );
        write(&launch_path, &launch)?;
    }

    document(&root.join("README.md"), README, &old_name, &names.name)?;
    document(&root.join("CLAUDE.md"), GUIDE, &old_name, &names.name)?;
    Ok(())
}

/// Gives a document of the project the application's name. The template's own text is replaced
/// by the one for applications; in a later text only the old name is exchanged where it starts
/// the title or the introduction, so that what was written in the project stays.
fn document(path: &Path, fresh: &str, old: &str, new: &str) -> Result<(), String> {
    if !path.is_file() {
        return Ok(());
    }
    let text = read(path)?;
    let of_template = text
        .lines()
        .any(|l| l == "# Rust Crate Kit" || l.starts_with("Rust Crate Kit: "));
    let text = if of_template {
        fresh.replace("{name}", new)
    } else {
        text.split_inclusive('\n')
            .map(|line| {
                if line.trim_end() == format!("# {old}") {
                    line.replacen(old, new, 1)
                } else if let Some(rest) = line.strip_prefix(&format!("{old}: ")) {
                    format!("{new}: {rest}")
                } else {
                    line.to_owned()
                }
            })
            .collect()
    };
    write(path, &text)
}

/// The text of the line `    <field>: "…",`.
fn field<'a>(source: &'a str, field: &str) -> Option<&'a str> {
    let start = format!("    {field}: \"");
    source
        .lines()
        .find_map(|line| line.strip_prefix(&start)?.strip_suffix("\","))
}

/// Replaces the text of the line `    <field>: "…",`.
fn set_field(source: &str, field: &str, value: &str) -> Result<String, String> {
    let start = format!("    {field}: \"");
    let mut found = false;
    let lines: Vec<String> = source
        .lines()
        .map(|line| {
            if line.starts_with(&start) {
                found = true;
                format!("{start}{value}\",")
            } else {
                line.to_owned()
            }
        })
        .collect();
    if !found {
        return Err(format!("app/src/identity.rs has no line for {field}"));
    }
    Ok(lines.join("\n") + "\n")
}

fn create(root: &Path, target: &Path, names: &Names) -> Result<(), String> {
    if target.starts_with(root) {
        return Err("the new project must lie outside the template".into());
    }
    let occupied = std::fs::read_dir(target).is_ok_and(|mut d| d.next().is_some());
    if occupied || target.is_file() {
        return Err(format!("{} exists and is not empty", target.display()));
    }
    copy(root, target)?;
    init(target, names)?;
    library::note_all(target)?;
    // The new project takes later versions from where it came from.
    library::remember(target, root)
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let entries = std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if SKIP.iter().any(|s| name == *s) {
            continue;
        }
        let (source, target): (PathBuf, PathBuf) = (entry.path(), to.join(&name));
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy(&source, &target)?;
        } else {
            std::fs::copy(&source, &target).map_err(|e| format!("{}: {e}", source.display()))?;
        }
    }
    Ok(())
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    // Only for the template: here the workspace lies in `src/`, and `.vscode`, `README.md` and
    // `LICENSE` lie one folder above it, where this test does not look.
    #[test]
    #[ignore = "expects the layout of the template"]
    fn a_new_project_gets_its_names_and_keeps_the_kit() {
        let dir = temp("new");
        let names = Names {
            id: "note-app".into(),
            name: "Note App".into(),
        };
        create(template(), &dir, &names).unwrap();
        let manifest = read(&dir.join("app/Cargo.toml")).unwrap();
        assert_eq!(program_name(&manifest), Some("note-app"));
        let identity = read(&dir.join("app/src/identity.rs")).unwrap();
        assert!(identity.contains("id: \"note-app\",") && identity.contains("name: \"Note App\","));
        let launch = read(&dir.join(".vscode/launch.json")).unwrap();
        assert!(launch.contains("--bin=note-app\""), "{launch}");
        assert!(!dir.join("dist").exists());
        for file in ["README.md", "CLAUDE.md"] {
            let text = read(&dir.join(file)).unwrap();
            assert!(
                text.contains("Note App") && !text.contains("{name}"),
                "{text}"
            );
        }
        assert!(dir.join("LICENSE").is_file() && dir.join("THIRD-PARTY.md").is_file());
        let readme = dir.join("README.md");
        let own = read(&readme).unwrap() + "\nWritten in the project.\n";
        write(&readme, &own).unwrap();
        assert_eq!(
            read(&dir.join("kit/kit-app/src/lib.rs")).unwrap(),
            read(&template().join("kit/kit-app/src/lib.rs")).unwrap()
        );
        // Renaming again works from the new name.
        let again = Names {
            id: "other".into(),
            name: "Other".into(),
        };
        init(&dir, &again).unwrap();
        let manifest = read(&dir.join("app/Cargo.toml")).unwrap();
        assert_eq!(program_name(&manifest), Some("other"));
        let text = read(&readme).unwrap();
        assert!(text.starts_with("# Other\n") && text.ends_with("Written in the project.\n"));
        assert!(read(&dir.join("CLAUDE.md")).unwrap().contains("\nOther: "));
        assert!(
            create(template(), &dir, &names).is_err(),
            "not into a used folder"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unusable_names_are_refused() {
        for id in [
            "", "Note", "1note", "note app", "note-", "kit-x", "xtask", "../x",
        ] {
            assert!(check_id(id).is_err(), "{id}");
        }
        assert!(check_id("note-app2").is_ok());
        assert!(names(&args(&["--id", "a", "--name", "say \"hi\""])).is_err());
        assert!(names(&args(&["--id", "a"])).is_err());
        assert!(run(template(), &args(&["unknown"])).is_err());
    }

    #[test]
    fn a_project_inside_the_template_is_refused() {
        let names = Names {
            id: "a".into(),
            name: "A".into(),
        };
        assert!(create(template(), &template().join("inside"), &names).is_err());
    }
}
