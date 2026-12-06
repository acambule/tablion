//! The trash (freedesktop specification): moving entries in, taking them out again, emptying.
//! What is listed and how the info files read is in `kit_fs::trash`.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use kit_fs::trash as spec;
use rustix::fs::{AtFlags, Mode, OFlags};
use rustix::io::Errno;

use super::protocol::*;
use super::run::{E, Loc, Mode2, Prepared, Res, Runner, Stop, at};
use super::sys;

/// A name in `files` leaves room for the `.trashinfo` suffix.
const MAX_STORED: usize = sys::MAX_NAME - ".trashinfo".len();

fn io_error(e: &std::io::Error, path: &Path) -> E {
    E::Op(sys::error(
        ErrorKind::Io,
        path,
        e.raw_os_error(),
        &e.to_string(),
    ))
}

/// Refuses paths that are not an entry of a trash: the engine must never "purge" or "restore"
/// an arbitrary file. Returns the trash folder and the stored name.
fn in_trash(path: &Path) -> Result<(PathBuf, OsString), E> {
    let refuse = |why: &str| E::Op(sys::error(ErrorKind::Unsupported, path, None, why));
    let name = path.file_name().ok_or_else(|| refuse("no name"))?;
    let files = path.parent().ok_or_else(|| refuse("not in a trash"))?;
    if files.file_name() != Some(OsStr::new("files")) {
        return Err(refuse("not in a trash"));
    }
    let trash = files.parent().ok_or_else(|| refuse("not in a trash"))?;
    if !trash.join("info").is_dir() {
        return Err(refuse("not in a trash"));
    }
    Ok((trash.to_owned(), name.to_owned()))
}

