//! The jobs of the operation engine as the window sees them: requests become engine jobs, the
//! engine's questions become dialogs, its progress goes to the status bar and its reports to
//! the user (rule R12: every failure reaches the user).
//!
//! Nothing here touches a file: the engine on its own thread does.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

use kit_app::{egui, t, tf};
use kit_fileops::engine::{
    Command, ConflictPolicy, ConflictQuery, Engine, EntryInfo, EntryKind, ErrorKind, ErrorPolicy,
    Event, FailureChoice, FailureQuery, Identity, Interrupted, ItemStatus, JobId, Journal, OpError,
    Operand, Operation, OperationRequest, Outcome, Phase, Progress, RawPath, Recovered, Report,
    Resolution,
};
use kit_tasks::Wake;

use kit_clipboard::Mode;

use crate::fileops::{FileAction, Target};

/// What the application is told after a frame of work.
#[derive(Debug, PartialEq, Eq)]
pub enum Notice {
    /// Something for the status bar.
    Message(String),
    /// A new entry exists: the list puts a field for its name on it.
    Created(PathBuf),
    /// Cut files were moved into place: the clipboard is empty then.
    CutPasted,
}

struct Active {
    label: &'static str,
    /// A job that needs no word when it is done (rename, new folder).
    quiet: bool,
    /// The entry to name after the job.
    created: Option<PathBuf>,
    /// A paste of cut files: when it is done, the clipboard is emptied.
    cut: bool,
    progress: Option<Progress>,
}

/// A question of the engine that waits for an answer.
enum Question {
    Conflict(ConflictQuery),
    Failure(FailureQuery),
}

struct Confirm {
    action: FileAction,
}

struct Problems {
    label: &'static str,
    report: Report,
}

pub struct Jobs {
    engine: Engine,
    events: Receiver<Event>,
    journal: Option<Journal>,
    active: BTreeMap<JobId, Active>,
    questions: Vec<Question>,
    for_all: bool,
    confirm: Option<Confirm>,
    problems: Vec<Problems>,
    interrupted: Vec<Interrupted>,
    notices: Vec<Notice>,
}

fn operand(target: &Target) -> Operand {
    match target.ident {
        Some((dev, ino)) => Operand::expecting(&target.path, Identity { dev, ino }),
        None => Operand::new(&target.path),
    }
}

fn operands(targets: &[Target]) -> Vec<Operand> {
    targets.iter().map(operand).collect()
}

/// The request for an action, and the entry that is new afterwards.
fn request_of(action: &FileAction) -> (OperationRequest, Option<PathBuf>) {
    let simple = |op| OperationRequest::new(op).errors(ErrorPolicy::Skip);
    match action {
        FileAction::Rename { target, new_name } => (
            simple(Operation::Rename {
                source: operand(target),
                new_name: RawPath::from(new_name.as_str()),
            }),
            None,
        ),
        FileAction::Trash(targets) => (
            OperationRequest::new(Operation::Trash {
                sources: operands(targets),
                home_trash: None,
            }),
            None,
        ),
        FileAction::Delete(targets) => (
            OperationRequest::new(Operation::Delete {
                sources: operands(targets),
            }),
            None,
        ),
        FileAction::Duplicate { folder, targets } => (
            OperationRequest::new(Operation::Copy {
                sources: operands(targets),
                dest_dir: RawPath::new(folder),
            })
            .conflicts(ConflictPolicy::Always(Resolution::KeepBoth)),
            None,
        ),
        FileAction::Link { folder, targets } => (
            OperationRequest::new(Operation::Link {
                sources: operands(targets),
                dest_dir: RawPath::new(folder),
            })
            .conflicts(ConflictPolicy::Always(Resolution::KeepBoth)),
            None,
        ),
        FileAction::Restore(targets) => (
            OperationRequest::new(Operation::Restore {
                items: operands(targets),
            }),
            None,
        ),
        FileAction::Purge(targets) => (
            OperationRequest::new(Operation::Purge {
                items: operands(targets),
            }),
            None,
        ),
        FileAction::EmptyTrash(trashes) => (
            OperationRequest::new(Operation::EmptyTrash {
                trashes: trashes.iter().map(RawPath::new).collect(),
            }),
            None,
        ),
        FileAction::Paste { folder, list } => {
            let sources = list.paths.iter().map(Operand::new).collect();
            let dest_dir = RawPath::new(folder);
            let operation = if list.mode == Mode::Cut {
                Operation::Move { sources, dest_dir }
            } else {
                Operation::Copy { sources, dest_dir }
            };
            (OperationRequest::new(operation), None)
        }
        FileAction::NewFolder { folder, name } => (
            simple(Operation::CreateDir {
                parent: RawPath::new(folder),
                name: RawPath::from(name.as_str()),
            }),
            Some(folder.join(name)),
        ),
        FileAction::NewFile { folder, name } => (
            simple(Operation::CreateFile {
                parent: RawPath::new(folder),
                name: RawPath::from(name.as_str()),
            }),
            Some(folder.join(name)),
        ),
    }
}

