//! The journal: every job is written to disk before it starts and marked when it ends. After a
//! crash, the entries that never ended are the interrupted jobs; their temporary names are
//! removed and the user is told what was left half done. Undo can later be built on the same
//! entries.

use std::ffi::OsStr;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::protocol::*;
use super::run::TEMP_PREFIX;

const VERSION: u32 = 1;
/// How many finished entries stay for undo and for the history.
const KEEP_FINISHED: usize = 100;

/// Who wrote an entry: the process id and its start time (a process id alone can be reused).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Owner {
    pid: u32,
    ticks: u64,
}

impl Owner {
    fn me() -> Self {
        Self::of(std::process::id()).unwrap_or(Self {
            pid: std::process::id(),
            ticks: 0,
        })
    }

    /// The start time of a process, from `/proc/<pid>/stat` (field 22).
    fn of(pid: u32) -> Option<Self> {
        let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The name in the second field may hold spaces and brackets: count from the last ")".
        let rest = text.get(text.rfind(')')? + 1..)?;
        let ticks = rest.split_whitespace().nth(19)?.parse().ok()?;
        Some(Self { pid, ticks })
    }

    fn alive(&self) -> bool {
        Self::of(self.pid).is_some_and(|now| now.ticks == self.ticks)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JournalState {
    Running,
    Finished,
    /// A crash was found and reported.
    Interrupted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    version: u32,
    job: JobId,
    owner: Owner,
    /// Seconds since 1970.
    started: i64,
    state: JournalState,
    request: OperationRequest,
    outcome: Option<Outcome>,
    finished: Option<i64>,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// A job that was running when the program ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Interrupted {
    pub job: JobId,
    pub request: OperationRequest,
    pub started: i64,
    /// The entry in the journal; hand the job to [`Journal::acknowledge`] once it is shown.
    pub file: PathBuf,
}

/// What recovery found and did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recovered {
    pub interrupted: Vec<Interrupted>,
    /// Temporary entries that were removed.
    pub removed: Vec<RawPath>,
    /// What could not be cleaned up or read.
    pub problems: Vec<OpError>,
}

/// A folder with the entries of the journal.
#[derive(Debug, Clone)]
pub struct Journal {
    dir: PathBuf,
}

/// The entry of one job.
pub struct Entry {
    path: PathBuf,
    record: Record,
}

fn error(path: &Path, e: &std::io::Error) -> OpError {
    OpError {
        kind: ErrorKind::Io,
        path: RawPath::new(path),
        errno: e.raw_os_error(),
        detail: e.to_string(),
    }
}

/// Writes a file so that it is there completely or not at all.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".tmp");
    let tmp = dir.join(name);
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)?;
    std::fs::File::open(dir)?.sync_all()
}

impl Journal {
    /// The journal in `dir` (made when the first job is written).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Records that a job starts. The job must not start if this fails: a job that cannot be
    /// found again after a crash is not acceptable.
    pub fn begin(&self, job: JobId, request: &OperationRequest) -> Result<Entry, OpError> {
        std::fs::create_dir_all(&self.dir).map_err(|e| error(&self.dir, &e))?;
        let record = Record {
            version: VERSION,
            job,
            owner: Owner::me(),
            started: now(),
            state: JournalState::Running,
            request: request.clone(),
            outcome: None,
            finished: None,
        };
        let path = self.dir.join(format!(
            "{:012}-{}-{}.json",
            record.started, record.owner.pid, job.0
        ));
        let entry = Entry { path, record };
        entry.save()?;
        Ok(entry)
    }

    /// Marks the job as ended and removes the oldest finished entries.
    pub fn end(&self, mut entry: Entry, outcome: Outcome) -> Result<(), OpError> {
        entry.record.state = JournalState::Finished;
        entry.record.outcome = Some(outcome);
        entry.record.finished = Some(now());
        entry.save()?;
        self.prune();
        Ok(())
    }

    fn files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension() == Some(OsStr::new("json")))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        files
    }

    fn read(path: &Path) -> Result<Record, OpError> {
        let bytes = std::fs::read(path).map_err(|e| error(path, &e))?;
        serde_json::from_slice(&bytes).map_err(|e| OpError {
            kind: ErrorKind::Io,
            path: RawPath::new(path),
            errno: None,
            detail: format!("unreadable journal entry: {e}"),
        })
    }

    fn prune(&self) {
        let finished: Vec<PathBuf> = self
            .files()
            .into_iter()
            .filter(|p| Self::read(p).is_ok_and(|r| r.state == JournalState::Finished))
            .collect();
        let surplus = finished.len().saturating_sub(KEEP_FINISHED);
        for old in finished.iter().take(surplus) {
            let _ = std::fs::remove_file(old);
        }
    }

    /// Looks for jobs that never ended, cleans up what they left and returns them. Call it at
    /// start. An entry that cannot be read is kept (and reported) and is never deleted by this.
    pub fn recover(&self) -> Recovered {
        let mut out = Recovered::default();
        for path in self.files() {
            let record = match Self::read(&path) {
                Ok(r) => r,
                Err(e) => {
                    out.problems.push(e);
                    continue;
                }
            };
            if record.version > VERSION {
                out.problems.push(OpError {
                    kind: ErrorKind::Unsupported,
                    path: RawPath::new(&path),
                    errno: None,
                    detail: "journal entry of a newer version".into(),
                });
                continue;
            }
            // Only entries of dead processes: another instance may still be working. One that
            // was found before but not acknowledged is reported again.
            let running = record.state == JournalState::Running;
            if record.state == JournalState::Finished || (running && record.owner.alive()) {
                continue;
            }
            if running {
                cleanup(&record, &mut out);
            }
            out.interrupted.push(Interrupted {
                job: record.job,
                request: record.request.clone(),
                started: record.started,
                file: path.clone(),
            });
            let mut marked = record;
            marked.state = JournalState::Interrupted;
            let entry = Entry {
                path,
                record: marked,
            };
            if let Err(e) = entry.save() {
                out.problems.push(e);
            }
        }
        out
    }

    /// The interrupted job has been shown to the user; the entry goes.
    pub fn acknowledge(&self, job: &Interrupted) -> Result<(), OpError> {
        std::fs::remove_file(&job.file).map_err(|e| error(&job.file, &e))
    }
}

