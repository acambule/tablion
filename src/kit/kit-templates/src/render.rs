//! Placeholder expansion.

use std::collections::BTreeMap;

use crate::error::TemplateError;

/// The values of the placeholders, supplied by the caller.
pub type Vars = BTreeMap<String, String>;

fn truthy(vars: &Vars, name: &str) -> bool {
    vars.get(name)
        .is_some_and(|v| !v.is_empty() && v != "false")
}

/// Expands `{{name}}` (whitespace inside the braces is ignored) and the conditionals
/// `{{#if name}}...{{else}}...{{/if}}` (also `{{#if !name}}`, nestable). A value is true when it is
/// neither empty nor `"false"`; an unknown name in a condition is false. A line that contains only
/// a directive disappears completely. An unknown placeholder in an active branch is an error, so
/// typos in templates do not slip through unnoticed; placeholders in inactive branches are not
/// evaluated.
pub fn render(text: &str, vars: &Vars) -> Result<String, TemplateError> {
    struct Frame {
        parent_active: bool,
        cond: bool,
        in_else: bool,
    }
    let mut out = String::with_capacity(text.len());
    let mut frames: Vec<Frame> = Vec::new();
    let active = |frames: &[Frame]| {
        frames
            .last()
            .is_none_or(|f| f.parent_active && (f.cond != f.in_else))
    };
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let (before, after) = rest.split_at(start);
        if active(&frames) {
            out.push_str(before);
        }
        let Some(end) = after.find("}}") else {
            return Err(TemplateError::UnclosedTag);
        };
        let tag = after[2..end].trim();
        rest = &after[end + 2..];
        let control = tag.starts_with('#') || tag.starts_with('/') || tag == "else";
        if control {
            let line_start = out.rfind('\n').map_or(0, |i| i + 1);
            if out[line_start..].chars().all(|c| c == ' ' || c == '\t') {
                out.truncate(line_start);
                if let Some(r) = rest
                    .strip_prefix("\r\n")
                    .or_else(|| rest.strip_prefix('\n'))
                {
                    rest = r;
                }
            }
        }
        if let Some(cond) = tag.strip_prefix("#if ") {
            let cond = cond.trim();
            let (negate, name) = cond
                .strip_prefix('!')
                .map_or((false, cond), |n| (true, n.trim()));
            let parent_active = active(&frames);
            frames.push(Frame {
                parent_active,
                cond: truthy(vars, name) != negate,
                in_else: false,
            });
        } else if tag == "else" {
            let Some(f) = frames.last_mut() else {
                return Err(TemplateError::ElseWithoutIf);
            };
            f.in_else = true;
        } else if tag == "/if" {
            if frames.pop().is_none() {
                return Err(TemplateError::EndIfWithoutIf);
            }
        } else if control {
            return Err(TemplateError::UnknownDirective(tag.to_owned()));
        } else if active(&frames) {
            match vars.get(tag) {
                Some(v) => out.push_str(v),
                None => return Err(TemplateError::UnknownPlaceholder(tag.to_owned())),
            }
        }
    }
    if !frames.is_empty() {
        return Err(TemplateError::IfWithoutEndIf);
    }
    out.push_str(rest);
    Ok(out)
}