impl Jobs {
    /// The engine and its thread. With a journal folder, every job is written down before it
    /// starts. `wake` asks the window for a frame.
    pub fn new(journal_dir: Option<PathBuf>, wake: Wake) -> Self {
        let (tx, events) = channel();
        let tx = Mutex::new(tx);
        let journal = journal_dir.map(Journal::new);
        let engine = Engine::start_with(journal.clone(), move |event| {
            if let Ok(tx) = tx.lock() {
                let _ = tx.send(event);
            }
            wake();
        });
        Self {
            engine,
            events,
            journal,
            active: BTreeMap::new(),
            questions: Vec::new(),
            for_all: false,
            confirm: None,
            problems: Vec::new(),
            interrupted: Vec::new(),
            notices: Vec::new(),
        }
    }

    /// The user asked for this. Deleting asks first; the rest starts at once.
    pub fn request(&mut self, action: FileAction) {
        let destructive = matches!(
            action,
            FileAction::Trash(_)
                | FileAction::Delete(_)
                | FileAction::Purge(_)
                | FileAction::EmptyTrash(_)
        );
        if destructive && self.confirm.is_none() {
            self.confirm = Some(Confirm { action });
        } else if !destructive {
            self.submit(action);
        }
    }

    fn submit(&mut self, action: FileAction) {
        let (request, created) = request_of(&action);
        let quiet = matches!(
            action,
            FileAction::Rename { .. } | FileAction::NewFolder { .. } | FileAction::NewFile { .. }
        );
        let cut = matches!(&action, FileAction::Paste { list, .. } if list.mode == Mode::Cut);
        let job = self.engine.submit(request);
        self.active.insert(
            job,
            Active {
                label: action.label_key(),
                quiet,
                cut,
                created,
                progress: None,
            },
        );
    }

    #[cfg(test)]
    pub fn confirm_pending(&self) -> bool {
        self.confirm.is_some()
    }

    /// Answers the question for deleting, as the buttons would.
    #[cfg(test)]
    pub fn answer_confirm_for_test(&mut self, yes: bool) {
        match self.confirm.take() {
            Some(c) if yes => self.submit(c.action),
            _ => {}
        }
    }

    /// The engine waits for an answer (conflict or failure).
    #[cfg(test)]
    pub fn question_pending(&self) -> bool {
        !self.questions.is_empty()
    }

    pub fn has_active(&self) -> bool {
        !self.active.is_empty()
    }

    /// Cancels every job that runs or waits.
    pub fn cancel_all(&mut self) {
        for job in self.active.keys() {
            self.engine.cancel(*job);
        }
    }

    /// Shows what a crashed run left half done.
    pub fn recovered(&mut self, recovered: Recovered) {
        for problem in &recovered.problems {
            tracing::warn!("journal: {}: {}", path_text(&problem.path), problem.detail);
        }
        self.interrupted = recovered.interrupted;
    }

