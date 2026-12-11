//! One job from start to report: plan, settle conflicts, carry out, check.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use rustix::fs::{AtFlags, Mode, OFlags};
use rustix::io::Errno;

use super::control::{Control, Host};
use super::protocol::*;
use super::sys::{self, Caps, Meta};

/// Temporary names start with this; a half-written file is never left under its final name.
pub const TEMP_PREFIX: &str = ".tablion-tmp-";

/// Why a job stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    Cancel,
    Abort,
}

/// What can go wrong in a step: an error of one entry, or the end of the job.
#[derive(Debug)]
pub(super) enum E {
    Op(OpError),
    Stop(Stop),
}

impl From<OpError> for E {
    fn from(e: OpError) -> Self {
        E::Op(e)
    }
}

impl From<Stop> for E {
    fn from(s: Stop) -> Self {
        E::Stop(s)
    }
}

pub(super) type Res<T> = Result<T, E>;

/// Turns an error of the system into one of the entry at `path`.
pub(super) fn at(path: &Path) -> impl Fn(Errno) -> E + '_ {
    move |e| E::Op(sys::from_errno(e, path))
}

/// Points where tests step in: to fail a write, to abort halfway, to create the target just
/// before the file is put in its place.
pub(crate) trait Hooks {
    /// After each piece of data; `Some` makes the write fail with this error.
    fn after_chunk(&self, _copied: u64, _control: &Control) -> Option<Errno> {
        None
    }

    fn before_place(&self, _target: &Path) {}

    /// What a file system can do, before it has shown otherwise.
    fn initial_caps(&self) -> Caps {
        Caps::default()
    }
}

pub(crate) struct NoHooks;

impl Hooks for NoHooks {}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode2 {
    Copy,
    Move,
}

/// A folder that is open, with the device it is on.
#[derive(Clone, Copy)]
pub(super) struct Loc<'f> {
    pub fd: BorrowedFd<'f>,
    pub dev: u64,
    pub ino: u64,
}

pub(super) struct Runner<'a> {
    pub job: JobId,
    pub req: &'a OperationRequest,
    pub ctl: &'a Control,
    pub host: &'a mut dyn Host,
    pub hooks: &'a dyn Hooks,
    pub caps: HashMap<u64, Caps>,
    pub use_copy_range: bool,
    sticky_conflict: Option<Resolution>,
    sticky_failure: Option<FailureChoice>,
    next_query: u64,
    tmp_counter: u64,
    pub items_total: u64,
    pub bytes_total: u64,
    pub items_done: u64,
    pub bytes_done: u64,
    pub done: Counts,
    phase: Phase,
    current: RawPath,
    last_emit: Option<Instant>,
    pub failures: Vec<OpError>,
    pub warnings: Vec<(RawPath, Warning)>,
    pub items: Vec<ItemResult>,
}

/// Runs a job to its end and reports. Questions go to `host`.
pub fn run(
    job: JobId,
    request: &OperationRequest,
    control: &Control,
    host: &mut dyn Host,
) -> Report {
    run_with(job, request, control, host, &NoHooks)
}

pub(crate) fn run_with(
    job: JobId,
    request: &OperationRequest,
    control: &Control,
    host: &mut dyn Host,
    hooks: &dyn Hooks,
) -> Report {
    let mut runner = Runner {
        job,
        req: request,
        ctl: control,
        host,
        hooks,
        caps: HashMap::new(),
        use_copy_range: true,
        sticky_conflict: None,
        sticky_failure: None,
        next_query: 0,
        tmp_counter: 0,
        items_total: 0,
        bytes_total: 0,
        items_done: 0,
        bytes_done: 0,
        done: Counts::default(),
        phase: Phase::Queued,
        current: RawPath::default(),
        last_emit: None,
        failures: Vec::new(),
        warnings: Vec::new(),
        items: Vec::new(),
    };
    let stop = runner.operate().err();
    runner.finish(stop)
}

/// A source that passed the check before the job starts.
pub(super) struct Prepared {
    pub index: usize,
    pub parent: Rc<OwnedFd>,
    pub path: PathBuf,
    pub name: OsString,
    pub meta: Meta,
}

impl<'a> Runner<'a> {
    fn finish(mut self, stop: Option<Stop>) -> Report {
        let outcome = match stop {
            Some(Stop::Cancel) => Outcome::Cancelled,
            Some(Stop::Abort) => Outcome::Aborted,
            None => {
                let clean = self.failures.is_empty()
                    && self.items.iter().all(|i| i.status == ItemStatus::Done);
                if clean {
                    Outcome::Completed
                } else {
                    Outcome::CompletedWithProblems
                }
            }
        };
        if outcome == Outcome::Completed {
            // Entries that moved by renaming were not counted one by one.
            self.items_done = self.items_total;
            self.bytes_done = self.bytes_total;
        }
        self.phase = Phase::Finished;
        self.emit_progress(true);
        let report = Report {
            job: self.job,
            outcome,
            done: self.done,
            items: std::mem::take(&mut self.items),
            failures: std::mem::take(&mut self.failures),
            warnings: std::mem::take(&mut self.warnings),
        };
        self.host.event(Event::Finished(report.clone()));
        report
    }

