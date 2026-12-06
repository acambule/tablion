//! Copying, moving and deleting entries, folder by folder, with open folders only.

use std::ffi::{OsStr, OsString};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Mode};
use rustix::io::Errno;

use super::protocol::*;
use super::run::{E, Loc, Mode2, Res, Runner, Stop, at, check_expected};
use super::sys::{self, Meta};

pub(super) struct Transferred {
    pub status: ItemStatus,
    pub target: Option<PathBuf>,
}

impl Transferred {
    fn done(target: PathBuf) -> Self {
        Self {
            status: ItemStatus::Done,
            target: Some(target),
        }
    }

    fn skipped() -> Self {
        Self {
            status: ItemStatus::Skipped,
            target: None,
        }
    }
}

impl Runner<'_> {
    /// Copies or moves one entry (and what is in it) from `src_dir/name` to `dst/dst_name`.
    #[allow(clippy::too_many_arguments)]
    pub fn transfer(
        &mut self,
        mode: Mode2,
        src_dir: BorrowedFd<'_>,
        name: &OsStr,
        src_path: &Path,
        expect: Option<Identity>,
        dst: Loc<'_>,
        dst_name: &OsStr,
        dst_path: &Path,
    ) -> Res<Transferred> {
        self.checkpoint()?;
        self.set_current(src_path);
        let m = sys::lstat(src_dir, name).map_err(at(src_path))?;
        check_expected(expect, &m, src_path)?;
        match m.kind {
            EntryKind::Dir => {
                self.transfer_dir(mode, src_dir, name, src_path, &m, dst, dst_name, dst_path)
            }
            EntryKind::File | EntryKind::Symlink | EntryKind::Fifo => {
                self.transfer_leaf(mode, src_dir, name, src_path, &m, dst, dst_name, dst_path)
            }
            _ => {
                // Sockets and devices cannot be copied by an ordinary user, and a socket
                // means nothing as a file.
                self.warn(src_path, Warning::Skipped);
                Ok(Transferred::skipped())
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Tries to move by renaming. `Ok(Some)` done, `Ok(None)` the name is taken or the move
    /// crosses devices (the caller goes on), `Err` failed.
    fn try_rename(
        &mut self,
        src_dir: BorrowedFd<'_>,
        name: &OsStr,
        src_path: &Path,
        m: &Meta,
        dst: Loc<'_>,
        dst_name: &OsStr,
        dst_path: &Path,
    ) -> Res<Option<Result<(), Errno>>> {
        let caps = self.caps(dst.dev);
        match sys::rename_new(caps, src_dir, name, dst.fd, dst_name, !m.is_dir()) {
            Ok(weak) => {
                if weak {
                    self.warn(dst_path, Warning::WeakReplace);
                }
                Ok(Some(Ok(())))
            }
            Err(e @ (Errno::EXIST | Errno::XDEV)) => Ok(Some(Err(e))),
            Err(e) => Err(at(src_path)(e)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn transfer_leaf(
        &mut self,
        mode: Mode2,
        src_dir: BorrowedFd<'_>,
        name: &OsStr,
        src_path: &Path,
        m: &Meta,
        dst: Loc<'_>,
        dst_name: &OsStr,
        dst_path: &Path,
    ) -> Res<Transferred> {
        let mut dst_name: OsString = dst_name.to_owned();
        let mut dst_path = dst_path.to_owned();
        let mut overwrite = false;
        // Settle the name before any data is written; the name is checked again when the
        // finished file is put in its place.
        loop {
            match sys::lstat(dst.fd, &dst_name) {
                Err(Errno::NOENT) => {
                    if mode == Mode2::Move {
                        match self
                            .try_rename(src_dir, name, src_path, m, dst, &dst_name, &dst_path)?
                        {
                            Some(Ok(())) => return Ok(self.moved(m, dst_path)),
                            Some(Err(Errno::EXIST)) => continue,
                            _ => {}
                        }
                    }
                    break;
                }
                Err(e) => return Err(at(&dst_path)(e)),
                Ok(existing) => {
                    if mode == Mode2::Move
                        && existing.ident == m.ident
                        && src_dir_is(src_dir, dst.fd)
                        && name == dst_name.as_os_str()
                    {
                        return Ok(Transferred::done(dst_path));
                    }
                    match self.settle(m, src_path, &existing, &dst_path)? {
                        Resolution::Overwrite => {
                            overwrite = true;
                            if mode == Mode2::Move {
                                match rustix::fs::renameat(
                                    src_dir,
                                    name,
                                    dst.fd,
                                    dst_name.as_os_str(),
                                ) {
                                    Ok(()) => return Ok(self.moved(m, dst_path)),
                                    Err(Errno::XDEV) => {}
                                    Err(e) => return Err(at(src_path)(e)),
                                }
                            }
                            break;
                        }
                        Resolution::KeepBoth => {
                            let free = self.free_name(dst.fd, &dst_name, false)?;
                            dst_path = dst_path.with_file_name(&free);
                            dst_name = free;
                        }
                        _ => return Ok(Transferred::skipped()),
                    }
                }
            }
        }

        let tmp = self.next_temp();
        let tmp_path = dst_path.with_file_name(&tmp);
        match m.kind {
            EntryKind::File => {
                self.copy_file_data(src_dir, name, src_path, m, dst, &tmp, &tmp_path, mode)?
            }
            EntryKind::Symlink => {
                let target =
                    rustix::fs::readlinkat(src_dir, name, Vec::new()).map_err(at(src_path))?;
                rustix::fs::symlinkat(target.as_c_str(), dst.fd, tmp.as_os_str())
                    .map_err(at(&tmp_path))?;
                self.preserve_link(dst.fd, &tmp, m);
            }
            _ => {
                rustix::fs::mknodat(
                    dst.fd,
                    tmp.as_os_str(),
                    FileType::Fifo,
                    Mode::from_bits_truncate(m.mode),
                    0,
                )
                .map_err(at(&tmp_path))?;
                let _ = rustix::fs::chmodat(
                    dst.fd,
                    tmp.as_os_str(),
                    Mode::from_bits_truncate(m.mode),
                    AtFlags::empty(),
                );
                self.preserve_link(dst.fd, &tmp, m);
            }
        }
        let Some(final_path) =
            self.place(dst, &tmp, &dst_name, &dst_path, m, src_path, overwrite)?
        else {
            return Ok(Transferred::skipped());
        };
        self.items_done += 1;
        self.done.files += 1;
        if m.kind == EntryKind::File {
            self.done.bytes += m.size;
        }
        self.emit_progress(false);
        if mode == Mode2::Move {
            let removed = self.remove_moved(src_dir, name, src_path, m)?;
            return Ok(Transferred {
                status: if removed {
                    ItemStatus::Done
                } else {
                    ItemStatus::Partial
                },
                target: Some(final_path),
            });
        }
        Ok(Transferred::done(final_path))
    }

    /// Bookkeeping for a move that was a rename.
    fn moved(&mut self, m: &Meta, target: PathBuf) -> Transferred {
        self.items_done += 1;
        if m.kind == EntryKind::File {
            self.done.bytes += m.size;
            self.bytes_done += m.size;
        }
        if m.is_dir() {
            self.done.dirs += 1;
        } else {
            self.done.files += 1;
        }
        self.emit_progress(false);
        Transferred::done(target)
    }

    /// Removes the source of a move once its copy is complete and checked. A source that
    /// changed since is left in place.
    fn remove_moved(
        &mut self,
        src_dir: BorrowedFd<'_>,
        name: &OsStr,
        src_path: &Path,
        m: &Meta,
    ) -> Res<bool> {
        match sys::lstat(src_dir, name) {
            Ok(now) if now.ident == m.ident && now.size == m.size && now.mtime == m.mtime => {
                rustix::fs::unlinkat(src_dir, name, AtFlags::empty()).map_err(at(src_path))?;
                Ok(true)
            }
            Ok(_) => {
                self.warn(src_path, Warning::SourceKept);
                Ok(false)
            }
            Err(Errno::NOENT) => Ok(true),
            Err(e) => Err(at(src_path)(e)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn transfer_dir(
        &mut self,
        mode: Mode2,
        src_dir: BorrowedFd<'_>,
        name: &OsStr,
        src_path: &Path,
        m: &Meta,
        dst: Loc<'_>,
        dst_name: &OsStr,
        dst_path: &Path,
    ) -> Res<Transferred> {
        let mut dst_name: OsString = dst_name.to_owned();
        let mut dst_path = dst_path.to_owned();
        let created;
        loop {
            match sys::lstat(dst.fd, &dst_name) {
                Err(Errno::NOENT) => {
                    if mode == Mode2::Move {
                        match self
                            .try_rename(src_dir, name, src_path, m, dst, &dst_name, &dst_path)?
                        {
                            Some(Ok(())) => return Ok(self.moved(m, dst_path)),
                            Some(Err(Errno::EXIST)) => continue,
                            _ => {}
                        }
                    }
                    // Private until it is complete; the final mode is set at the end.
                    match rustix::fs::mkdirat(
                        dst.fd,
                        dst_name.as_os_str(),
                        Mode::from_bits_truncate(0o700),
                    ) {
                        Ok(()) => {
                            created = true;
                            break;
                        }
                        Err(Errno::EXIST) => continue,
                        Err(e) => return Err(at(&dst_path)(e)),
                    }
                }
                Err(e) => return Err(at(&dst_path)(e)),
                Ok(existing) => {
                    if existing.ident == m.ident
                        && mode == Mode2::Move
                        && name == dst_name.as_os_str()
                        && src_dir_is(src_dir, dst.fd)
                    {
                        return Ok(Transferred::done(dst_path));
                    }
                    match self.settle(m, src_path, &existing, &dst_path)? {
                        Resolution::Merge => {
                            created = false;
                            break;
                        }
                        Resolution::KeepBoth => {
                            let free = self.free_name(dst.fd, &dst_name, true)?;
                            dst_path = dst_path.with_file_name(&free);
                            dst_name = free;
                        }
                        _ => return Ok(Transferred::skipped()),
                    }
                }
            }
        }

        let src_sub = sys::open_subdir(src_dir, name).map_err(at(src_path))?;
        let sm = sys::fstat(src_sub.as_fd()).map_err(at(src_path))?;
        if sm.ident != m.ident {
            return Err(E::Op(sys::error(
                ErrorKind::Changed,
                src_path,
                None,
                "folder was replaced",
            )));
        }
        let dst_sub = sys::open_subdir(dst.fd, &dst_name).map_err(at(&dst_path))?;
        let dst_meta = sys::fstat(dst_sub.as_fd()).map_err(at(&dst_path))?;
        let inner = Loc {
            fd: dst_sub.as_fd(),
            dev: dst_meta.ident.dev,
            ino: dst_meta.ident.ino,
        };
        // A folder that is part of its own target would never end.
        if dst_meta.ident == sm.ident {
            return Err(E::Op(sys::error(
                ErrorKind::IntoItself,
                src_path,
                None,
                "folder onto itself",
            )));
        }
        let children = sys::list(src_sub.as_fd()).map_err(at(src_path))?;
        let mut complete = true;
        for child in children {
            let status = self.child(
                mode,
                src_sub.as_fd(),
                &child,
                &src_path.join(&child),
                inner,
                &child,
                &dst_path.join(&child),
            )?;
            if status != ItemStatus::Done {
                complete = false;
            }
        }
        if created {
            self.preserve(src_sub.as_fd(), dst_sub.as_fd(), &sm, &dst_path);
            self.done.dirs += 1;
        }
        self.items_done += 1;
        self.emit_progress(false);
        if mode == Mode2::Move && complete {
            match rustix::fs::unlinkat(src_dir, name, AtFlags::REMOVEDIR) {
                Ok(()) => {}
                Err(Errno::NOTEMPTY) => {
                    self.warn(src_path, Warning::SourceKept);
                    complete = false;
                }
                Err(e) => return Err(at(src_path)(e)),
            }
        }
        Ok(Transferred {
            status: if complete {
                ItemStatus::Done
            } else {
                ItemStatus::Partial
            },
            target: Some(dst_path),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn child(
        &mut self,
        mode: Mode2,
        src_dir: BorrowedFd<'_>,
        name: &OsStr,
        src_path: &Path,
        dst: Loc<'_>,
        dst_name: &OsStr,
        dst_path: &Path,
    ) -> Result<ItemStatus, Stop> {
        let r = self.attempt(|s| {
            s.transfer(mode, src_dir, name, src_path, None, dst, dst_name, dst_path)
        })?;
        Ok(r.map_or(ItemStatus::Failed, |t| t.status))
    }

    /// Deletes an entry for good. A link is removed, never what it points to.
    pub fn remove(
        &mut self,
        dir: BorrowedFd<'_>,
        name: &OsStr,
        path: &Path,
        expect: Option<Identity>,
    ) -> Res<ItemStatus> {
        self.checkpoint()?;
        self.set_current(path);
        let m = sys::lstat(dir, name).map_err(at(path))?;
        check_expected(expect, &m, path)?;
        if !m.is_dir() {
            rustix::fs::unlinkat(dir, name, AtFlags::empty()).map_err(at(path))?;
            self.done.files += 1;
            self.items_done += 1;
            if m.kind == EntryKind::File {
                self.done.bytes += m.size;
            }
            self.emit_progress(false);
            return Ok(ItemStatus::Done);
        }
        let sub = sys::open_subdir(dir, name).map_err(at(path))?;
        let sm = sys::fstat(sub.as_fd()).map_err(at(path))?;
        if sm.ident != m.ident {
            return Err(E::Op(sys::error(
                ErrorKind::Changed,
                path,
                None,
                "folder was replaced",
            )));
        }
        let mut complete = true;
        for child in sys::list(sub.as_fd()).map_err(at(path))? {
            let child_path = path.join(&child);
            let r = self.attempt(|s| s.remove(sub.as_fd(), &child, &child_path, None))?;
            if r != Some(ItemStatus::Done) {
                complete = false;
            }
        }
        if !complete {
            return Ok(ItemStatus::Partial);
        }
        rustix::fs::unlinkat(dir, name, AtFlags::REMOVEDIR).map_err(at(path))?;
        self.done.dirs += 1;
        self.items_done += 1;
        self.emit_progress(false);
        Ok(ItemStatus::Done)
    }
}

/// Whether two open folders are the same folder.
fn src_dir_is(a: BorrowedFd<'_>, b: BorrowedFd<'_>) -> bool {
    match (sys::fstat(a), sys::fstat(b)) {
        (Ok(x), Ok(y)) => x.ident == y.ident,
        _ => false,
    }
}
