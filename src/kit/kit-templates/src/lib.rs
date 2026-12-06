//! Templates for creating new files: structure, placeholders, loading from folders and creating.
//! The crate knows no language or project type; templates and placeholder values come from the
//! application.

mod error;
mod load;
mod name;
mod plan;
mod render;

use std::path::Path;

pub use error::{LoadProblem, NameError, TemplateError};
pub use load::{MANIFEST_FILE, load_dir};
pub use name::{MAX_NAME_BYTES, validate_name};
pub use plan::{Planned, create, plan};
pub use render::{Vars, render};

/// Where a template comes from (later sources override earlier ones with the same id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Builtin,
    User,
    Project,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Builtin => "built-in",
            Self::User => "user",
            Self::Project => "project",
        }
    }
}

/// One file of a template: name and content, both with placeholders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateFile {
    /// May contain `/` to create sub-folders.
    pub name: String,
    pub content: String,
}

/// A template for one or more files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub group: String,
    pub description: String,
    /// Name of an icon (wish list, like the icons of the menus).
    pub icon: String,
    pub files: Vec<TemplateFile>,
    /// Which file to open after creating (index into `files`).
    pub open: usize,
    pub source: Source,
}

impl Template {
    /// Shorthand for built-in templates.
    pub fn builtin(
        id: &str,
        group: &str,
        name: &str,
        description: &str,
        icon: &str,
        files: &[(&str, &str)],
    ) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            group: group.to_owned(),
            description: description.to_owned(),
            icon: icon.to_owned(),
            files: files
                .iter()
                .map(|(n, c)| TemplateFile {
                    name: (*n).to_owned(),
                    content: (*c).to_owned(),
                })
                .collect(),
            open: 0,
            source: Source::Builtin,
        }
    }

    /// Does the template match the search (name, group, description; case-insensitive)?
    pub fn matches(&self, filter: &str) -> bool {
        let f = filter.trim().to_lowercase();
        f.is_empty()
            || [&self.name, &self.group, &self.description]
                .iter()
                .any(|t| t.to_lowercase().contains(&f))
    }
}

/// The merged templates of all sources.
#[derive(Clone, Debug, Default)]
pub struct TemplateSet {
    templates: Vec<Template>,
}

impl TemplateSet {
    /// A set of built-in templates (their `source` is forced to `Builtin`).
    pub fn builtin(templates: Vec<Template>) -> Self {
        let mut set = Self::default();
        set.register_builtin(templates);
        set
    }

    /// Adds built-in templates; one with an existing id replaces it in place.
    pub fn register_builtin(&mut self, templates: Vec<Template>) {
        self.add_layer(templates.into_iter().map(|mut t| {
            t.source = Source::Builtin;
            t
        }));
    }

    /// Adds a layer: a template with an existing id replaces the earlier one in place.
    pub fn add_layer(&mut self, layer: impl IntoIterator<Item = Template>) {
        for t in layer {
            match self.templates.iter().position(|o| o.id == t.id) {
                Some(i) => self.templates[i] = t,
                None => self.templates.push(t),
            }
        }
    }

    /// Loads the user and project folders on top of the built-ins (order: built-in, user,
    /// project). Missing folders are skipped; broken entries are returned as problems.
    pub fn load(
        &mut self,
        user_dir: Option<&Path>,
        project_dir: Option<&Path>,
    ) -> Vec<LoadProblem> {
        let mut problems = Vec::new();
        for (dir, source) in [(user_dir, Source::User), (project_dir, Source::Project)] {
            if let Some(dir) = dir {
                let (templates, p) = load_dir(dir, source);
                self.add_layer(templates);
                problems.extend(p);
            }
        }
        problems
    }

    pub fn all(&self) -> &[Template] {
        &self.templates
    }

    pub fn get(&self, id: &str) -> Option<&Template> {
        self.templates.iter().find(|t| t.id == id)
    }

    /// Templates matching the search text.
    pub fn search<'a>(&'a self, filter: &'a str) -> impl Iterator<Item = &'a Template> {
        self.templates.iter().filter(move |t| t.matches(filter))
    }

    /// The groups in order of first appearance.
    pub fn groups(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for t in &self.templates {
            if !out.contains(&t.group) {
                out.push(t.group.clone());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