    // ---- control -----------------------------------------------------------------------

    /// Called between pieces of work: stops when cancelled, waits while paused.
    pub fn checkpoint(&mut self) -> Result<(), Stop> {
        if self.ctl.is_cancelled() {
            return Err(Stop::Cancel);
        }
        if self.ctl.is_paused() {
            self.emit_progress(true);
            if self.ctl.wait_while_paused() {
                return Err(Stop::Cancel);
            }
            self.emit_progress(true);
        }
        Ok(())
    }

    pub fn set_current(&mut self, path: &Path) {
        self.current = RawPath::new(path);
    }

    pub fn emit_progress(&mut self, force: bool) {
        let now = Instant::now();
        if !force
            && self
                .last_emit
                .is_some_and(|t| now.duration_since(t) < Duration::from_millis(80))
        {
            return;
        }
        self.last_emit = Some(now);
        self.host.event(Event::Progress(Progress {
            job: self.job,
            phase: self.phase,
            files_done: self.items_done,
            files_total: self.items_total,
            bytes_done: self.bytes_done,
            bytes_total: self.bytes_total,
            current: self.current.clone(),
            paused: self.ctl.is_paused(),
        }));
    }

    pub fn phase_running(&mut self) {
        self.phase = Phase::Running;
        self.emit_progress(true);
    }

    /// Bookkeeping for one entry that was moved as a whole.
    pub fn count_item(&mut self, m: &Meta) {
        self.items_done += 1;
        if m.is_dir() {
            self.done.dirs += 1;
        } else {
            self.done.files += 1;
        }
        if m.kind == EntryKind::File {
            self.done.bytes += m.size;
            self.bytes_done += m.size;
        }
        self.emit_progress(false);
    }

    pub fn warn(&mut self, path: &Path, warning: Warning) {
        self.warnings.push((RawPath::new(path), warning));
    }

    pub fn next_temp(&mut self) -> OsString {
        self.tmp_counter += 1;
        OsString::from(format!(
            "{TEMP_PREFIX}{}-{}.tmp",
            std::process::id(),
            self.tmp_counter
        ))
    }

    pub fn caps(&mut self, dev: u64) -> &mut Caps {
        let initial = self.hooks.initial_caps();
        self.caps.entry(dev).or_insert(initial)
    }

    // ---- failures and conflicts -----------------------------------------------------------

    /// Runs `step`; an error of the entry is settled by the policy: retry, skip (`None`), or
    /// stop the job.
    pub fn attempt<T>(
        &mut self,
        mut step: impl FnMut(&mut Self) -> Res<T>,
    ) -> Result<Option<T>, Stop> {
        loop {
            match step(self) {
                Ok(v) => return Ok(Some(v)),
                Err(E::Stop(s)) => return Err(s),
                Err(E::Op(e)) => match self.decide(&e)? {
                    FailureChoice::Retry => continue,
                    FailureChoice::Skip => {
                        self.failures.push(e);
                        return Ok(None);
                    }
                    FailureChoice::Abort => {
                        self.failures.push(e);
                        return Err(Stop::Abort);
                    }
                },
            }
        }
    }

    fn decide(&mut self, e: &OpError) -> Result<FailureChoice, Stop> {
        match self.req.errors {
            ErrorPolicy::Skip => Ok(FailureChoice::Skip),
            ErrorPolicy::Abort => Ok(FailureChoice::Abort),
            ErrorPolicy::Ask => {
                if let Some(choice) = self.sticky_failure {
                    return Ok(choice);
                }
                self.next_query += 1;
                let query = FailureQuery {
                    job: self.job,
                    id: self.next_query,
                    error: e.clone(),
                };
                match self.host.failure(query) {
                    None => Err(Stop::Cancel),
                    Some((choice, for_all)) => {
                        // "Retry" for all would loop for ever.
                        if for_all && choice != FailureChoice::Retry {
                            self.sticky_failure = Some(choice);
                        }
                        Ok(choice)
                    }
                }
            }
        }
    }