impl Entry {
    fn save(&self) -> Result<(), OpError> {
        let bytes = serde_json::to_vec_pretty(&self.record).map_err(|e| OpError {
            kind: ErrorKind::Io,
            path: RawPath::new(&self.path),
            errno: None,
            detail: e.to_string(),
        })?;
        write_atomic(&self.path, &bytes).map_err(|e| error(&self.path, &e))
    }
}

/// Removes the temporary entries a dead job left in the places it worked in.
fn cleanup(record: &Record, out: &mut Recovered) {
    let prefix = format!("{TEMP_PREFIX}{}-", record.owner.pid);
    let mut places: Vec<(PathBuf, Vec<std::ffi::OsString>)> = Vec::new();
    let names_of = |sources: &[Operand]| -> Vec<std::ffi::OsString> {
        sources
            .iter()
            .filter_map(|s| s.path.as_path().file_name().map(ToOwned::to_owned))
            .collect()
    };
    match &record.request.operation {
        Operation::Copy { sources, dest_dir }
        | Operation::Move { sources, dest_dir }
        | Operation::Link { sources, dest_dir } => {
            places.push((dest_dir.to_path_buf(), names_of(sources)));
        }
        Operation::Trash {
            sources,
            home_trash,
        } => {
            // Entries that came over from another drive are copied into `files`; the
            // description of one that never arrived is removed.
            let home = home_trash.as_ref().map(RawPath::to_path_buf);
            let trashes = kit_fs::trash::existing_trashes(&mount_table(), home.as_deref());
            for trash in trashes {
                places.push((trash.join("files"), names_of(sources)));
                let listing = kit_fs::trash::list(std::slice::from_ref(&trash), home.as_deref());
                for orphan in listing.orphan_infos {
                    let newer = std::fs::metadata(&orphan)
                        .and_then(|m| m.modified())
                        .is_ok_and(|t| unix(t) >= record.started);
                    if newer && std::fs::remove_file(&orphan).is_ok() {
                        out.removed.push(RawPath::new(&orphan));
                    }
                }
            }
        }
        Operation::Restore { items } => {
            for item in items {
                let path = item.path.to_path_buf();
                let trash = path.parent().and_then(Path::parent);
                let stored = path.file_name();
                if let (Some(trash), Some(stored)) = (trash, stored) {
                    let info = std::fs::read(kit_fs::trash::info_path(trash, stored))
                        .ok()
                        .and_then(|b| kit_fs::trash::parse_info(&String::from_utf8_lossy(&b)));
                    let original = info.and_then(|i| {
                        if i.path.is_absolute() {
                            Some(i.path)
                        } else {
                            kit_fs::trash::top_of(trash, None).map(|t| t.join(i.path))
                        }
                    });
                    let target = original
                        .as_deref()
                        .and_then(|o| Some((o.parent()?, o.file_name()?)));
                    if let Some((parent, name)) = target {
                        places.push((parent.to_owned(), vec![name.to_owned()]));
                    }
                }
            }
        }
        _ => {}
    }
    for (dir, names) in places {
        sweep(&dir, &names, &prefix, true, out);
    }
}

fn unix(t: SystemTime) -> i64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

fn mount_table() -> kit_fs::Mounts {
    std::fs::read_to_string("/proc/self/mountinfo")
        .map(|t| kit_fs::Mounts::parse(&t))
        .unwrap_or_default()
}

/// Removes entries named `prefix…` in `dir`. At the top it only goes into the folders that
/// carry the name of a source (a copy of a folder lives there); below that into every folder.
/// Links are never followed.
fn sweep(dir: &Path, names: &[std::ffi::OsString], prefix: &str, top: bool, out: &mut Recovered) {
    let entries = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            out.problems.push(error(dir, &e));
            return;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if name.as_bytes().starts_with(prefix.as_bytes()) {
            let result = if kind.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            match result {
                Ok(()) => out.removed.push(RawPath::new(&path)),
                Err(e) => out.problems.push(error(&path, &e)),
            }
        } else if kind.is_dir() {
            let wanted = !top
                || names
                    .iter()
                    .any(|n| name.as_bytes().starts_with(n.as_bytes()));
            if wanted {
                sweep(&path, names, prefix, false, out);
            }
        }
    }
}
