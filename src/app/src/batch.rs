//! The dialog of "Rename many": the rule, a switch for the regex mode, and a preview of every
//! new name. Nothing is changed here; "Rename" hands the plan to the operations engine as one
//! job (`FileAction::RenameMany`). The names come from `tablion_core::rename`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use kit_app::egui::{self, Color32, Key, RichText};
use kit_app::{t, tf};
use tablion_core::rename::{self, Item, Plan, Problem};

use crate::fileops::{FileAction, Target};

pub struct BatchDialog {
    /// The folder of the pane; its entries are `existing`.
    folder: PathBuf,
    targets: Vec<Target>,
    existing: HashSet<String>,
    rule: String,
    regex: bool,
    plan: Plan,
    /// What the plan was made for.
    planned: Option<(String, bool)>,
    focus: bool,
}

/// What the user answered.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Pending,
    Apply,
    Cancel,
}

fn dir_of(target: &Target) -> String {
    target
        .path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl BatchDialog {
    pub fn new(folder: PathBuf, targets: Vec<Target>, existing: HashSet<String>) -> Self {
        let mut dialog = Self {
            folder,
            targets,
            existing,
            rule: String::new(),
            regex: false,
            plan: Plan { rows: Vec::new() },
            planned: None,
            focus: true,
        };
        dialog.replan();
        dialog
    }

    fn replan(&mut self) {
        let key = (self.rule.clone(), self.regex);
        if self.planned.as_ref() == Some(&key) {
            return;
        }
        let items: Vec<Item> = self
            .targets
            .iter()
            .map(|t| Item {
                name: t.name.clone(),
                dir: dir_of(t),
            })
            .collect();
        let root = path_text(&self.folder);
        self.plan = rename::plan(&items, &self.rule, self.regex, &root, &self.existing);
        self.planned = Some(key);
    }

    /// The job for the plan: only the files that get another name.
    pub fn action(&self) -> Option<FileAction> {
        if !self.plan.can_apply() {
            return None;
        }
        let items: Vec<(Target, String)> = self
            .targets
            .iter()
            .zip(&self.plan.rows)
            .filter(|(_, row)| row.changes())
            .map(|(target, row)| (target.clone(), row.new.clone()))
            .collect();
        Some(FileAction::RenameMany(items))
    }

    #[cfg(test)]
    pub fn set_rule_for_test(&mut self, rule: &str, regex: bool) {
        self.rule = rule.to_owned();
        self.regex = regex;
        self.replan();
    }
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn problem_text(problem: Problem) -> &'static str {
    t(match problem {
        Problem::BadRule => "rename.problem.bad_rule",
        Problem::BadRegex => "rename.problem.bad_regex",
        Problem::NoMatch => "rename.problem.no_match",
        Problem::UnknownMonth => "rename.problem.unknown_month",
        Problem::Empty => "rename.problem.empty",
        Problem::NotAName => "rename.problem.not_a_name",
        Problem::Duplicate => "rename.problem.duplicate",
        Problem::Exists => "rename.problem.exists",
    })
}

/// Draws the dialog.
pub fn show(ctx: &egui::Context, d: &mut BatchDialog) -> Answer {
    let mut answer = Answer::Pending;
    let modal = kit_app::modal(ctx, "tablion_batch_rename").show(ctx, |ui| {
        ui.set_width(660.0);
        if kit_app::dialog_header(ui, t("rename.title")) {
            answer = Answer::Cancel;
        }
        ui.add_space(6.0);
        ui.label(t("rename.rule"));
        let hint = if d.regex {
            t("rename.hint_regex")
        } else {
            t("rename.hint_pattern")
        };
        ui.horizontal(|ui| {
            ui.checkbox(&mut d.regex, t("rename.regex"))
                .on_hover_text(t("rename.regex_tip"));
            let field = ui.add(
                egui::TextEdit::singleline(&mut d.rule)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            );
            if std::mem::take(&mut d.focus) {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && d.plan.can_apply() {
                answer = Answer::Apply;
            }
        });
        d.replan();
        ui.collapsing(t("rename.help_title"), |ui| {
            ui.label(RichText::new(t("rename.help")).monospace());
        });
        ui.add_space(4.0);
        let row_height = ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
        egui::ScrollArea::vertical()
            .max_height(260.0)
            .auto_shrink([false, true])
            .show_rows(ui, row_height, d.plan.rows.len(), |ui, range| {
                for row in d.plan.rows.get(range).unwrap_or_default() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&row.old).weak());
                        if row.changes() || row.problem.is_some() {
                            ui.label("→");
                            ui.label(&row.new);
                        }
                        if let Some(problem) = row.problem {
                            ui.label(
                                RichText::new(problem_text(problem)).color(Color32::LIGHT_RED),
                            );
                        }
                    });
                }
            });
        ui.add_space(4.0);
        let (changes, total) = (d.plan.changes().to_string(), d.plan.rows.len().to_string());
        ui.label(
            RichText::new(match d.plan.problem() {
                Some(problem) => problem_text(problem).to_owned(),
                None => tf("rename.summary", &[("count", &changes), ("total", &total)]),
            })
            .weak(),
        );
        kit_app::action_bar(ui, |ui| {
            // From right to left.
            if ui.add(kit_app::push_button(t("dialog.cancel"))).clicked() {
                answer = Answer::Cancel;
            }
            let apply = kit_app::push_button(t("rename.apply"));
            if ui.add_enabled(d.plan.can_apply(), apply).clicked() {
                answer = Answer::Apply;
            }
        });
    });
    if modal.should_close() {
        answer = Answer::Cancel;
    }
    answer
}