    /// Settles a name that is taken. Never returns `Cancel`: that stops the job.
    pub fn settle(
        &mut self,
        src: &Meta,
        src_path: &Path,
        dst: &Meta,
        dst_path: &Path,
    ) -> Result<Resolution, Stop> {
        let same = src.ident == dst.ident;
        let mut allowed = match (src.is_dir(), dst.is_dir()) {
            (false, false) => vec![
                Resolution::Overwrite,
                Resolution::KeepBoth,
                Resolution::Skip,
            ],
            (true, true) => vec![Resolution::Merge, Resolution::KeepBoth, Resolution::Skip],
            _ => vec![Resolution::KeepBoth, Resolution::Skip],
        };
        if same {
            allowed.retain(|r| !matches!(r, Resolution::Overwrite | Resolution::Merge));
        }
        allowed.push(Resolution::Cancel);
        let chosen = match self.req.conflicts {
            ConflictPolicy::Always(r) => {
                if allowed.contains(&r) {
                    r
                } else {
                    Resolution::Skip
                }
            }
            ConflictPolicy::Ask => match self.sticky_conflict.filter(|r| allowed.contains(r)) {
                Some(r) => r,
                None => {
                    self.next_query += 1;
                    let query = ConflictQuery {
                        job: self.job,
                        id: self.next_query,
                        source: info(src, src_path),
                        target: info(dst, dst_path),
                        same_entry: same,
                        allowed: allowed.clone(),
                    };
                    match self.host.conflict(query) {
                        None => return Err(Stop::Cancel),
                        Some((r, for_all)) => {
                            if !allowed.contains(&r) {
                                // An answer that was not on offer is not trusted.
                                return Err(Stop::Cancel);
                            }
                            if for_all && r != Resolution::Cancel {
                                self.sticky_conflict = Some(r);
                            }
                            r
                        }
                    }
                }
            },
        };
        if chosen == Resolution::Cancel {
            return Err(Stop::Cancel);
        }
        Ok(chosen)
    }

    /// A free name next to `name` in `dir`: "name (2).ext", "name (3).ext", …
    pub fn free_name(
        &self,
        dir: BorrowedFd<'_>,
        name: &OsStr,
        is_dir: bool,
    ) -> Result<OsString, E> {
        for n in 2..10_000u32 {
            let candidate = sys::numbered_name(name, n, is_dir);
            match sys::lstat(dir, &candidate) {
                Err(Errno::NOENT) => return Ok(candidate),
                Ok(_) => continue,
                Err(e) => return Err(E::Op(sys::from_errno(e, Path::new(&candidate)))),
            }
        }
        Err(E::Op(sys::error(
            ErrorKind::Exists,
            Path::new(name),
            None,
            "no free name",
        )))
    }

    // ---- the operations -----------------------------------------------------------------

    fn operate(&mut self) -> Result<(), Stop> {
        let operation = self.req.operation.clone();
        match &operation {
            Operation::CreateFile { parent, name } => self.create(parent, name, |dir, name| {
                rustix::fs::openat(
                    dir,
                    name,
                    OFlags::WRONLY
                        | OFlags::CREATE
                        | OFlags::EXCL
                        | OFlags::NOFOLLOW
                        | OFlags::CLOEXEC,
                    Mode::from_bits_truncate(0o666),
                )
                .map(|_| ())
            }),
            Operation::CreateDir { parent, name } => self.create(parent, name, |dir, name| {
                rustix::fs::mkdirat(dir, name, Mode::from_bits_truncate(0o777))
            }),
            Operation::CreateSymlink {
                parent,
                name,
                target,
            } => {
                let target = target.as_os_str().to_owned();
                self.create(parent, name, move |dir, name| {
                    rustix::fs::symlinkat(target.as_os_str(), dir, name)
                })
            }
            Operation::Rename { source, new_name } => self.rename(source, new_name),
            Operation::RenameMany { items } => self.rename_many(items),
            Operation::SetMode { target, mode } => self.set_mode(target, *mode),
            Operation::Copy { sources, dest_dir } => {
                self.transfer_all(Mode2::Copy, sources, dest_dir)
            }
            Operation::Move { sources, dest_dir } => {
                self.transfer_all(Mode2::Move, sources, dest_dir)
            }
            Operation::Delete { sources } => self.delete_all(sources),
            Operation::Link { sources, dest_dir } => self.link_all(sources, dest_dir),
            Operation::Trash {
                sources,
                home_trash,
            } => self.trash_all(sources, home_trash.as_ref()),
            Operation::Restore { items } => self.restore_all(items),
            Operation::Purge { items } => self.purge_all(items),
            Operation::EmptyTrash { trashes } => self.empty_trashes(trashes),
        }
    }