impl Runner<'_> {
    /// Runs `one` for every prepared source and collects the results in order.
    fn each(
        &mut self,
        ready: &[Prepared],
        mut one: impl FnMut(&mut Self, &Prepared) -> Res<(ItemStatus, Option<PathBuf>)>,
    ) -> Result<(), Stop> {
        self.phase_running();
        let mut results: HashMap<usize, ItemResult> = HashMap::new();
        let mut stop = None;
        for p in ready {
            if let Err(s) = self.checkpoint() {
                stop = Some(s);
                break;
            }
            self.set_current(&p.path);
            let r = match self.attempt(|s| one(s, p)) {
                Ok(r) => r,
                Err(s) => {
                    stop = Some(s);
                    break;
                }
            };
            let (status, target) = r.unwrap_or((ItemStatus::Failed, None));
            results.insert(
                p.index,
                ItemResult {
                    source: RawPath::new(&p.path),
                    target: target.map(RawPath::from),
                    status,
                },
            );
        }
        for p in ready {
            let item = results.remove(&p.index).unwrap_or(ItemResult {
                source: RawPath::new(&p.path),
                target: None,
                status: ItemStatus::Untouched,
            });
            self.items.push(item);
        }
        stop.map_or(Ok(()), Err)
    }

    // ---- into the trash ------------------------------------------------------------------

    pub fn trash_all(&mut self, sources: &[Operand], home: Option<&RawPath>) -> Result<(), Stop> {
        let Some(home) = home.map(RawPath::to_path_buf).or_else(spec::home_trash) else {
            return self.fail_all(
                sources,
                sys::error(ErrorKind::NotFound, Path::new(""), None, "no home trash"),
            );
        };
        let ready = self.plan(sources, None)?;
        // Read once per job; only used for entries on other drives.
        let mounts = std::fs::read_to_string("/proc/self/mountinfo")
            .map(|t| kit_fs::Mounts::parse(&t))
            .unwrap_or_default();
        self.each(&ready, |s, p| s.trash_one(p, &home, &mounts))
    }

    /// The trash folder for an entry, and the folder its paths are relative to.
    fn choose_trash(
        &mut self,
        path: &Path,
        dev: u64,
        home: &Path,
        mounts: &kit_fs::Mounts,
    ) -> Res<(PathBuf, Option<PathBuf>)> {
        let home_dev = |s: &mut Self| -> Res<u64> {
            sys::mkdir_p(home, 0o700).map_err(at(home))?;
            let fd = sys::open_dir(home).map_err(at(home))?;
            let _ = s;
            Ok(sys::fstat(fd.as_fd()).map_err(at(home))?.ident.dev)
        };
        if home_dev(self)? == dev {
            return Ok((home.to_owned(), None));
        }
        let absolute = std::path::absolute(path).map_err(|e| io_error(&e, path))?;
        if let Some(top) = mounts.of(&absolute) {
            let same_drive = sys::open_dir(top)
                .and_then(|fd| sys::fstat(fd.as_fd()))
                .is_ok_and(|m| m.ident.dev == dev);
            if same_drive {
                let uid = spec::uid();
                let shared = top.join(".Trash");
                let candidate = if spec::is_valid_shared(&shared) {
                    shared.join(uid.to_string())
                } else {
                    top.join(format!(".Trash-{uid}"))
                };
                if sys::mkdir_p(&candidate, 0o700).is_ok() {
                    return Ok((candidate, Some(top.to_owned())));
                }
            }
        }
        // No trash on that drive: the one at home, which means copying (and checking).
        Ok((home.to_owned(), None))
    }

    fn trash_one(
        &mut self,
        p: &Prepared,
        home: &Path,
        mounts: &kit_fs::Mounts,
    ) -> Res<(ItemStatus, Option<PathBuf>)> {
        use std::os::fd::AsFd as _;
        let now = sys::lstat(p.parent.as_fd(), &p.name).map_err(at(&p.path))?;
        if now.ident != p.meta.ident {
            return Err(E::Op(sys::error(
                ErrorKind::Changed,
                &p.path,
                None,
                "entry was replaced",
            )));
        }
        let (trash, top) = self.choose_trash(&p.path, p.meta.ident.dev, home, mounts)?;
        sys::mkdir_p(&trash.join("files"), 0o700).map_err(at(&trash))?;
        sys::mkdir_p(&trash.join("info"), 0o700).map_err(at(&trash))?;
        let files = sys::open_dir(&trash.join("files")).map_err(at(&trash))?;
        let info = sys::open_dir(&trash.join("info")).map_err(at(&trash))?;
        let files_meta = sys::fstat(files.as_fd()).map_err(at(&trash))?;

        // What the info file says about the place the entry came from.
        let absolute = std::path::absolute(&p.path).map_err(|e| io_error(&e, &p.path))?;
        let recorded = match &top {
            Some(top) => absolute.strip_prefix(top).unwrap_or(&absolute).to_owned(),
            None => absolute.clone(),
        };
        let text = spec::format_info(&recorded, spec::DeletionDate::now());

        // Reserve a name: the info file is created first, and never replaces another.
        let base_name = {
            let bytes = p.name.as_bytes();
            OsStr::from_bytes(bytes.get(..bytes.len().min(MAX_STORED)).unwrap_or(bytes))
        };
        let mut stored = base_name.to_owned();
        let mut n = 1u32;
        loop {
            if sys::lstat(files.as_fd(), &stored).is_err_and(|e| e == Errno::NOENT) {
                let mut info_name = stored.clone();
                info_name.push(".trashinfo");
                match rustix::fs::openat(
                    info.as_fd(),
                    info_name.as_os_str(),
                    OFlags::WRONLY
                        | OFlags::CREATE
                        | OFlags::EXCL
                        | OFlags::NOFOLLOW
                        | OFlags::CLOEXEC,
                    Mode::from_bits_truncate(0o600),
                ) {
                    Ok(fd) => {
                        let written = rustix::io::write(&fd, text.as_bytes());
                        if written.is_err() || rustix::fs::fsync(&fd).is_err() {
                            let _ = rustix::fs::unlinkat(
                                info.as_fd(),
                                info_name.as_os_str(),
                                AtFlags::empty(),
                            );
                            return Err(at(&trash)(Errno::IO));
                        }
                        break;
                    }
                    Err(Errno::EXIST) => {}
                    Err(e) => return Err(at(&trash.join("info"))(e)),
                }
            }
            n += 1;
            if n > 10_000 {
                return Err(E::Op(sys::error(
                    ErrorKind::Exists,
                    &p.path,
                    None,
                    "no free name in the trash",
                )));
            }
            stored = sys::numbered_name(base_name, n, false);
        }
        let undo = |info: &rustix::fd::OwnedFd, stored: &OsStr| {
            let mut info_name = stored.to_owned();
            info_name.push(".trashinfo");
            let _ = rustix::fs::unlinkat(info.as_fd(), info_name.as_os_str(), AtFlags::empty());
        };
        let target = trash.join("files").join(&stored);
        let caps = self.caps(files_meta.ident.dev);
        match sys::rename_new(
            caps,
            p.parent.as_fd(),
            &p.name,
            files.as_fd(),
            &stored,
            !p.meta.is_dir(),
        ) {
            Ok(weak) => {
                if weak {
                    self.warn(&target, Warning::WeakReplace);
                }
                self.count_item(&p.meta);
                Ok((ItemStatus::Done, Some(target)))
            }
            Err(Errno::XDEV) => {
                // Only the trash at home is left for this drive: copy, check, delete.
                let dst = Loc {
                    fd: files.as_fd(),
                    dev: files_meta.ident.dev,
                    ino: files_meta.ident.ino,
                };
                let moved = self.transfer(
                    Mode2::Move,
                    p.parent.as_fd(),
                    &p.name,
                    &p.path,
                    Some(p.meta.ident),
                    dst,
                    &stored,
                    &target,
                );
                match moved {
                    Ok(t) if t.status == ItemStatus::Done => Ok((ItemStatus::Done, Some(target))),
                    Ok(t) => {
                        // Not all of it moved: the entries that did are in the trash, with
                        // their info; the rest is where it was.
                        if t.status == ItemStatus::Skipped {
                            undo(&info, &stored);
                        }
                        Ok((t.status, Some(target)))
                    }
                    Err(e) => {
                        if !target.exists() {
                            undo(&info, &stored);
                        }
                        Err(e)
                    }
                }
            }
            Err(e) => {
                undo(&info, &stored);
                Err(at(&p.path)(e))
            }
        }
    }

    // ---- out of the trash --------------------------------------------------------------------

    pub fn restore_all(&mut self, items: &[Operand]) -> Result<(), Stop> {
        let ready = self.plan(items, None)?;
        self.each(&ready, |s, p| s.restore_one(p))
    }

    fn restore_one(&mut self, p: &Prepared) -> Res<(ItemStatus, Option<PathBuf>)> {
        let (trash, stored) = in_trash(&p.path)?;
        let info_path = spec::info_path(&trash, &stored);
        let text = std::fs::read(&info_path).map_err(|e| io_error(&e, &info_path))?;
        let info = spec::parse_info(&String::from_utf8_lossy(&text)).ok_or_else(|| {
            E::Op(sys::error(
                ErrorKind::Unsupported,
                &p.path,
                None,
                "the info file has no usable path",
            ))
        })?;
        let original = if info.path.is_absolute() {
            info.path
        } else {
            match spec::top_of(&trash, None) {
                Some(top) => top.join(info.path),
                None => {
                    return Err(E::Op(sys::error(
                        ErrorKind::Unsupported,
                        &p.path,
                        None,
                        "relative path in the home trash",
                    )));
                }
            }
        };
        let (parent, name) = sys::split(&original)?;
        sys::check_name(name, &original)?;
        // The folder it came from may be gone.
        sys::mkdir_p(parent, 0o777).map_err(at(parent))?;
        let dir = sys::open_dir(parent).map_err(at(parent))?;
        let dm = sys::fstat(dir.as_fd()).map_err(at(parent))?;
        let dst = Loc {
            fd: dir.as_fd(),
            dev: dm.ident.dev,
            ino: dm.ident.ino,
        };
        let moved = self.transfer(
            Mode2::Move,
            p.parent.as_fd(),
            &p.name,
            &p.path,
            Some(p.meta.ident),
            dst,
            name,
            &original,
        )?;
        if moved.status == ItemStatus::Done {
            // Gone from the trash: its description goes too.
            let _ = std::fs::remove_file(&info_path);
        }
        Ok((moved.status, moved.target))
    }

    // ---- for good ----------------------------------------------------------------------------

    pub fn purge_all(&mut self, items: &[Operand]) -> Result<(), Stop> {
        let ready = self.plan(items, None)?;
        self.each(&ready, |s, p| {
            let (trash, stored) = in_trash(&p.path)?;
            let status = s.remove(p.parent.as_fd(), &p.name, &p.path, Some(p.meta.ident))?;
            if status == ItemStatus::Done {
                remove_info(&trash, &stored)?;
            }
            Ok((status, None))
        })
    }

    pub fn empty_trashes(&mut self, trashes: &[RawPath]) -> Result<(), Stop> {
        self.items_total = trashes.len() as u64;
        self.each_trash(trashes)
    }

    fn each_trash(&mut self, trashes: &[RawPath]) -> Result<(), Stop> {
        self.phase_running();
        let mut stop = None;
        for t in trashes {
            let path = t.to_path_buf();
            let mut status = ItemStatus::Untouched;
            if stop.is_none() {
                match self.checkpoint() {
                    Err(s) => stop = Some(s),
                    Ok(()) => {
                        self.set_current(&path);
                        match self.attempt(|s| s.empty_one(&path)) {
                            Ok(r) => status = r.unwrap_or(ItemStatus::Failed),
                            Err(s) => stop = Some(s),
                        }
                    }
                }
            }
            self.items.push(ItemResult {
                source: t.clone(),
                target: None,
                status,
            });
        }
        stop.map_or(Ok(()), Err)
    }

    fn empty_one(&mut self, trash: &Path) -> Res<ItemStatus> {
        // Only a trash folder is emptied, never an arbitrary one.
        if !trash.join("files").is_dir() && !trash.join("info").is_dir() {
            return Err(E::Op(sys::error(
                ErrorKind::Unsupported,
                trash,
                None,
                "not a trash",
            )));
        }
        let mut complete = true;
        for (sub, is_files) in [("files", true), ("info", false)] {
            let dir_path = trash.join(sub);
            let dir = match sys::open_dir(&dir_path) {
                Ok(d) => d,
                Err(Errno::NOENT) => continue,
                Err(e) => return Err(at(&dir_path)(e)),
            };
            for name in sys::list(dir.as_fd()).map_err(at(&dir_path))? {
                let path = dir_path.join(&name);
                // The info file follows its entry; what is left over in `info` is removed.
                let r = self.attempt(|s| s.remove(dir.as_fd(), &name, &path, None))?;
                if r != Some(ItemStatus::Done) {
                    complete = false;
                } else if is_files {
                    remove_info(trash, &name)?;
                }
            }
        }
        self.items_done += 1;
        Ok(if complete {
            ItemStatus::Done
        } else {
            ItemStatus::Partial
        })
    }
}

fn remove_info(trash: &Path, stored: &OsStr) -> Res<()> {
    let path = spec::info_path(trash, stored);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(io_error(&e, &path)),
    }
}