    /// Takes in what the engine reported. Call it once per frame.
    pub fn poll(&mut self) -> Vec<Notice> {
        for _ in 0..200 {
            let Ok(event) = self.events.try_recv() else {
                break;
            };
            match event {
                Event::Progress(p) => {
                    if let Some(a) = self.active.get_mut(&p.job) {
                        a.progress = Some(p);
                    }
                }
                Event::Conflict(q) => self.questions.push(Question::Conflict(q)),
                Event::Failure(q) => self.questions.push(Question::Failure(q)),
                Event::Finished(report) => self.finished(report),
            }
        }
        std::mem::take(&mut self.notices)
    }

    fn finished(&mut self, report: Report) {
        self.questions.retain(|q| match q {
            Question::Conflict(c) => c.job != report.job,
            Question::Failure(f) => f.job != report.job,
        });
        let Some(active) = self.active.remove(&report.job) else {
            return;
        };
        let label = t(active.label).to_owned();
        let clean = report.outcome == Outcome::Completed && report.failures.is_empty();
        match report.outcome {
            _ if clean => {
                if active.cut {
                    self.notices.push(Notice::CutPasted);
                }
                if let Some(path) = active.created {
                    self.notices.push(Notice::Created(path));
                } else if !active.quiet {
                    self.notices
                        .push(Notice::Message(tf("job.done", &[("label", &label)])));
                }
            }
            Outcome::Cancelled => self
                .notices
                .push(Notice::Message(tf("job.cancelled", &[("label", &label)]))),
            _ => self.problems.push(Problems {
                label: active.label,
                report,
            }),
        }
    }

    /// The text for the status bar: what runs now, and how far it is.
    pub fn status(&self) -> Option<String> {
        let (_, first) = self.active.iter().next()?;
        let label = t(first.label);
        let more = self.active.len() - 1;
        let mut text = match &first.progress {
            Some(p) if p.phase == Phase::Running && (p.bytes_total > 0 || p.files_total > 0) => {
                let percent = if p.bytes_total > 0 {
                    p.bytes_done as f64 / p.bytes_total as f64
                } else {
                    p.files_done as f64 / p.files_total as f64
                };
                tf(
                    "job.progress",
                    &[
                        ("label", label),
                        (
                            "percent",
                            &((percent * 100.0).round() as u32).min(100).to_string(),
                        ),
                    ],
                )
            }
            _ => format!("{label} …"),
        };
        if more > 0 {
            text = format!("{text} (+{more})");
        }
        Some(text)
    }

    // ---- dialogs ----------------------------------------------------------------------------