    fn create(
        &mut self,
        parent: &RawPath,
        name: &RawPath,
        make: impl Fn(BorrowedFd<'_>, &OsStr) -> Result<(), Errno>,
    ) -> Result<(), Stop> {
        let target = parent.as_path().join(name.as_os_str());
        self.phase = Phase::Running;
        self.items_total = 1;
        self.set_current(&target);
        let result = self.attempt(|_| {
            sys::check_name(name.as_os_str(), &target)?;
            let dir = sys::open_dir(parent.as_path()).map_err(at(parent.as_path()))?;
            make(dir.as_fd(), name.as_os_str()).map_err(at(&target))
        });
        let status = match result? {
            Some(()) => {
                self.items_done = 1;
                self.done.files += 1;
                ItemStatus::Done
            }
            None => ItemStatus::Failed,
        };
        self.items.push(ItemResult {
            source: RawPath::new(&target),
            target: Some(RawPath::new(&target)),
            status,
        });
        Ok(())
    }

    fn rename(&mut self, source: &Operand, new_name: &RawPath) -> Result<(), Stop> {
        let path = source.path.to_path_buf();
        self.phase = Phase::Running;
        self.items_total = 1;
        self.set_current(&path);
        let result = self.attempt(|s| s.rename_once(source, new_name, &path));
        let (status, target) = match result? {
            Some(target) => {
                self.items_done = 1;
                self.done.files += 1;
                (ItemStatus::Done, Some(RawPath::new(target)))
            }
            None => (ItemStatus::Failed, None),
        };
        self.items.push(ItemResult {
            source: RawPath::new(&path),
            target,
            status,
        });
        Ok(())
    }

    fn set_mode(&mut self, target: &Operand, mode: u32) -> Result<(), Stop> {
        let path = target.path.to_path_buf();
        self.phase = Phase::Running;
        self.items_total = 1;
        self.set_current(&path);
        let result = self.attempt(|s| s.set_mode_once(target, mode, &path));
        let status = match result? {
            Some(()) => {
                self.items_done = 1;
                self.done.files += 1;
                ItemStatus::Done
            }
            None => ItemStatus::Failed,
        };
        self.items.push(ItemResult {
            source: RawPath::new(&path),
            target: None,
            status,
        });
        Ok(())
    }

    fn set_mode_once(&mut self, target: &Operand, mode: u32, path: &Path) -> Res<()> {
        let (parent, name) = sys::split(path)?;
        let dir = sys::open_dir(parent).map_err(at(parent))?;
        // The entry itself, never what a link points to: an open handle on it is what is
        // checked and what is changed.
        let handle = rustix::fs::openat(
            dir.as_fd(),
            name,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(at(path))?;
        let meta = sys::fstat(handle.as_fd()).map_err(at(path))?;
        check_expected(target.expect, &meta, path)?;
        if meta.kind == EntryKind::Symlink {
            return Err(E::Op(sys::error(
                ErrorKind::Unsupported,
                path,
                None,
                "a link has no mode of its own",
            )));
        }
        let wanted = (meta.mode & !0o777) | (mode & 0o777);
        let bits = Mode::from_bits_truncate(wanted);
        // `chmod` on the entry of the handle (a path handle cannot be given to `fchmod`).
        let through = format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&handle));
        match rustix::fs::chmod(through.as_str(), bits) {
            Ok(()) => {}
            // No `/proc`: fall back to the name, which is checked right before.
            Err(Errno::NOENT) => {
                rustix::fs::chmodat(dir.as_fd(), name, bits, rustix::fs::AtFlags::empty())
                    .map_err(at(path))?;
            }
            Err(e) => return Err(E::Op(sys::from_errno(e, path))),
        }
        // Some file systems take the call and ignore it (ntfs-3g without permissions).
        if sys::fstat(handle.as_fd()).is_ok_and(|after| after.mode & 0o777 != mode & 0o777) {
            self.warn(path, Warning::Mode);
        }
        Ok(())
    }

    /// Renames all items or none. Where a new name is the current name of another item, every
    /// item goes through a temporary name first (`.tablion-rename-…`, which the cleanup after a
    /// crash leaves alone, because the entry behind it is the user's). A failing step renames
    /// back what was done.
    fn rename_many(&mut self, items: &[RenameItem]) -> Result<(), Stop> {
        self.phase = Phase::Running;
        self.items_total = items.len() as u64;
        let current = |i: &RenameItem| i.source.path.to_path_buf();
        let target = |i: &RenameItem| current(i).with_file_name(i.new_name.as_os_str());
        // A new name that another item still holds needs the way over a temporary name.
        let clash = items.iter().any(|a| {
            let to = target(a);
            to != current(a) && items.iter().any(|b| current(b) == to)
        });
        // What was done, as (path now, original path), to be undone in reverse.
        let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
        match self.rename_steps(items, clash, &mut done) {
            Ok(()) => {
                for item in items {
                    self.items_done += 1;
                    self.done.files += 1;
                    self.items.push(ItemResult {
                        source: RawPath::new(current(item)),
                        target: Some(RawPath::new(target(item))),
                        status: ItemStatus::Done,
                    });
                }
                Ok(())
            }
            Err(stop) => {
                self.undo(done);
                for item in items {
                    self.items.push(ItemResult {
                        source: RawPath::new(current(item)),
                        target: None,
                        status: ItemStatus::Failed,
                    });
                }
                Err(stop)
            }
        }
    }

