//! The content of a file and its metadata: copy in pieces, keep holes, carry over what the
//! file system allows, check the result.

use std::ffi::{CStr, CString, OsStr};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::Path;

use rustix::fs::{AtFlags, Gid, Mode, OFlags, SeekFrom, Timespec, Timestamps, Uid, XattrFlags};
use rustix::io::Errno;

use super::protocol::*;
use super::run::{E, Loc, Mode2, Res, Runner, at};
use super::sys::{self, Meta};

/// The size of one piece of data between two checks for abort and pause.
const CHUNK: usize = 4 * 1024 * 1024;
const BUFFER: usize = 256 * 1024;

fn changed(path: &Path, why: &str) -> E {
    E::Op(sys::error(ErrorKind::Changed, path, None, why))
}

impl Runner<'_> {
    /// Copies the file `src_dir/name` into the new temporary file `tmp` in `dst`. On any
    /// failure the temporary file is removed again.
    #[allow(clippy::too_many_arguments)]
    pub fn copy_file_data(
        &mut self,
        src_dir: BorrowedFd<'_>,
        name: &OsStr,
        src_path: &Path,
        m: &Meta,
        dst: Loc<'_>,
        tmp: &OsStr,
        tmp_path: &Path,
        mode: Mode2,
    ) -> Res<()> {
        let src = rustix::fs::openat(
            src_dir,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .map_err(at(src_path))?;
        let sm = sys::fstat(src.as_fd()).map_err(at(src_path))?;
        if sm.ident != m.ident || sm.kind != EntryKind::File {
            return Err(changed(src_path, "the file was replaced"));
        }
        let out = rustix::fs::openat(
            dst.fd,
            tmp,
            OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o600),
        )
        .map_err(at(tmp_path))?;
        let verify = self.req.verify.unwrap_or(if mode == Mode2::Move {
            Verify::Content
        } else {
            Verify::Size
        });
        let result = self.fill(src.as_fd(), out.as_fd(), &sm, src_path, tmp_path, verify);
        drop(out);
        if result.is_err() {
            self.discard(dst.fd, tmp);
        }
        result
    }

    fn fill(
        &mut self,
        src: BorrowedFd<'_>,
        out: BorrowedFd<'_>,
        sm: &Meta,
        src_path: &Path,
        out_path: &Path,
        verify: Verify,
    ) -> Res<()> {
        let size = sm.size;
        // Where the file system does not tell its holes (the seek is missing or lies), a file
        // that takes up less than its size is searched for runs of zeros instead.
        let looks_sparse = sm.blocks.saturating_mul(512) < size;
        self.copy_data(src, out, size, looks_sparse, src_path, out_path)?;
        self.preserve(src, out, sm, out_path);
        rustix::fs::fsync(out).map_err(at(out_path))?;
        // The source must be what it was when it was chosen.
        let after = sys::fstat(src).map_err(at(src_path))?;
        if after.size != sm.size || after.mtime != sm.mtime {
            return Err(changed(src_path, "the file changed while it was copied"));
        }
        let written = sys::fstat(out).map_err(at(out_path))?;
        if written.size != size {
            return Err(E::Op(sys::error(
                ErrorKind::Io,
                out_path,
                None,
                "the copy has another size than the original",
            )));
        }
        if verify == Verify::Content {
            self.compare(src, out, size, src_path, out_path)?;
        }
        Ok(())
    }

    /// The data of the file, without the holes if the file system tells where they are.
    fn copy_data(
        &mut self,
        src: BorrowedFd<'_>,
        out: BorrowedFd<'_>,
        size: u64,
        skip_zeros: bool,
        src_path: &Path,
        out_path: &Path,
    ) -> Res<()> {
        let mut pos = 0u64;
        let mut sparse = true;
        let mut copied = 0u64;
        while pos < size {
            let (start, end) = if sparse {
                match rustix::fs::seek(src, SeekFrom::Data(pos)) {
                    Ok(data) => {
                        let hole = rustix::fs::seek(src, SeekFrom::Hole(data)).unwrap_or(size);
                        (data, hole.min(size))
                    }
                    // Nothing but a hole to the end.
                    Err(Errno::NXIO) => break,
                    Err(_) => {
                        sparse = false;
                        (pos, size)
                    }
                }
            } else {
                (pos, size)
            };
            if end <= start {
                break;
            }
            self.bytes_done += start.saturating_sub(pos);
            self.copy_range(
                src,
                out,
                start,
                end,
                skip_zeros,
                &mut copied,
                src_path,
                out_path,
            )?;
            pos = end;
        }
        // The end, and a hole at the end.
        rustix::fs::ftruncate(out, size).map_err(at(out_path))?;
        let rest = size.saturating_sub(pos);
        self.bytes_done += rest;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn copy_range(
        &mut self,
        src: BorrowedFd<'_>,
        out: BorrowedFd<'_>,
        start: u64,
        end: u64,
        skip_zeros: bool,
        copied: &mut u64,
        src_path: &Path,
        out_path: &Path,
    ) -> Res<()> {
        let mut off = start;
        let mut buffer: Vec<u8> = Vec::new();
        while off < end {
            self.checkpoint()?;
            let want = usize::try_from(end - off).unwrap_or(usize::MAX).min(CHUNK);
            let mut n = 0usize;
            if self.use_copy_range && !skip_zeros {
                let (mut from, mut to) = (off, off);
                match rustix::fs::copy_file_range(src, Some(&mut from), out, Some(&mut to), want) {
                    Ok(done) => n = done,
                    Err(
                        e @ (Errno::NOSPC | Errno::DQUOT | Errno::FBIG | Errno::IO | Errno::ROFS),
                    ) => {
                        return Err(at(out_path)(e));
                    }
                    Err(Errno::INTR) => continue,
                    // A file system without it, or one that cannot do it across devices.
                    Err(_) => self.use_copy_range = false,
                }
            }
            if n == 0 {
                if buffer.is_empty() {
                    buffer = vec![0u8; BUFFER];
                }
                let take = want.min(BUFFER);
                let slice = buffer.get_mut(..take).unwrap_or(&mut []);
                let got = rustix::io::pread(src, slice, off).map_err(at(src_path))?;
                if got == 0 {
                    return Err(changed(
                        src_path,
                        "the file became shorter while it was copied",
                    ));
                }
                let data = buffer.get(..got).unwrap_or(&[]);
                if skip_zeros {
                    write_skipping_zeros(out, data, off).map_err(at(out_path))?;
                } else {
                    write_all_at(out, data, off).map_err(at(out_path))?;
                }
                n = got;
            }
            off += n as u64;
            *copied += n as u64;
            self.bytes_done += n as u64;
            if let Some(errno) = self.hooks.after_chunk(*copied, self.ctl) {
                return Err(at(out_path)(errno));
            }
            self.emit_progress(false);
        }
        Ok(())
    }

    fn compare(
        &mut self,
        a: BorrowedFd<'_>,
        b: BorrowedFd<'_>,
        size: u64,
        a_path: &Path,
        b_path: &Path,
    ) -> Res<()> {
        let mut left = vec![0u8; BUFFER];
        let mut right = vec![0u8; BUFFER];
        let mut off = 0u64;
        while off < size {
            self.checkpoint()?;
            let want = usize::try_from(size - off)
                .unwrap_or(usize::MAX)
                .min(BUFFER);
            let n =
                read_full(a, left.get_mut(..want).unwrap_or(&mut []), off).map_err(at(a_path))?;
            let k =
                read_full(b, right.get_mut(..want).unwrap_or(&mut []), off).map_err(at(b_path))?;
            if n != k || left.get(..n) != right.get(..k) {
                return Err(E::Op(sys::error(
                    ErrorKind::Io,
                    b_path,
                    None,
                    "the content of the copy differs from the original",
                )));
            }
            if n == 0 {
                break;
            }
            off += n as u64;
        }
        Ok(())
    }

    /// Carries over owner, mode, times and extended attributes as far as the file system
    /// takes them. What fails is reported as a warning; the copy itself is complete.
    pub fn preserve(&mut self, src: BorrowedFd<'_>, out: BorrowedFd<'_>, m: &Meta, path: &Path) {
        // Owner first: changing it clears the set-user-id bits.
        let owner = rustix::fs::fchown(out, Some(Uid::from_raw(m.uid)), Some(Gid::from_raw(m.gid)));
        if owner.is_err() {
            let same = sys::fstat(out).is_ok_and(|n| n.uid == m.uid && n.gid == m.gid);
            if !same {
                self.warn(path, Warning::Owner);
            }
        }
        if !self.copy_xattrs(src, out) {
            self.warn(path, Warning::Xattrs);
        }
        let mode_set = rustix::fs::fchmod(out, Mode::from_bits_truncate(m.mode)).is_ok();
        // Some file systems accept the call and ignore it.
        if !mode_set || sys::fstat(out).is_ok_and(|n| n.mode != m.mode) {
            self.warn(path, Warning::Mode);
        }
        let times = Timestamps {
            last_access: timespec(m.atime),
            last_modification: timespec(m.mtime),
        };
        if rustix::fs::futimens(out, &times).is_err() {
            self.warn(path, Warning::Times);
        }
    }

    /// Owner and times of a link or other entry that is not open.
    pub fn preserve_link(&mut self, dir: BorrowedFd<'_>, name: &OsStr, m: &Meta) {
        let _ = rustix::fs::chownat(
            dir,
            name,
            Some(Uid::from_raw(m.uid)),
            Some(Gid::from_raw(m.gid)),
            AtFlags::SYMLINK_NOFOLLOW,
        );
        let times = Timestamps {
            last_access: timespec(m.atime),
            last_modification: timespec(m.mtime),
        };
        let _ = rustix::fs::utimensat(dir, name, &times, AtFlags::SYMLINK_NOFOLLOW);
    }

    /// `false` if some attribute could not be carried over. A file system without extended
    /// attributes is not a failure.
    fn copy_xattrs(&mut self, src: BorrowedFd<'_>, out: BorrowedFd<'_>) -> bool {
        let size = match rustix::fs::flistxattr(src, &mut [0u8; 0][..]) {
            Ok(n) => n,
            Err(Errno::OPNOTSUPP | Errno::NOSYS | Errno::NODATA | Errno::INVAL) => return true,
            Err(_) => return false,
        };
        if size == 0 {
            return true;
        }
        let mut names = vec![0u8; size];
        let Ok(got) = rustix::fs::flistxattr(src, &mut names) else {
            return false;
        };
        let mut ok = true;
        for raw in names.get(..got).unwrap_or(&[]).split(|&b| b == 0) {
            if raw.is_empty() {
                continue;
            }
            let Ok(name) = CString::new(raw) else {
                continue;
            };
            ok &= copy_one_xattr(src, out, &name);
        }
        ok
    }
}