    pub fn overlay(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() {
            self.confirm_dialog(ctx);
        } else if !self.questions.is_empty() {
            self.question_dialog(ctx);
        } else if !self.problems.is_empty() {
            self.problems_dialog(ctx);
        } else if !self.interrupted.is_empty() {
            self.interrupted_dialog(ctx);
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(confirm) = &self.confirm else { return };
        let (targets, permanent) = match &confirm.action {
            FileAction::Trash(t) => (t.as_slice(), false),
            FileAction::Delete(t) | FileAction::Purge(t) => (t.as_slice(), true),
            FileAction::EmptyTrash(_) => (&[][..], true),
            _ => {
                self.confirm = None;
                return;
            }
        };
        let emptying = matches!(confirm.action, FileAction::EmptyTrash(_));
        let name = targets
            .first()
            .map(|t| {
                if t.name.is_empty() {
                    t.path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    t.name.clone()
                }
            })
            .unwrap_or_default();
        let count = targets.len().to_string();
        let (title, ask, button) = match (permanent, targets.len() == 1) {
            _ if emptying => (
                "confirm.empty.title",
                t("confirm.empty.ask").to_owned(),
                "confirm.empty.button",
            ),
            (false, true) => (
                "confirm.trash.title",
                tf("confirm.trash.one", &[("name", &name)]),
                "confirm.trash.button",
            ),
            (false, false) => (
                "confirm.trash.title",
                tf("confirm.trash.many", &[("count", &count)]),
                "confirm.trash.button",
            ),
            (true, true) => (
                "confirm.delete.title",
                tf("confirm.delete.one", &[("name", &name)]),
                "confirm.delete.button",
            ),
            (true, false) => (
                "confirm.delete.title",
                tf("confirm.delete.many", &[("count", &count)]),
                "confirm.delete.button",
            ),
        };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::new("tablion_confirm_files")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading(t(title));
            ui.add_space(6.0);
            ui.label(ask);
            if permanent {
                ui.add_space(4.0);
                ui.label(t("confirm.delete.warning"));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ok = ui.button(t(button));
                // A permanent deletion is not answered by a stray Enter.
                if ok.clicked() || (!permanent && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    answer = Some(true);
                }
                let cancel = ui.button(t("dialog.cancel"));
                if permanent {
                    cancel.request_focus();
                }
                if cancel.clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                if let Some(c) = self.confirm.take() {
                    self.submit(c.action);
                }
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }

    fn question_dialog(&mut self, ctx: &egui::Context) {
        let Some(question) = self.questions.first() else {
            return;
        };
        let mut sent = false;
        let mut for_all = self.for_all;
        match question {
            Question::Conflict(q) => {
                let mut choice = None;
                let modal = egui::Modal::new(egui::Id::new("tablion_conflict")).show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.heading(t("conflict.title"));
                    ui.add_space(6.0);
                    ui.label(tf("conflict.ask", &[("name", &name_of(&q.target))]));
                    ui.add_space(6.0);
                    entry_line(ui, "conflict.existing", &q.target);
                    entry_line(ui, "conflict.new", &q.source);
                    if q.same_entry {
                        ui.label(t("conflict.same"));
                    }
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        for r in &q.allowed {
                            if ui.button(t(resolution_key(*r))).clicked() {
                                choice = Some(*r);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.checkbox(&mut for_all, t("conflict.for_all"));
                });
                if modal.should_close() {
                    choice = Some(Resolution::Cancel);
                }
                if let Some(resolution) = choice {
                    self.engine.send(Command::Resolve {
                        job: q.job,
                        id: q.id,
                        resolution,
                        for_all,
                    });
                    sent = true;
                }
            }
            Question::Failure(q) => {
                let mut choice = None;
                let label = self.active.get(&q.job).map_or("", |a| t(a.label));
                let modal = egui::Modal::new(egui::Id::new("tablion_failure")).show(ctx, |ui| {
                    ui.set_width(440.0);
                    ui.heading(t("failure.title"));
                    ui.add_space(6.0);
                    ui.label(tf(
                        "failure.ask",
                        &[("label", label), ("path", &path_text(&q.error.path))],
                    ));
                    ui.label(error_text(q.error.kind, &q.error.detail));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        for (c, key) in [
                            (FailureChoice::Retry, "failure.retry"),
                            (FailureChoice::Skip, "failure.skip"),
                            (FailureChoice::Abort, "failure.abort"),
                        ] {
                            if ui.button(t(key)).clicked() {
                                choice = Some(c);
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.checkbox(&mut for_all, t("failure.for_all"));
                });
                if modal.should_close() {
                    choice = Some(FailureChoice::Abort);
                }
                if let Some(choice) = choice {
                    self.engine.send(Command::Decide {
                        job: q.job,
                        id: q.id,
                        choice,
                        for_all,
                    });
                    sent = true;
                }
            }
        }
        self.for_all = for_all;
        if sent {
            self.questions.remove(0);
            self.for_all = false;
        }
    }

    fn problems_dialog(&mut self, ctx: &egui::Context) {
        let Some(p) = self.problems.first() else {
            return;
        };
        let mut done = false;
        let headline = match p.report.outcome {
            Outcome::Aborted => tf("report.aborted", &[("label", t(p.label))]),
            _ => tf("report.problems", &[("label", t(p.label))]),
        };
        let skipped = p
            .report
            .items
            .iter()
            .filter(|i| i.status == ItemStatus::Skipped)
            .count();
        let modal = egui::Modal::new(egui::Id::new("tablion_report")).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.heading(t("report.title"));
            ui.add_space(6.0);
            ui.label(headline);
            ui.add_space(4.0);
            for failure in p.report.failures.iter().take(10) {
                ui.label(format!(
                    "• {} — {}",
                    path_text(&failure.path),
                    error_text(failure.kind, &failure.detail)
                ));
            }
            if p.report.failures.len() > 10 {
                ui.label(tf(
                    "report.more",
                    &[("count", &(p.report.failures.len() - 10).to_string())],
                ));
            }
            if skipped > 0 {
                ui.label(tf("report.skipped", &[("count", &skipped.to_string())]));
            }
            ui.add_space(8.0);
            if ui.button(t("dialog.ok")).clicked() {
                done = true;
            }
        });
        if done || modal.should_close() {
            self.problems.remove(0);
        }
    }

    fn interrupted_dialog(&mut self, ctx: &egui::Context) {
        let mut done = false;
        let modal = egui::Modal::new(egui::Id::new("tablion_interrupted")).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.heading(t("interrupted.title"));
            ui.add_space(6.0);
            ui.label(t("interrupted.ask"));
            ui.add_space(4.0);
            for job in &self.interrupted {
                ui.label(format!("• {}", t(operation_key(&job.request.operation))));
            }
            ui.add_space(8.0);
            if ui.button(t("dialog.ok")).clicked() {
                done = true;
            }
        });
        if done || modal.should_close() {
            if let Some(journal) = &self.journal {
                for job in std::mem::take(&mut self.interrupted) {
                    if let Err(e) = journal.acknowledge(&job) {
                        tracing::warn!("journal entry not removed: {}", e.detail);
                    }
                }
            }
            self.interrupted.clear();
        }
    }
}