    /// Puts the entries back under their old names. Like the way forward it goes over temporary
    /// names, because a swap cannot be undone name by name.
    fn undo(&mut self, done: Vec<(PathBuf, PathBuf)>) {
        let pid = std::process::id();
        let mut parked: Vec<(PathBuf, PathBuf)> = Vec::new();
        for (index, (now, original)) in done.into_iter().enumerate().rev() {
            let temp = RawPath::new(format!(".tablion-rename-{pid}-undo-{index}"));
            match self.rename_once(&Operand::new(&now), &temp, &now) {
                Ok(parked_at) => parked.push((parked_at, original)),
                Err(E::Op(e)) => self.failures.push(e),
                Err(E::Stop(_)) => {}
            }
        }
        for (temp, original) in parked {
            let Some(name) = original.file_name() else {
                continue;
            };
            if let Err(E::Op(e)) =
                self.rename_once(&Operand::new(&temp), &RawPath::new(name), &temp)
            {
                self.failures.push(e);
            }
        }
    }

    fn rename_steps(
        &mut self,
        items: &[RenameItem],
        via_temp: bool,
        done: &mut Vec<(PathBuf, PathBuf)>,
    ) -> Result<(), Stop> {
        let pid = std::process::id();
        let mut placed: Vec<PathBuf> = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let path = item.source.path.to_path_buf();
            self.set_current(&path);
            let name = if via_temp {
                RawPath::new(format!(".tablion-rename-{pid}-{index}"))
            } else {
                item.new_name.clone()
            };
            // Skipping one entry would leave the batch half done: it ends here instead.
            let now = self
                .attempt(|s| s.rename_once(&item.source, &name, &path))?
                .ok_or(Stop::Abort)?;
            if now != path {
                done.push((now.clone(), path));
            }
            placed.push(now);
        }
        if via_temp {
            // Every item is out of the way: now to the final names. What is undone from here on
            // goes back from the final name.
            for (item, temp) in items.iter().zip(placed) {
                self.set_current(&temp);
                let end = self
                    .attempt(|s| s.rename_once(&Operand::new(&temp), &item.new_name, &temp))?
                    .ok_or(Stop::Abort)?;
                if let Some(entry) = done.iter_mut().find(|(now, _)| *now == temp) {
                    entry.0 = end;
                }
            }
        }
        Ok(())
    }

    fn rename_once(&mut self, source: &Operand, new_name: &RawPath, path: &Path) -> Res<PathBuf> {
        let (parent, name) = sys::split(path)?;
        sys::check_name(new_name.as_os_str(), path)?;
        let dir = sys::open_dir(parent).map_err(at(parent))?;
        let meta = sys::lstat(dir.as_fd(), name).map_err(at(path))?;
        check_expected(source.expect, &meta, path)?;
        let target = path.with_file_name(new_name.as_os_str());
        if name == new_name.as_os_str() {
            return Ok(target);
        }
        let dev = meta.ident.dev;
        let linkable = !meta.is_dir();
        let caps = self.caps(dev);
        match sys::rename_new(
            caps,
            dir.as_fd(),
            name,
            dir.as_fd(),
            new_name.as_os_str(),
            linkable,
        ) {
            Ok(weak) => {
                if weak {
                    self.warn(&target, Warning::WeakReplace);
                }
                Ok(target)
            }
            Err(Errno::EXIST) => {
                // On a file system that ignores case, the new name can be the entry itself.
                match sys::lstat(dir.as_fd(), new_name.as_os_str()) {
                    Ok(other) if other.ident == meta.ident => {
                        rustix::fs::renameat(dir.as_fd(), name, dir.as_fd(), new_name.as_os_str())
                            .map_err(at(path))?;
                        Ok(target)
                    }
                    _ => Err(E::Op(sys::from_errno(Errno::EXIST, &target))),
                }
            }
            Err(e) => Err(E::Op(sys::from_errno(e, path))),
        }
    }

    /// Opens the folder an entry is in and checks the entry against what the user chose.
    fn prepare(
        &mut self,
        index: usize,
        operand: &Operand,
        cache: &mut Option<(PathBuf, Rc<OwnedFd>)>,
    ) -> Res<Prepared> {
        let path = operand.path.to_path_buf();
        let (parent, name) = sys::split(&path)?;
        let fd = match cache {
            Some((p, fd)) if p == parent => Rc::clone(fd),
            _ => {
                let fd = Rc::new(sys::open_dir(parent).map_err(at(parent))?);
                *cache = Some((parent.to_owned(), Rc::clone(&fd)));
                fd
            }
        };
        let meta = sys::lstat(fd.as_fd(), name).map_err(at(&path))?;
        check_expected(operand.expect, &meta, &path)?;
        Ok(Prepared {
            index,
            parent: fd,
            name: name.to_owned(),
            path,
            meta,
        })
    }

    /// Checks every source, counts the work.
    pub(super) fn plan(
        &mut self,
        sources: &[Operand],
        dest: Option<Loc<'_>>,
    ) -> Result<Vec<Prepared>, Stop> {
        self.phase = Phase::Planning;
        self.emit_progress(true);
        let mut cache = None;
        let mut ready = Vec::new();
        for (index, operand) in sources.iter().enumerate() {
            self.checkpoint()?;
            self.set_current(operand.path.as_path());
            let prepared = self.attempt(|s| {
                let p = s.prepare(index, operand, &mut cache)?;
                if let (Some(dest), true) = (dest, p.meta.is_dir()) {
                    // The target must not lie inside what is copied (rule R5, section 10).
                    match sys::is_inside(dest.fd, p.meta.ident) {
                        Ok(false) => {}
                        Ok(true) => {
                            return Err(E::Op(sys::error(
                                ErrorKind::IntoItself,
                                &p.path,
                                None,
                                "target lies inside the source",
                            )));
                        }
                        Err(e) => return Err(at(&p.path)(e)),
                    }
                }
                Ok(p)
            })?;
            match prepared {
                Some(p) => ready.push(p),
                None => self.items.push(ItemResult {
                    source: operand.path.clone(),
                    target: None,
                    status: ItemStatus::Failed,
                }),
            }
        }
        for p in &ready {
            self.count(p.parent.as_fd(), &p.name, &p.meta)?;
        }
        Ok(ready)
    }

    /// Adds what is below an entry to the totals. Errors here are not reported: the same entry
    /// is met again when the job runs, and fails properly there.
    fn count(&mut self, dir: BorrowedFd<'_>, name: &OsStr, meta: &Meta) -> Result<(), Stop> {
        self.checkpoint()?;
        self.items_total += 1;
        if meta.kind == EntryKind::File {
            self.bytes_total += meta.size;
        }
        if !meta.is_dir() {
            self.emit_progress(false);
            return Ok(());
        }
        let Ok(sub) = sys::open_subdir(dir, name) else {
            return Ok(());
        };
        let Ok(names) = sys::list(sub.as_fd()) else {
            return Ok(());
        };
        for child in names {
            if let Ok(m) = sys::lstat(sub.as_fd(), &child) {
                self.count(sub.as_fd(), &child, &m)?;
            }
        }
        self.emit_progress(false);
        Ok(())
    }

    fn transfer_all(
        &mut self,
        mode: Mode2,
        sources: &[Operand],
        dest_dir: &RawPath,
    ) -> Result<(), Stop> {
        let dest_path = dest_dir.to_path_buf();
        let dest_fd = match sys::open_dir(&dest_path) {
            Ok(fd) => fd,
            Err(e) => return self.fail_all(sources, sys::from_errno(e, &dest_path)),
        };
        let dest = match sys::fstat(dest_fd.as_fd()) {
            Ok(m) => Loc {
                fd: dest_fd.as_fd(),
                dev: m.ident.dev,
                ino: m.ident.ino,
            },
            Err(e) => return self.fail_all(sources, sys::from_errno(e, &dest_path)),
        };
        let ready = self.plan(sources, Some(dest))?;
        self.phase = Phase::Running;
        self.emit_progress(true);
        let mut results: HashMap<usize, ItemResult> = HashMap::new();
        let mut stop = None;
        for p in &ready {
            if let Err(s) = self.checkpoint() {
                stop = Some(s);
                break;
            }
            self.set_current(&p.path);
            let target = dest_path.join(&p.name);
            let outcome = self.transfer_top(mode, p, dest, &target);
            match outcome {
                Ok((status, target)) => {
                    results.insert(
                        p.index,
                        ItemResult {
                            source: RawPath::new(&p.path),
                            target,
                            status,
                        },
                    );
                }
                Err(s) => {
                    stop = Some(s);
                    break;
                }
            }
        }
        for p in &ready {
            let item = results.remove(&p.index).unwrap_or(ItemResult {
                source: RawPath::new(&p.path),
                target: None,
                status: ItemStatus::Untouched,
            });
            self.items.push(item);
        }
        match stop {
            Some(s) => Err(s),
            None => Ok(()),
        }
    }

    fn transfer_top(
        &mut self,
        mode: Mode2,
        p: &Prepared,
        dest: Loc<'_>,
        target: &Path,
    ) -> Result<(ItemStatus, Option<RawPath>), Stop> {
        // Moving an entry onto its own place changes nothing.
        if mode == Mode2::Move
            && p.name.as_os_str() == target.file_name().unwrap_or_default()
            && sys::fstat(p.parent.as_fd()).is_ok_and(|here| {
                here.ident
                    == (Identity {
                        dev: dest.dev,
                        ino: dest.ino,
                    })
            })
        {
            return Ok((ItemStatus::Done, Some(RawPath::new(&p.path))));
        }
        let name = p.name.clone();
        let result = self.attempt(|s| {
            s.transfer(
                mode,
                p.parent.as_fd(),
                &name,
                &p.path,
                Some(p.meta.ident),
                dest,
                &name,
                target,
            )
        })?;
        Ok(match result {
            Some(t) => (t.status, t.target.map(RawPath::new)),
            None => (ItemStatus::Failed, None),
        })
    }

    pub(super) fn fail_all(&mut self, sources: &[Operand], error: OpError) -> Result<(), Stop> {
        // Without the target folder nothing can be done; every source stays untouched.
        self.failures.push(error);
        for s in sources {
            self.items.push(ItemResult {
                source: s.path.clone(),
                target: None,
                status: ItemStatus::Untouched,
            });
        }
        Err(Stop::Abort)
    }

    fn delete_all(&mut self, sources: &[Operand]) -> Result<(), Stop> {
        let ready = self.plan(sources, None)?;
        self.phase = Phase::Running;
        self.emit_progress(true);
        let mut results: HashMap<usize, ItemStatus> = HashMap::new();
        let mut stop = None;
        for p in &ready {
            if let Err(s) = self.checkpoint() {
                stop = Some(s);
                break;
            }
            self.set_current(&p.path);
            let name = p.name.clone();
            let r =
                self.attempt(|s| s.remove(p.parent.as_fd(), &name, &p.path, Some(p.meta.ident)));
            match r {
                Ok(Some(status)) => {
                    results.insert(p.index, status);
                }
                Ok(None) => {
                    results.insert(p.index, ItemStatus::Failed);
                }
                Err(s) => {
                    stop = Some(s);
                    break;
                }
            }
        }
        for p in &ready {
            self.items.push(ItemResult {
                source: RawPath::new(&p.path),
                target: None,
                status: results.remove(&p.index).unwrap_or(ItemStatus::Untouched),
            });
        }
        match stop {
            Some(s) => Err(s),
            None => Ok(()),
        }
    }

    fn link_all(&mut self, sources: &[Operand], dest_dir: &RawPath) -> Result<(), Stop> {
        let dest_path = dest_dir.to_path_buf();
        let dest_fd = match sys::open_dir(&dest_path) {
            Ok(fd) => fd,
            Err(e) => return self.fail_all(sources, sys::from_errno(e, &dest_path)),
        };
        let dest = match sys::fstat(dest_fd.as_fd()) {
            Ok(m) => Loc {
                fd: dest_fd.as_fd(),
                dev: m.ident.dev,
                ino: m.ident.ino,
            },
            Err(e) => return self.fail_all(sources, sys::from_errno(e, &dest_path)),
        };
        let ready = self.plan(sources, None)?;
        self.items_total = ready.len() as u64;
        self.phase = Phase::Running;
        self.emit_progress(true);
        let mut results: HashMap<usize, ItemResult> = HashMap::new();
        let mut stop = None;
        for p in &ready {
            if let Err(s) = self.checkpoint() {
                stop = Some(s);
                break;
            }
            self.set_current(&p.path);
            let name = p.name.clone();
            let r = self.attempt(|s| s.link_one(p, dest, &name, &dest_path));
            match r {
                Ok(Some(item)) => {
                    results.insert(p.index, item);
                }
                Ok(None) => {
                    results.insert(
                        p.index,
                        ItemResult {
                            source: RawPath::new(&p.path),
                            target: None,
                            status: ItemStatus::Failed,
                        },
                    );
                }
                Err(s) => {
                    stop = Some(s);
                    break;
                }
            }
        }
        for p in &ready {
            let item = results.remove(&p.index).unwrap_or(ItemResult {
                source: RawPath::new(&p.path),
                target: None,
                status: ItemStatus::Untouched,
            });
            self.items.push(item);
        }
        match stop {
            Some(s) => Err(s),
            None => Ok(()),
        }
    }

    fn link_one(
        &mut self,
        p: &Prepared,
        dest: Loc<'_>,
        name: &OsStr,
        dest_path: &Path,
    ) -> Res<ItemResult> {
        // The link points to the absolute path, as written, not to a resolved one (rule R7).
        let absolute = std::path::absolute(&p.path).map_err(|e| {
            E::Op(sys::error(
                ErrorKind::Io,
                &p.path,
                e.raw_os_error(),
                &e.to_string(),
            ))
        })?;
        let tmp = self.next_temp();
        rustix::fs::symlinkat(absolute.as_os_str(), dest.fd, tmp.as_os_str())
            .map_err(at(&dest_path.join(&tmp)))?;
        let mut as_link = p.meta;
        as_link.kind = EntryKind::Symlink;
        let target = dest_path.join(name);
        let placed = self.place(dest, &tmp, name, &target, &as_link, &p.path, false)?;
        Ok(match placed {
            Some(path) => {
                self.items_done += 1;
                self.done.files += 1;
                ItemResult {
                    source: RawPath::new(&p.path),
                    target: Some(RawPath::new(path)),
                    status: ItemStatus::Done,
                }
            }
            None => ItemResult {
                source: RawPath::new(&p.path),
                target: None,
                status: ItemStatus::Skipped,
            },
        })
    }

    /// Puts the finished temporary entry `tmp` under its name. A name that turns out to be
    /// taken is settled; on a skip the temporary entry is removed. Returns the final path, or
    /// `None` if skipped.
    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        dst: Loc<'_>,
        tmp: &OsStr,
        name: &OsStr,
        path: &Path,
        src: &Meta,
        src_path: &Path,
        mut overwrite: bool,
    ) -> Res<Option<PathBuf>> {
        let mut name = name.to_owned();
        let mut path = path.to_owned();
        loop {
            self.hooks.before_place(&path);
            let result = if overwrite {
                rustix::fs::renameat(dst.fd, tmp, dst.fd, name.as_os_str()).map(|()| false)
            } else {
                let linkable = true;
                let caps = self.caps(dst.dev);
                sys::rename_new(caps, dst.fd, tmp, dst.fd, name.as_os_str(), linkable)
            };
            match result {
                Ok(weak) => {
                    if weak {
                        self.warn(&path, Warning::WeakReplace);
                    }
                    return Ok(Some(path));
                }
                Err(Errno::EXIST) if !overwrite => {
                    // Something appeared under this name while the data was being written.
                    let existing = match sys::lstat(dst.fd, name.as_os_str()) {
                        Ok(m) => m,
                        Err(Errno::NOENT) => continue,
                        Err(e) => {
                            self.discard(dst.fd, tmp);
                            return Err(at(&path)(e));
                        }
                    };
                    let resolution = match self.settle(src, src_path, &existing, &path) {
                        Ok(r) => r,
                        Err(s) => {
                            self.discard(dst.fd, tmp);
                            return Err(E::Stop(s));
                        }
                    };
                    match resolution {
                        Resolution::Overwrite => overwrite = true,
                        Resolution::KeepBoth => {
                            let free = self.free_name(dst.fd, name.as_os_str(), src.is_dir());
                            match free {
                                Ok(n) => {
                                    path = path.with_file_name(&n);
                                    name = n;
                                }
                                Err(e) => {
                                    self.discard(dst.fd, tmp);
                                    return Err(e);
                                }
                            }
                        }
                        _ => {
                            self.discard(dst.fd, tmp);
                            return Ok(None);
                        }
                    }
                }
                Err(e) => {
                    self.discard(dst.fd, tmp);
                    return Err(at(&path)(e));
                }
            }
        }
    }

    /// Removes a temporary entry that is not needed any more.
    pub fn discard(&mut self, dir: BorrowedFd<'_>, tmp: &OsStr) {
        let _ = rustix::fs::unlinkat(dir, tmp, AtFlags::empty());
    }
}

pub(super) fn info(meta: &Meta, path: &Path) -> EntryInfo {
    EntryInfo {
        path: RawPath::new(path),
        kind: meta.kind,
        size: meta.size,
        modified: meta.mtime.0,
    }
}

/// Rule R5: the object behind the path must be the one that was chosen.
pub(super) fn check_expected(expect: Option<Identity>, meta: &Meta, path: &Path) -> Result<(), E> {
    match expect {
        Some(want) if want != meta.ident => Err(E::Op(sys::error(
            ErrorKind::Changed,
            path,
            None,
            "the entry is not the one that was chosen",
        ))),
        _ => Ok(()),
    }
}
