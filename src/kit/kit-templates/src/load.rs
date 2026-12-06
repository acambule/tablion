//! Loading templates from folders.

use std::path::{Component, Path};

use serde::Deserialize;

use crate::error::{LoadProblem, TemplateError};
use crate::{Source, Template, TemplateFile};

/// File name of the manifest inside a template folder (JSON, comments allowed).
pub const MANIFEST_FILE: &str = "template.json";

#[derive(Deserialize)]
struct Manifest {
    name: String,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    open: usize,
    files: Vec<ManifestFile>,
}

#[derive(Deserialize)]
struct ManifestFile {
    /// Name of the created file, with placeholders.
    name: String,
    /// File with the content next to the manifest.
    #[serde(default)]
    from: Option<String>,
    /// Inline content (alternative to `from`).
    #[serde(default)]
    content: Option<String>,
}

impl Template {
    /// Parses a manifest (JSON or JSONC). `folder` is where `from` files are read from; without
    /// it, `from` is an error and only inline `content` works. A file without `from` and
    /// `content` is empty.
    pub fn from_json(
        id: &str,
        text: &str,
        source: Source,
        folder: Option<&Path>,
    ) -> Result<Template, TemplateError> {
        let m: Manifest = serde_json::from_str(&kit_jsonc::to_json(text))
            .map_err(|e| TemplateError::Manifest(e.to_string()))?;
        if m.files.is_empty() {
            return Err(TemplateError::NoFiles);
        }
        if m.open >= m.files.len() {
            return Err(TemplateError::OpenOutOfRange);
        }
        let mut files = Vec::new();
        for f in m.files {
            let content = match (&f.from, f.content) {
                (Some(from), _) => {
                    let outside = Path::new(from)
                        .components()
                        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir));
                    let Some(folder) = folder.filter(|_| !outside) else {
                        return Err(TemplateError::FromOutsideFolder(from.clone()));
                    };
                    let p = folder.join(from);
                    std::fs::read_to_string(&p).map_err(|e| TemplateError::Io {
                        path: p,
                        message: e.to_string(),
                    })?
                }
                (None, Some(c)) => c,
                (None, None) => String::new(),
            };
            files.push(TemplateFile {
                name: f.name,
                content,
            });
        }
        Ok(Template {
            id: id.to_owned(),
            name: m.name,
            group: m.group.unwrap_or_else(|| "Custom".to_owned()),
            description: m.description,
            icon: m.icon.unwrap_or_default(),
            files,
            open: m.open,
            source,
        })
    }
}

/// Reads the templates of a folder: every subfolder with a `template.json` is a template whose
/// id is the folder name. Broken entries are reported next to the result; valid ones are
/// loaded anyway. A missing folder yields nothing.
pub fn load_dir(dir: &Path, source: Source) -> (Vec<Template>, Vec<LoadProblem>) {
    let mut templates = Vec::new();
    let mut problems = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (templates, problems);
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let folder = e.path();
        let manifest = folder.join(MANIFEST_FILE);
        if !manifest.is_file() {
            continue;
        }
        let id = e.file_name().to_string_lossy().into_owned();
        let result = std::fs::read_to_string(&manifest)
            .map_err(|err| TemplateError::Io {
                path: manifest.clone(),
                message: err.to_string(),
            })
            .and_then(|text| Template::from_json(&id, &text, source, Some(&folder)));
        match result {
            Ok(t) => templates.push(t),
            Err(error) => problems.push(LoadProblem {
                path: manifest,
                error,
            }),
        }
    }
    (templates, problems)
}