fn path_text(path: &RawPath) -> String {
    path.as_path().to_string_lossy().into_owned()
}

fn name_of(info: &EntryInfo) -> String {
    info.path
        .as_path()
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn entry_line(ui: &mut egui::Ui, key: &str, info: &EntryInfo) {
    let kind = if info.kind == EntryKind::Dir {
        t("conflict.folder").to_owned()
    } else {
        kit_fileview::size_text(info.size)
    };
    let modified = u64::try_from(info.modified)
        .ok()
        .map(|s| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s))
        .map(kit_fileview::date_text)
        .unwrap_or_default();
    ui.label(format!("{}: {kind}  {modified}", t(key)));
}

fn resolution_key(r: Resolution) -> &'static str {
    match r {
        Resolution::Overwrite => "conflict.overwrite",
        Resolution::Merge => "conflict.merge",
        Resolution::KeepBoth => "conflict.keep_both",
        Resolution::Skip => "conflict.skip",
        Resolution::Cancel => "dialog.cancel",
    }
}

fn operation_key(op: &Operation) -> &'static str {
    match op {
        Operation::CreateFile { .. } => "job.new_file",
        Operation::CreateDir { .. } => "job.new_folder",
        Operation::CreateSymlink { .. } | Operation::Link { .. } => "job.link",
        Operation::Rename { .. } => "job.rename",
        Operation::Copy { .. } => "job.copy",
        Operation::Move { .. } => "job.move",
        Operation::Delete { .. } | Operation::Purge { .. } => "job.delete",
        Operation::EmptyTrash { .. } => "job.empty_trash",
        Operation::Trash { .. } => "job.trash",
        Operation::Restore { .. } => "job.restore",
    }
}

fn error_text(kind: ErrorKind, detail: &str) -> String {
    let _: Option<&OpError> = None;
    let key = match kind {
        ErrorKind::NotFound => "error.not_found",
        ErrorKind::PermissionDenied => "error.permission",
        ErrorKind::Exists => "error.exists",
        ErrorKind::NoSpace => "error.no_space",
        ErrorKind::ReadOnly => "error.read_only",
        ErrorKind::CrossDevice => "error.cross_device",
        ErrorKind::NameTooLong => "error.name_too_long",
        ErrorKind::NotEmpty => "error.not_empty",
        ErrorKind::InvalidName => "error.invalid_name",
        ErrorKind::IntoItself => "error.into_itself",
        ErrorKind::Changed => "error.changed",
        ErrorKind::Unsupported => "error.unsupported",
        ErrorKind::Io => "error.io",
    };
    if kind == ErrorKind::Io && !detail.is_empty() {
        return tf(key, &[("detail", detail)]);
    }
    t(key).to_owned()
}
