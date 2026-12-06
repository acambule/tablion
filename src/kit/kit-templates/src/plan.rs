//! Planning and creating the files of a template.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::Template;
use crate::error::TemplateError;
use crate::name::validate_name;
use crate::render::{Vars, render};

/// A file that is going to be created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub path: PathBuf,
    pub content: String,
}

/// Computes and checks what would be created. `name` (trimmed, validated with
/// [`validate_name`]) is always available as the placeholder `{{name}}` and overrides a
/// caller value of the same name; `vars` supplies all other values (a date, for example: the crate
/// never reads the clock). Every component of a rendered file name is validated; `/` and `\`
/// in file names separate sub-folders. Existing files are an error.
pub fn plan(
    template: &Template,
    dir: &Path,
    name: &str,
    vars: &Vars,
) -> Result<Vec<Planned>, TemplateError> {
    let name = name.trim();
    validate_name(name).map_err(|reason| TemplateError::InvalidName {
        name: name.to_owned(),
        reason,
    })?;
    if !dir.is_dir() {
        return Err(TemplateError::NotADirectory(dir.to_owned()));
    }
    let mut vars = vars.clone();
    vars.insert("name".to_owned(), name.to_owned());
    let mut out: Vec<Planned> = Vec::new();
    let mut seen = HashSet::new();
    for file in &template.files {
        let file_name = render(&file.name, &vars)?.replace('\\', "/");
        let parts: Vec<&str> = file_name.split('/').collect();
        for part in &parts {
            validate_name(part).map_err(|reason| TemplateError::InvalidFileName {
                file_name: file_name.clone(),
                reason,
            })?;
        }
        let mut path = dir.to_owned();
        path.extend(&parts);
        if path.exists() {
            return Err(TemplateError::AlreadyExists(file_name));
        }
        if !seen.insert(path.clone()) {
            return Err(TemplateError::DuplicatePath(file_name));
        }
        out.push(Planned {
            path,
            content: render(&file.content, &vars)?,
        });
    }
    Ok(out)
}

fn io(path: &Path, e: &std::io::Error) -> TemplateError {
    TemplateError::Io {
        path: path.to_owned(),
        message: e.to_string(),
    }
}

/// Writes the files, creating missing folders. Existing files are never overwritten. If one
/// file fails, the files written so far and the folders created for them are removed again.
pub fn create(planned: &[Planned]) -> Result<(), TemplateError> {
    use std::io::Write as _;
    let mut done: Vec<&Path> = Vec::new();
    let mut made_dirs: Vec<PathBuf> = Vec::new();
    let undo = |done: &[&Path], dirs: &[PathBuf]| {
        for d in done {
            let _ = std::fs::remove_file(d);
        }
        for d in dirs.iter().rev() {
            let _ = std::fs::remove_dir(d);
        }
    };
    for p in planned {
        if let Some(parent) = p.path.parent() {
            let mut missing: Vec<PathBuf> = parent
                .ancestors()
                .take_while(|a| !a.exists())
                .map(Path::to_owned)
                .collect();
            missing.reverse();
            if let Err(e) = std::fs::create_dir_all(parent) {
                undo(&done, &made_dirs);
                return Err(io(parent, &e));
            }
            made_dirs.extend(missing);
        }
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&p.path)
        {
            Ok(f) => f,
            Err(e) => {
                undo(&done, &made_dirs);
                return Err(if e.kind() == std::io::ErrorKind::AlreadyExists {
                    TemplateError::AlreadyExists(p.path.display().to_string())
                } else {
                    io(&p.path, &e)
                });
            }
        };
        done.push(&p.path);
        if let Err(e) = file.write_all(p.content.as_bytes()) {
            undo(&done, &made_dirs);
            return Err(io(&p.path, &e));
        }
    }
    Ok(())
}