fn copy_one_xattr(src: BorrowedFd<'_>, out: BorrowedFd<'_>, name: &CStr) -> bool {
    let Ok(len) = rustix::fs::fgetxattr(src, name, &mut [0u8; 0][..]) else {
        return false;
    };
    let mut value = vec![0u8; len];
    let Ok(got) = rustix::fs::fgetxattr(src, name, &mut value) else {
        return false;
    };
    let value = value.get(..got).unwrap_or(&[]);
    rustix::fs::fsetxattr(out, name, value, XattrFlags::empty()).is_ok()
}

#[allow(clippy::useless_conversion)]
fn timespec(t: (i64, u32)) -> Timespec {
    Timespec {
        tv_sec: t.0,
        tv_nsec: i64::from(t.1).into(),
    }
}

/// Writes all of `data` at `offset`.
fn write_all_at(fd: BorrowedFd<'_>, data: &[u8], offset: u64) -> Result<(), Errno> {
    let mut written = 0usize;
    while written < data.len() {
        let part = data.get(written..).unwrap_or(&[]);
        let w = rustix::io::pwrite(fd, part, offset + written as u64)?;
        if w == 0 {
            return Err(Errno::NOSPC);
        }
        written += w;
    }
    Ok(())
}

/// Writes `data` except for pieces of 4096 bytes that are all zero; those stay holes (the
/// file gets its size at the end).
fn write_skipping_zeros(fd: BorrowedFd<'_>, data: &[u8], offset: u64) -> Result<(), Errno> {
    const PIECE: usize = 4096;
    let mut run_start: Option<usize> = None;
    let mut at = 0usize;
    while at < data.len() {
        let end = (at + PIECE).min(data.len());
        let zero = data.get(at..end).is_some_and(|p| p.iter().all(|&b| b == 0));
        match (zero, run_start) {
            (false, None) => run_start = Some(at),
            (true, Some(start)) => {
                write_all_at(
                    fd,
                    data.get(start..at).unwrap_or(&[]),
                    offset + start as u64,
                )?;
                run_start = None;
            }
            _ => {}
        }
        at = end;
    }
    if let Some(start) = run_start {
        write_all_at(fd, data.get(start..).unwrap_or(&[]), offset + start as u64)?;
    }
    Ok(())
}

/// Reads until the buffer is full or the file ends.
fn read_full(fd: BorrowedFd<'_>, buffer: &mut [u8], offset: u64) -> Result<usize, Errno> {
    let mut filled = 0usize;
    while filled < buffer.len() {
        let rest = buffer.get_mut(filled..).unwrap_or(&mut []);
        let n = rustix::io::pread(fd, rest, offset + filled as u64)?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(filled)
}
