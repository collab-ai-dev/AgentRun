//! The metadata calls: the stat family and `statx`, `access` and its forms, `readlink`, the
//! mode, owner and time calls, `truncate`, `statfs`, and the directory reads.
//!
//! `chmod`, `chown` and `utimensat` change the inode of the resolved file through an `O_PATH`
//! descriptor of it; `stat`, `access` and `readlink` read it with one request that makes no
//! descriptor. Every lookup refuses links as an open does, and the view mount of the resolved file
//! decides each `EROFS` and `noexec` answer. A call that reaches a file through a descriptor reads
//! the flags of the view mount the file's open went through, as that mount is now.

use std::sync::Arc;

use super::fd::{self, FileKind, OpenFile};
use super::path::{self, Target, resolve};
use super::trees;
use super::types::{
    AT_EACCESS, AT_EMPTY_PATH, AT_FDCWD, AT_NO_AUTOMOUNT, AT_STATX_DONT_SYNC, AT_STATX_FORCE_SYNC,
    AT_STATX_SYNC_TYPE, AT_SYMLINK_NOFOLLOW, MNT_NOATIME, MNT_NODEV, MNT_NODIRATIME, MNT_NOEXEC,
    MNT_NOSUID, MNT_RELATIME, O_NOFOLLOW, O_PATH, S_IFDIR, S_IFLNK, S_IFREG, Stat, StatFs,
    UTIME_NOW, UTIME_OMIT, W_OK, X_OK, dev_major, dev_minor,
};
use super::view::{Mount, Plain, View};
use crate::context::ThreadContext;
use crate::platform::{Errno, HostFd, SysResult};

/// The file a call names by its descriptor (an empty path with `AT_EMPTY_PATH`, a null path, an
/// `f*` call), or the working directory for `AT_FDCWD`. An open file is read through, with no
/// descriptor or path copied.
#[derive(Clone, Debug)]
pub struct ByFd {
    pub mount: u64,
    pub file: Option<Arc<OpenFile>>,
    /// The working directory's descriptor and path, for `AT_FDCWD` only.
    cwd_real: Option<HostFd>,
    cwd_path: Option<Arc<[u8]>>,
}

impl ByFd {
    /// The view of an open file.
    pub fn of_file(file: Arc<OpenFile>) -> Self {
        Self {
            mount: file.mount,
            file: Some(file),
            cwd_real: None,
            cwd_path: None,
        }
    }

    /// The real descriptor.
    pub fn real(&self) -> Option<&HostFd> {
        match &self.file {
            Some(f) => f.real.as_ref(),
            None => self.cwd_real.as_ref(),
        }
    }

    /// The view path.
    pub fn path(&self) -> Option<&[u8]> {
        match &self.file {
            Some(f) => f.path.as_deref(),
            None => self.cwd_path.as_deref(),
        }
    }

    fn o_path(&self) -> bool {
        self.file.as_ref().is_some_and(|f| f.is_path())
    }
}

/// The file `dirfd` names, or the working directory.
pub fn by_fd(ctx: &mut ThreadContext, dirfd: i32) -> SysResult<ByFd> {
    if dirfd == AT_FDCWD {
        let state = super::fs_state_ref(ctx);
        return Ok(ByFd {
            mount: state.cwd_mount,
            file: None,
            cwd_real: state.cwd_fd.clone(),
            cwd_path: Some(Arc::clone(&state.cwd)),
        });
    }
    Ok(ByFd::of_file(fd::file(ctx, dirfd)?))
}

/// The view mount a file's open went through, as `view` holds it now; a file with no recorded
/// mount takes the mount its path names.
pub fn mount_in(view: &View, mount: u64, path: Option<&[u8]>) -> Option<Arc<Mount>> {
    if mount != 0
        && let Some(m) = view.mount(mount)
    {
        return Some(m);
    }
    path.and_then(|p| view.holder(p).ok().map(|h| h.mount))
}

/// [`mount_in`] of the calling thread's view.
pub fn mount_of(ctx: &mut ThreadContext, mount: u64, path: Option<&[u8]>) -> Option<Arc<Mount>> {
    let state = super::fs_state_ref(ctx);
    mount_in(&state.view, mount, path)
}

/// Runs `f` on the mount [`mount_in`] finds, under the table's read lock with no reference taken.
fn mount_in_with<T>(
    view: &View,
    mount: u64,
    path: Option<&[u8]>,
    f: impl FnOnce(&Mount) -> T,
) -> Option<T> {
    match path {
        Some(p) => view.mount_with(mount, p, f).ok(),
        None => view.mount(mount).map(|m| f(&m)),
    }
}

/// [`mount_in_with`] of the calling thread's view.
pub fn mount_with<T>(
    ctx: &mut ThreadContext,
    mount: u64,
    path: Option<&[u8]>,
    f: impl FnOnce(&Mount) -> T,
) -> Option<T> {
    let state = super::fs_state_ref(ctx);
    mount_in_with(&state.view, mount, path, f)
}

/// The open file a tree target is the link of (`/proc/<id>/fd/<n>`), as a call through it sees
/// the file.
pub(crate) fn linked(ctx: &ThreadContext, t: &Target) -> Option<ByFd> {
    let tree = t.tree()?;
    let file = crate::pseudo::trees::file_of_link(ctx, tree, &path::tree_path(&t.rel))?;
    Some(ByFd::of_file(file))
}

/// The stat of an open file: the real descriptor's, else its object's.
pub fn stat_file(ctx: &ThreadContext, f: &ByFd) -> SysResult<Stat> {
    if let Some(real) = f.real() {
        return ctx.kernel.host().fstat(real.raw());
    }
    match f.file.as_ref().and_then(|x| x.object.clone()) {
        Some(o) => o.stat(),
        None => match f.path() {
            Some(p) => {
                let state = ctx.thread.fs.context.get().state();
                let t = path::target_of(&state.view, p, None)?;
                path::stat_target(ctx, &t, true)
            }
            None => Err(Errno::EBADF),
        },
    }
}

fn write_stat(ctx: &ThreadContext, addr: u64, s: &Stat) -> SysResult<u64> {
    let s = in_callers_ids(ctx, s);
    crate::io::user::land(ctx, addr, &s.to_bytes())?;
    Ok(0)
}

/// A stat with its owner and group as the caller's user namespace reads them (the overflow ID
/// where it maps none).
fn in_callers_ids(ctx: &ThreadContext, s: &Stat) -> Stat {
    let (uid, gid) = crate::proc::userns::ids_for(&ctx.thread, s.uid, s.gid);
    Stat { uid, gid, ..*s }
}

/// What a stat found and where.
struct Found {
    stat: Stat,
    mount: u64,
    mount_root: bool,
}

/// The stat of `path` from `dirfd` (the empty path, with `AT_EMPTY_PATH`, the descriptor's own).
fn stat_any(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path: Option<Vec<u8>>,
    follow: bool,
) -> SysResult<Found> {
    match path {
        None => {
            let f = by_fd(ctx, dirfd)?;
            let stat = stat_file(ctx, &f)?;
            // A mount of one file has the file as its root.
            let mount_root = f.path().is_some_and(|p| {
                mount_with(ctx, f.mount, Some(p), |m| *m.path == *p).unwrap_or(false)
            });
            Ok(Found {
                stat,
                mount: f.mount,
                mount_root,
            })
        }
        Some(p) => path::resolve_plain(
            ctx,
            dirfd,
            &p,
            follow,
            Some(|ctx: &ThreadContext, p: &Plain<'_>| {
                Some(
                    path::stat_below(ctx, p.dir, p.rel, follow).map(|stat| Found {
                        stat,
                        mount: p.mount.id,
                        mount_root: p.at_mount_root(),
                    }),
                )
            }),
            |ctx, t| {
                Ok(Found {
                    stat: path::stat_target(ctx, t, follow)?,
                    mount: t.mount.id,
                    mount_root: t.path.as_slice() == &*t.mount.path,
                })
            },
        ),
    }
}

/// `stat(path, buf)`.
pub fn sys_stat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, buf) = (ctx.arg(0), ctx.arg(1));
    let p = path::read_nonempty(ctx, addr)?;
    let f = stat_any(ctx, AT_FDCWD, Some(p), true)?;
    write_stat(ctx, buf, &f.stat)
}

/// `lstat(path, buf)`.
pub fn sys_lstat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, buf) = (ctx.arg(0), ctx.arg(1));
    let p = path::read_nonempty(ctx, addr)?;
    let f = stat_any(ctx, AT_FDCWD, Some(p), false)?;
    write_stat(ctx, buf, &f.stat)
}

/// `fstat(fd, buf)`. The call counts toward the file's slot as `read` does, before it is
/// carried or served.
pub fn sys_fstat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, buf) = (ctx.arg_i32(0), ctx.arg(1));
    let f = by_fd(ctx, if fd == AT_FDCWD { -1 } else { fd })?;
    if let Some(file) = &f.file {
        super::slots::at_file_call(ctx, fd, file);
        if crate::io::carry::fstat(ctx, file, buf) {
            return Ok(0);
        }
    }
    let s = stat_file(ctx, &f)?;
    write_stat(ctx, buf, &s)?;
    Ok(0)
}

/// Reads the path of an `*at` call that takes `AT_EMPTY_PATH`: a null path with the flag is the
/// empty one; an empty path without it answers `ENOENT`. `None` is the descriptor's own file.
fn at_path(ctx: &ThreadContext, addr: u64, flags: u32) -> SysResult<Option<Vec<u8>>> {
    if addr == 0 && flags & AT_EMPTY_PATH != 0 {
        return Ok(None);
    }
    let p = path::read_path(ctx, addr)?;
    if p.is_empty() {
        if flags & AT_EMPTY_PATH == 0 {
            return Err(Errno::ENOENT);
        }
        return Ok(None);
    }
    Ok(Some(p))
}

/// `newfstatat(dirfd, path, buf, flags)`.
pub fn sys_newfstatat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, buf, flags) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2), ctx.arg_u32(3));
    if flags & !(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH | AT_NO_AUTOMOUNT | AT_STATX_SYNC_TYPE) != 0 {
        return Err(Errno::EINVAL);
    }
    let p = at_path(ctx, addr, flags)?;
    // The descriptor's own file, by its real descriptor, is the guest's `fstat`.
    if p.is_none() && dirfd != AT_FDCWD {
        let file = fd::file(ctx, dirfd)?;
        if crate::io::carry::fstat(ctx, &file, buf) {
            return Ok(0);
        }
    }
    let f = stat_any(ctx, dirfd, p, flags & AT_SYMLINK_NOFOLLOW == 0)?;
    write_stat(ctx, buf, &f.stat)
}

const STATX_BASIC_STATS: u32 = 0x7ff;
const STATX_MNT_ID: u32 = 0x1000;
const STATX_MNT_ID_UNIQUE: u32 = 0x4000;
const STATX_RESERVED: u32 = 0x8000_0000;
const STATX_ATTR_MOUNT_ROOT: u64 = 0x2000;

/// The 256 bytes of `struct statx`: the mask always `0x7ff`; the birth time's slot holds the
/// change time with its bit unset; the view mount's ID when asked.
pub fn statx_bytes(s: &Stat, mask: u32, mount: u64, mount_root: bool) -> [u8; 256] {
    let mut b = [0u8; 256];
    let mut answered = STATX_BASIC_STATS;
    if mask & (STATX_MNT_ID | STATX_MNT_ID_UNIQUE) != 0 {
        answered |= STATX_MNT_ID;
        b[144..152].copy_from_slice(&mount.to_ne_bytes());
    }
    b[0..4].copy_from_slice(&answered.to_ne_bytes());
    b[4..8].copy_from_slice(&(s.blksize as u32).to_ne_bytes());
    let attrs = if mount_root { STATX_ATTR_MOUNT_ROOT } else { 0 };
    b[8..16].copy_from_slice(&attrs.to_ne_bytes());
    b[16..20].copy_from_slice(&(s.nlink as u32).to_ne_bytes());
    b[20..24].copy_from_slice(&s.uid.to_ne_bytes());
    b[24..28].copy_from_slice(&s.gid.to_ne_bytes());
    b[28..30].copy_from_slice(&(s.mode as u16).to_ne_bytes());
    b[32..40].copy_from_slice(&s.ino.to_ne_bytes());
    b[40..48].copy_from_slice(&(s.size as u64).to_ne_bytes());
    b[48..56].copy_from_slice(&(s.blocks as u64).to_ne_bytes());
    b[56..64].copy_from_slice(&STATX_ATTR_MOUNT_ROOT.to_ne_bytes());
    let time = |b: &mut [u8; 256], at: usize, t: (i64, i64)| {
        b[at..at + 8].copy_from_slice(&t.0.to_ne_bytes());
        b[at + 8..at + 12].copy_from_slice(&(t.1 as u32).to_ne_bytes());
    };
    time(&mut b, 64, s.atime);
    time(&mut b, 80, s.ctime);
    time(&mut b, 96, s.ctime);
    time(&mut b, 112, s.mtime);
    b[128..132].copy_from_slice(&dev_major(s.rdev).to_ne_bytes());
    b[132..136].copy_from_slice(&dev_minor(s.rdev).to_ne_bytes());
    b[136..140].copy_from_slice(&dev_major(s.dev).to_ne_bytes());
    b[140..144].copy_from_slice(&dev_minor(s.dev).to_ne_bytes());
    b
}

/// `statx(dirfd, path, flags, mask, buf)`.
pub fn sys_statx(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, flags, mask, buf) = (
        ctx.arg_i32(0),
        ctx.arg(1),
        ctx.arg_u32(2),
        ctx.arg_u32(3),
        ctx.arg(4),
    );
    if flags & !(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH | AT_NO_AUTOMOUNT | AT_STATX_SYNC_TYPE) != 0
        || flags & AT_STATX_SYNC_TYPE == AT_STATX_FORCE_SYNC | AT_STATX_DONT_SYNC
        || mask & STATX_RESERVED != 0
    {
        return Err(Errno::EINVAL);
    }
    let p = at_path(ctx, addr, flags)?;
    let f = stat_any(ctx, dirfd, p, flags & AT_SYMLINK_NOFOLLOW == 0)?;
    crate::io::user::land(
        ctx,
        buf,
        &statx_bytes(&in_callers_ids(ctx, &f.stat), mask, f.mount, f.mount_root),
    )?;
    Ok(0)
}

/// `access(path, mode)`.
pub fn sys_access(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, mode) = (ctx.arg(0), ctx.arg_u32(1));
    access(ctx, AT_FDCWD, addr, mode, 0)
}

/// `faccessat(dirfd, path, mode)`: no flag.
pub fn sys_faccessat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, mode) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2));
    access(ctx, dirfd, addr, mode, 0)
}

/// `faccessat2(dirfd, path, mode, flags)`.
pub fn sys_faccessat2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, mode, flags) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2), ctx.arg_u32(3));
    access(ctx, dirfd, addr, mode, flags)
}

/// The right of a mode-bit check, ACLs ignored, for the IDs given.
fn mode_right(s: &Stat, mode: u32, uid: u32, gid: u32, groups: &[u32], root: bool) -> bool {
    if mode == 0 {
        return true;
    }
    if root {
        // The override capabilities: everything but execute of a file with no execute bit.
        return mode & X_OK == 0 || s.is_dir() || s.mode & 0o111 != 0;
    }
    let bits = if s.uid == uid {
        (s.mode >> 6) & 7
    } else if s.gid == gid || groups.contains(&s.gid) {
        (s.mode >> 3) & 7
    } else {
        s.mode & 7
    };
    bits & mode == mode
}

fn access(ctx: &mut ThreadContext, dirfd: i32, addr: u64, mode: u32, flags: u32) -> SysResult<u64> {
    if mode & !7 != 0 || flags & !(AT_EACCESS | AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 {
        return Err(Errno::EINVAL);
    }
    let creds = ctx.creds().to_arc();
    let guest = flags & AT_EACCESS != 0 || (creds.fsuid == creds.ruid && creds.fsgid == creds.rgid);
    let follow = flags & AT_SYMLINK_NOFOLLOW == 0;
    // The check with real IDs takes the kernel's override: the effective set becomes the
    // permitted one for a real root and empty for anyone else, unless `NO_SETUID_FIXUP` is set.
    let real_caps = if creds.securebits & crate::task::cred::SECBIT_NO_SETUID_FIXUP != 0 {
        creds.caps.effective
    } else if creds.ruid == 0 {
        creds.caps.permitted
    } else {
        0
    };
    let real_root =
        creds.userns.is_none() && real_caps & (1 << crate::task::cred::CAP_DAC_OVERRIDE) != 0;
    // `overrides`: whether a capability may pass the mode (a `/proc/sys` setting checks its own
    // mode whatever the capabilities).
    let check =
        |ctx: &ThreadContext, s: &Stat, at: Option<(i32, &[u8])>, m: &Mount, overrides: bool| {
            if mode & X_OK != 0 && s.is_reg() && m.has(MNT_NOEXEC) {
                return Err(Errno::EACCES);
            }
            if s.kind() != S_IFLNK {
                match at {
                    Some((dir, rel)) if guest => {
                        let host = ctx.kernel.host();
                        match ctx
                            .space
                            .path_access(dir, rel, mode, super::types::PROBE_SCOPE)
                        {
                            Some(r) => {
                                r?;
                            }
                            None => host.access_at(dir, rel, mode, super::types::PROBE_SCOPE)?,
                        }
                    }
                    _ => {
                        let root = real_root && overrides;
                        if !mode_right(s, mode, creds.ruid, creds.rgid, &creds.groups, root) {
                            return Err(Errno::EACCES);
                        }
                    }
                }
            }
            if mode & W_OK != 0 && matches!(s.kind(), S_IFREG | S_IFDIR | S_IFLNK) && m.read_only()
            {
                return Err(Errno::EROFS);
            }
            Ok(0)
        };
    let p = at_path(ctx, addr, flags)?;
    match p {
        None => {
            let f = by_fd(ctx, dirfd)?;
            let s = stat_file(ctx, &f)?;
            let m = mount_of(ctx, f.mount, f.path()).ok_or(Errno::ENOENT)?;
            let at = f.real().map(|r| (r.raw(), &b""[..]));
            let sysctl = f.file.as_ref().is_some_and(|file| {
                matches!(
                    crate::io::file::sentry_kind(file),
                    Some(crate::io::file::SentryKind::Proc { sysctl: true })
                )
            });
            check(ctx, &s, at, &m, !sysctl)
        }
        Some(p) => {
            resolve(ctx, dirfd, &p, follow, |ctx, t| {
                // A followed descriptor's link: the file, on the mount its open went through.
                if follow && let Some(f) = linked(ctx, t) {
                    let s = stat_file(ctx, &f)?;
                    let state = ctx.thread.fs.context.get().state();
                    let m = mount_in(&state.view, f.mount, f.path()).ok_or(Errno::ENOENT)?;
                    let at = f.real().map(|r| (r.raw(), &b""[..]));
                    return check(ctx, &s, at, &m, true);
                }
                // A followed real target in the guest's identity: one request answers the
                // kind and the refusal.
                if follow
                    && guest
                    && mode != 0
                    && t.tree().is_none()
                    && let Ok((dir, rel)) = t.real(Errno::EACCES)
                    && let Some(r) =
                        ctx.space
                            .path_access_kind(dir, rel, mode, super::types::PROBE_SCOPE)
                {
                    let (kind, refused) = r?;
                    if mode & X_OK != 0 && kind == S_IFREG && t.mount.has(MNT_NOEXEC) {
                        return Err(Errno::EACCES);
                    }
                    if let Some(e) = refused {
                        return Err(e);
                    }
                    if mode & W_OK != 0
                        && matches!(kind, S_IFREG | S_IFDIR | S_IFLNK)
                        && t.mount.read_only()
                    {
                        return Err(Errno::EROFS);
                    }
                    return Ok(0);
                }
                let s = path::stat_target(ctx, t, follow)?;
                if mode & W_OK != 0
                    && t.tree() == Some(trees::Tree::Proc)
                    && s.is_dir()
                    && immutable_proc_dir(&t.rel)
                {
                    return Err(Errno::EPERM);
                }
                let at = t.real(Errno::EACCES).ok();
                let sysctl = t.tree() == Some(trees::Tree::Proc) && in_proc_sys(&t.rel);
                check(ctx, &s, at, &t.mount, !sysctl)
            })
        }
    }
}

/// Whether a path inside `/proc` lies in `/proc/sys`.
fn in_proc_sys(rel: &[u8]) -> bool {
    rel.split(|&b| b == b'/')
        .find(|n| !n.is_empty() && *n != b".")
        .is_some_and(|n| n == b"sys")
}

/// Whether a path inside `/proc` names the directory of a process or of a thread (`<id>`, `self`,
/// `thread-self` or `<id>/task/<tid>`), which is immutable: a write access answers `EPERM`
/// whatever its mode and the caller's capabilities.
pub fn immutable_proc_dir(rel: &[u8]) -> bool {
    let number = |n: &[u8]| !n.is_empty() && n.iter().all(u8::is_ascii_digit);
    let process = |n: &[u8]| number(n) || n == b"self";
    let names: Vec<&[u8]> = rel
        .split(|&b| b == b'/')
        .filter(|n| !n.is_empty() && *n != b".")
        .collect();
    match names.as_slice() {
        [id] => process(id) || *id == b"thread-self",
        [id, task, tid] => process(id) && *task == b"task" && number(tid),
        _ => false,
    }
}

/// `readlink(path, buf, size)`.
pub fn sys_readlink(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, buf, size) = (ctx.arg(0), ctx.arg(1), ctx.arg_i32(2));
    readlink(ctx, AT_FDCWD, addr, buf, size, false)
}

/// `readlinkat(dirfd, path, buf, size)`: an empty path reads the link `dirfd` holds (a link
/// opened `O_PATH | O_NOFOLLOW`); any other descriptor and `AT_FDCWD` answer `ENOENT`.
pub fn sys_readlinkat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, buf, size) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2), ctx.arg_i32(3));
    readlink(ctx, dirfd, addr, buf, size, true)
}

fn readlink(
    ctx: &mut ThreadContext,
    dirfd: i32,
    addr: u64,
    buf: u64,
    size: i32,
    at: bool,
) -> SysResult<u64> {
    if size <= 0 {
        return Err(Errno::EINVAL);
    }
    let p = path::read_path(ctx, addr)?;
    let text = if p.is_empty() {
        if !at || dirfd == AT_FDCWD {
            return Err(Errno::ENOENT);
        }
        let file = fd::file(ctx, dirfd)?;
        if file.kind != FileKind::Symlink {
            return Err(Errno::ENOENT);
        }
        let real = file.real.as_ref().ok_or(Errno::ENOENT)?;
        let mut big = vec![0u8; 4096];
        let n = ctx
            .kernel
            .host()
            .readlink_at(real.raw(), b"", 0, &mut big)?;
        big.truncate(n);
        big
    } else {
        let trailing = path::trailing_slash(&p);
        resolve(ctx, dirfd, &p, false, |ctx, t| {
            // A mount's root, and the directory a call names by its descriptor, are directories.
            if trailing || t.at_mount_root() || (t.tree().is_none() && t.rel.is_empty()) {
                return Err(Errno::EINVAL);
            }
            path::readlink_target(ctx, t)
        })?
    };
    let n = text.len().min(size as usize);
    crate::io::user::land(ctx, buf, &text[..n])?;
    Ok(n as u64)
}

/// An `O_PATH` descriptor of a resolved target, for a change through it: the mount's root or the
/// anchor itself, else an `O_PATH | O_NOFOLLOW` open under the view scope.
fn opath(ctx: &ThreadContext, t: &Target) -> SysResult<HostFd> {
    if t.rel.is_empty()
        && t.at_mount_root()
        && let Some(root) = t.mount.root()
    {
        return Ok(root.clone());
    }
    Ok(path::open_target(ctx, t, O_PATH | O_NOFOLLOW, 0)?.0)
}

/// The real descriptor of a resolved target and its kind: the mount's root descriptor, a
/// directory, or one `O_PATH` open (no follow unless `follow`) that is also the lookup.
fn opath_kind(ctx: &ThreadContext, t: &Target, follow: bool) -> SysResult<(HostFd, u32)> {
    if t.rel.is_empty()
        && t.at_mount_root()
        && let Some(root) = t.mount.root()
    {
        return Ok((root.clone(), S_IFDIR));
    }
    let flags = if follow { O_PATH } else { O_PATH | O_NOFOLLOW };
    let (fd, id) = path::open_target(ctx, t, flags, 0)?;
    Ok((fd, id.kind))
}

/// What a change by path does once the lookup and the view's checks passed.
#[derive(Clone, Copy)]
enum Change {
    Mode(u32),
    Owner(u32, u32),
    Times(Option<[(i64, i64); 2]>),
}

fn apply(ctx: &ThreadContext, fd: i32, change: &Change) -> SysResult<()> {
    let host = ctx.kernel.host();
    match *change {
        Change::Mode(mode) => host.chmod_fd(fd, mode & 0o7777),
        Change::Owner(uid, gid) => host.chown_fd(fd, uid, gid),
        Change::Times(times) => host.utimens_fd(fd, times),
    }
}

/// What a change by path did in its lookup.
enum Changed {
    Done,
    /// The target is a followed descriptor's link: the change goes to its file.
    Linked(Arc<OpenFile>),
}

/// A change of the inode `path` names: the lookup; a read-only view mount `EROFS`; for a mode, a
/// link with no follow `EOPNOTSUPP`; a followed descriptor's link changes its file; a tree
/// `EPERM`.
fn change_path(
    ctx: &mut ThreadContext,
    dirfd: i32,
    p: Option<Vec<u8>>,
    follow: bool,
    change: Change,
) -> SysResult<u64> {
    let Some(p) = p else {
        let f = by_fd(ctx, dirfd)?;
        return change_fd(ctx, &f, change, false);
    };
    let changed = resolve(ctx, dirfd, &p, follow, |ctx, t| {
        let Some(tree) = t.tree() else {
            let (fd, kind) = opath_kind(ctx, t, follow)?;
            if t.mount.read_only() {
                return Err(Errno::EROFS);
            }
            if kind == S_IFLNK && matches!(change, Change::Mode(_)) {
                return Err(Errno::EOPNOTSUPP);
            }
            apply(ctx, fd.raw(), &change)?;
            return Ok(Changed::Done);
        };
        let s = path::stat_target(ctx, t, follow)?;
        if t.mount.read_only() {
            return Err(Errno::EROFS);
        }
        if s.is_link() && matches!(change, Change::Mode(_)) {
            return Err(Errno::EOPNOTSUPP);
        }
        // A terminal's node of a devpts instance takes its mode and owner.
        let (mode, ids) = match change {
            Change::Mode(m) => (Some(m), None),
            Change::Owner(u, g) => (None, Some((u, g))),
            Change::Times(_) => (None, None),
        };
        let inner = path::tree_path(&t.rel);
        if (mode.is_some() || ids.is_some())
            && let Some(r) = crate::pseudo::trees::change_terminal(ctx, tree, &inner, mode, ids)
        {
            return r.map(|()| Changed::Done);
        }
        if let Some(file) = crate::pseudo::trees::file_of_link(ctx, tree, &inner) {
            // A link not followed is the link's own inode, which keeps no change.
            if !follow && s.is_link() {
                return Ok(Changed::Done);
            }
            return Ok(Changed::Linked(file));
        }
        Err(Errno::EPERM)
    })?;
    match changed {
        Changed::Done => Ok(0),
        Changed::Linked(file) => change_fd(ctx, &ByFd::of_file(file), change, false),
    }
}

/// A change of a file named by its descriptor: `O_PATH` `EBADF` where the call takes none; the
/// file's view mount read-only `EROFS`; a file with no real descriptor `EPERM`.
fn change_fd(
    ctx: &mut ThreadContext,
    f: &ByFd,
    change: Change,
    refuse_path: bool,
) -> SysResult<u64> {
    if refuse_path && f.o_path() {
        return Err(Errno::EBADF);
    }
    if mount_with(ctx, f.mount, f.path(), Mount::read_only) == Some(true) {
        return Err(Errno::EROFS);
    }
    let real = f.real().ok_or(Errno::EPERM)?;
    match change {
        // A descriptor open for more than its path takes the mode with no lookup.
        Change::Mode(mode) if f.file.as_ref().is_some_and(|x| !x.is_path()) => {
            ctx.kernel.host().chmod_open(real.raw(), mode & 0o7777)?
        }
        _ => apply(ctx, real.raw(), &change)?,
    }
    Ok(0)
}

/// `chmod(path, mode)`.
pub fn sys_chmod(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, mode) = (ctx.arg(0), ctx.arg_u32(1));
    let p = path::read_nonempty(ctx, addr)?;
    change_path(ctx, AT_FDCWD, Some(p), true, Change::Mode(mode))
}

/// `fchmodat(dirfd, path, mode)`: no flag.
pub fn sys_fchmodat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, mode) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2));
    let p = path::read_nonempty(ctx, addr)?;
    change_path(ctx, dirfd, Some(p), true, Change::Mode(mode))
}

/// `fchmodat2(dirfd, path, mode, flags)`.
pub fn sys_fchmodat2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, mode, flags) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2), ctx.arg_u32(3));
    if flags & !(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 {
        return Err(Errno::EINVAL);
    }
    let p = at_path(ctx, addr, flags)?;
    change_path(
        ctx,
        dirfd,
        p,
        flags & AT_SYMLINK_NOFOLLOW == 0,
        Change::Mode(mode),
    )
}

/// `fchmod(fd, mode)`.
pub fn sys_fchmod(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, mode) = (ctx.arg_i32(0), ctx.arg_u32(1));
    let f = by_fd(ctx, if fd == AT_FDCWD { -1 } else { fd })?;
    change_fd(ctx, &f, Change::Mode(mode), true)
}

/// The IDs of a `chown`: -1 keeps an ID.
fn owner(ctx: &ThreadContext, i: usize) -> (u32, u32) {
    (ctx.arg_u32(i), ctx.arg_u32(i + 1))
}

/// `chown(path, uid, gid)`.
pub fn sys_chown(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let (uid, gid) = owner(ctx, 1);
    let p = path::read_nonempty(ctx, addr)?;
    change_path(ctx, AT_FDCWD, Some(p), true, Change::Owner(uid, gid))
}

/// `lchown(path, uid, gid)`.
pub fn sys_lchown(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    let (uid, gid) = owner(ctx, 1);
    let p = path::read_nonempty(ctx, addr)?;
    change_path(ctx, AT_FDCWD, Some(p), false, Change::Owner(uid, gid))
}

/// `fchownat(dirfd, path, uid, gid, flags)`.
pub fn sys_fchownat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr) = (ctx.arg_i32(0), ctx.arg(1));
    let (uid, gid) = owner(ctx, 2);
    let flags = ctx.arg_u32(4);
    if flags & !(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 {
        return Err(Errno::EINVAL);
    }
    let p = at_path(ctx, addr, flags)?;
    change_path(
        ctx,
        dirfd,
        p,
        flags & AT_SYMLINK_NOFOLLOW == 0,
        Change::Owner(uid, gid),
    )
}

/// `fchown(fd, uid, gid)`.
pub fn sys_fchown(ctx: &mut ThreadContext) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let (uid, gid) = owner(ctx, 1);
    let f = by_fd(ctx, if fd == AT_FDCWD { -1 } else { fd })?;
    change_fd(ctx, &f, Change::Owner(uid, gid), true)
}

/// The two times of a change: `None` is now for both.
type Times = Option<[(i64, i64); 2]>;

/// Reads two `struct timespec`: `None` when both are `UTIME_OMIT` (the call answers 0 with no
/// lookup), else the times.
fn read_times(ctx: &ThreadContext, addr: u64) -> SysResult<Option<Times>> {
    if addr == 0 {
        return Ok(Some(None));
    }
    let mut b = [0u8; 32];
    ctx.space.read(addr, &mut b)?;
    let word = |i: usize| {
        let mut w = [0u8; 8];
        w.copy_from_slice(&b[i * 8..i * 8 + 8]);
        i64::from_ne_bytes(w)
    };
    let t = [(word(0), word(1)), (word(2), word(3))];
    if t[0].1 == UTIME_OMIT && t[1].1 == UTIME_OMIT {
        return Ok(None);
    }
    for (_, ns) in t {
        if ns != UTIME_NOW && ns != UTIME_OMIT && !(0..1_000_000_000).contains(&ns) {
            return Err(Errno::EINVAL);
        }
    }
    if t[0].1 == UTIME_NOW && t[1].1 == UTIME_NOW {
        return Ok(Some(None));
    }
    Ok(Some(Some(t)))
}

/// `utimensat(dirfd, path, times, flags)`.
pub fn sys_utimensat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, times, flags) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2), ctx.arg_u32(3));
    let Some(times) = read_times(ctx, times)? else {
        return Ok(0);
    };
    utimes(ctx, dirfd, addr, times, flags)
}

fn utimes(
    ctx: &mut ThreadContext,
    dirfd: i32,
    addr: u64,
    times: Option<[(i64, i64); 2]>,
    flags: u32,
) -> SysResult<u64> {
    if addr == 0 && dirfd != AT_FDCWD {
        if flags != 0 {
            return Err(Errno::EINVAL);
        }
        let f = by_fd(ctx, dirfd)?;
        return change_fd(ctx, &f, Change::Times(times), true);
    }
    if flags & !(AT_SYMLINK_NOFOLLOW | AT_EMPTY_PATH) != 0 {
        return Err(Errno::EINVAL);
    }
    if addr == 0 {
        return Err(Errno::EFAULT);
    }
    let p = at_path(ctx, addr, flags)?;
    change_path(
        ctx,
        dirfd,
        p,
        flags & AT_SYMLINK_NOFOLLOW == 0,
        Change::Times(times),
    )
}

/// Reads two `struct timeval`: microseconds outside 0 to 999,999 answer `EINVAL`.
fn read_timevals(ctx: &ThreadContext, addr: u64) -> SysResult<Option<[(i64, i64); 2]>> {
    if addr == 0 {
        return Ok(None);
    }
    let mut b = [0u8; 32];
    ctx.space.read(addr, &mut b)?;
    let word = |i: usize| {
        let mut w = [0u8; 8];
        w.copy_from_slice(&b[i * 8..i * 8 + 8]);
        i64::from_ne_bytes(w)
    };
    let t = [(word(0), word(1)), (word(2), word(3))];
    for (_, us) in t {
        if !(0..1_000_000).contains(&us) {
            return Err(Errno::EINVAL);
        }
    }
    Ok(Some([(t[0].0, t[0].1 * 1000), (t[1].0, t[1].1 * 1000)]))
}

/// `utimes(path, times)`.
pub fn sys_utimes(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, times) = (ctx.arg(0), ctx.arg(1));
    let times = read_timevals(ctx, times)?;
    utimes(ctx, AT_FDCWD, addr, times, 0)
}

/// `futimesat(dirfd, path, times)`.
pub fn sys_futimesat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, times) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2));
    let times = read_timevals(ctx, times)?;
    utimes(ctx, dirfd, addr, times, 0)
}

/// `utime(path, times)`: a `struct utimbuf` of two seconds, or now.
pub fn sys_utime(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, times) = (ctx.arg(0), ctx.arg(1));
    let times = if times == 0 {
        None
    } else {
        let mut b = [0u8; 16];
        ctx.space.read(times, &mut b)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(&b[..8]);
        let mut m = [0u8; 8];
        m.copy_from_slice(&b[8..]);
        Some([(i64::from_ne_bytes(a), 0), (i64::from_ne_bytes(m), 0)])
    };
    utimes(ctx, AT_FDCWD, addr, times, 0)
}

/// `truncate(path, length)`: a negative length `EINVAL` before the path is read; the path names
/// the file by an `O_PATH` descriptor and opens nothing for writing. A directory `EISDIR`, any
/// other file that is not regular `EINVAL`; a read-only view mount `EROFS`; past `RLIMIT_FSIZE`
/// the right to write (`EACCES`) and then `EFBIG`.
pub fn sys_truncate(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, len) = (ctx.arg(0), ctx.arg(1) as i64);
    if len < 0 {
        return Err(Errno::EINVAL);
    }
    let p = path::read_nonempty(ctx, addr)?;
    let limit = ctx.process.fsize_limit();
    resolve(ctx, AT_FDCWD, &p, true, |ctx, t| {
        let s = path::stat_target(ctx, t, true)?;
        match s.kind() {
            S_IFDIR => return Err(Errno::EISDIR),
            S_IFREG => {}
            _ => return Err(Errno::EINVAL),
        }
        if t.mount.read_only() {
            return Err(Errno::EROFS);
        }
        let host = ctx.kernel.host();
        let opened;
        let fd = if t.tree().is_some() {
            // A descriptor's link cuts its file, on the mount its open went through.
            let f = linked(ctx, t).ok_or(Errno::EACCES)?;
            let state = ctx.thread.fs.context.get().state();
            if mount_in_with(&state.view, f.mount, f.path(), Mount::read_only) == Some(true) {
                return Err(Errno::EROFS);
            }
            f.real().ok_or(Errno::EACCES)?.raw()
        } else {
            opened = opath(ctx, t)?;
            opened.raw()
        };
        if len as u64 > limit {
            host.access_at(fd, b"", W_OK, 0)?;
            crate::io::sig::raise_thread(ctx, crate::signals::SIGXFSZ);
            return Err(Errno::EFBIG);
        }
        host.truncate_fd(fd, len)?;
        Ok(0)
    })
}

const ST_VALID: i64 = 0x20;
const ST_RDONLY: i64 = 1;
const ST_RELATIME: i64 = 4096;

/// The `statfs` flags the view mount shows: its own flags in place of the guest's, the
/// filesystem's own read-only bit kept.
fn view_flags(guest: i64, m: &Mount) -> i64 {
    let mut f = ST_VALID | (guest & ST_RDONLY);
    if m.read_only() {
        f |= ST_RDONLY;
    }
    for flag in [
        MNT_NOSUID,
        MNT_NODEV,
        MNT_NOEXEC,
        MNT_NOATIME,
        MNT_NODIRATIME,
    ] {
        if m.has(flag) {
            f |= i64::from(flag);
        }
    }
    if m.has(MNT_RELATIME) {
        f |= ST_RELATIME;
    }
    f
}

/// The `statfs` of a tree: its magic, block size 4,096, name length 255, counts 0.
fn tree_statfs(magic: i64) -> StatFs {
    StatFs {
        fs_type: magic,
        bsize: 4096,
        namelen: 255,
        frsize: 4096,
        flags: ST_VALID,
        ..StatFs::default()
    }
}

/// The anonymous-inode filesystem's magic.
const ANON_MAGIC: i64 = 0x0904_1934;

/// What a `statfs` takes of a view mount: its flags with no guest bit, and its tree's magic.
type MountStatfs = (i64, i64);

fn mount_statfs(m: &Mount) -> MountStatfs {
    (
        view_flags(0, m),
        m.tree().map_or(ANON_MAGIC, trees::Tree::magic),
    )
}

/// The `statfs` of an open file: a real descriptor's with the view's flags (and the guest's
/// read-only bit), else its tree's, else the anonymous-inode filesystem's.
fn statfs_with(ctx: &ThreadContext, f: &ByFd, m: Option<MountStatfs>) -> SysResult<StatFs> {
    Ok(match (f.real(), m) {
        (Some(real), m) => {
            let mut s = ctx.kernel.host().fstatfs(real.raw())?;
            if let Some((flags, _)) = m {
                s.flags = flags | (s.flags & ST_RDONLY);
            }
            s
        }
        (None, Some((flags, magic))) => {
            let mut s = tree_statfs(magic);
            s.flags = flags;
            s
        }
        (None, None) => tree_statfs(ANON_MAGIC),
    })
}

/// `statfs(path, buf)`.
pub fn sys_statfs(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, buf) = (ctx.arg(0), ctx.arg(1));
    let p = path::read_nonempty(ctx, addr)?;
    let sf = resolve(ctx, AT_FDCWD, &p, true, |ctx, t| {
        if let Some(tree) = t.tree() {
            path::stat_target(ctx, t, true)?;
            // A descriptor's link: its file's filesystem, by the mount its open went through.
            if let Some(by) = linked(ctx, t) {
                let state = ctx.thread.fs.context.get().state();
                let m = mount_in_with(&state.view, by.mount, by.path(), mount_statfs);
                return statfs_with(ctx, &by, m);
            }
            let mut s = tree_statfs(tree.magic());
            s.flags = view_flags(0, &t.mount);
            return Ok(s);
        }
        let (fd, _) = opath_kind(ctx, t, true)?;
        let mut s = ctx.kernel.host().fstatfs(fd.raw())?;
        s.flags = view_flags(s.flags, &t.mount);
        Ok(s)
    })?;
    ctx.space.write(buf, &sf.to_bytes())?;
    Ok(0)
}

/// `fstatfs(fd, buf)`.
pub fn sys_fstatfs(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, buf) = (ctx.arg_i32(0), ctx.arg(1));
    let f = by_fd(ctx, if fd == AT_FDCWD { -1 } else { fd })?;
    let m = mount_with(ctx, f.mount, f.path(), mount_statfs);
    let sf = statfs_with(ctx, &f, m)?;
    ctx.space.write(buf, &sf.to_bytes())?;
    Ok(0)
}

/// The count of a directory read, capped at 64 KiB. The kernel keeps the count signed, so one
/// above `INT_MAX` takes no entry, as a count of 0: `EINVAL` while an entry is left, 0 at the end.
fn dents_count(count: u32) -> usize {
    if count > i32::MAX as u32 {
        return 0;
    }
    (count as usize).min(65_536)
}

/// Fills `out` with `getdents64` records of the directory `fd` names.
fn dents64(ctx: &mut ThreadContext, fd: i32, count: u32) -> SysResult<Vec<u8>> {
    let file = fd::file(ctx, fd)?;
    dents64_of(ctx, &file, count)
}

/// [`dents64`] of a file already looked up.
fn dents64_of(ctx: &mut ThreadContext, file: &Arc<OpenFile>, count: u32) -> SysResult<Vec<u8>> {
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    if !matches!(file.kind, FileKind::Directory | FileKind::PseudoDir) {
        return Err(Errno::ENOTDIR);
    }
    let count = dents_count(count);
    let Some(real) = file.real.as_ref() else {
        if let Some(records) = file.object.as_ref().and_then(|o| o.dirents(ctx, count)) {
            return records;
        }
        return sentry_dents64(ctx, file, count);
    };
    let mut out = vec![0u8; count];
    let n = ctx.kernel.host().getdents64(real.raw(), &mut out)?;
    out.truncate(n);
    Ok(out)
}

/// The `getdents64` records of a directory of the sentry's own, from the object's position: `.`
/// and `..`, then its entries. An entry's position is its index plus 2, except in a directory of
/// numbers only, listed ascending (`fd`, `fdinfo`, `task`), where it is the number plus 2, so a
/// listing that changes between two reads (a close of a listed descriptor) skips no entry, as the
/// kernel's positions do. `d_ino` is the position plus 1,000 and `d_off` the position plus 1. A
/// first record that does not fit answers `EINVAL`.
fn sentry_dents64(ctx: &ThreadContext, file: &OpenFile, count: usize) -> SysResult<Vec<u8>> {
    const SEEK_SET: u32 = 0;
    const SEEK_CUR: u32 = 1;
    const DT_DIR: u8 = 4;
    let o = crate::io::file::sentry_of(file).ok_or(Errno::ENOTDIR)?;
    let entries = o.list(ctx).ok_or(Errno::ENOTDIR)??;
    let start = o.seek(0, SEEK_CUR)?;
    let number = |n: &[u8]| -> Option<u64> {
        if n.is_empty() || n.len() > 18 || !n.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(n).ok()?.parse().ok()
    };
    let numbers: Option<Vec<u64>> = entries.iter().map(|(n, _)| number(n)).collect();
    let numbers = numbers.filter(|v| v.windows(2).all(|w| w[0] < w[1]));
    let mut items: Vec<(u64, &[u8], u8)> = vec![(0, b".", DT_DIR), (1, b"..", DT_DIR)];
    for (i, (name, kind)) in entries.iter().enumerate() {
        let pos = match &numbers {
            Some(v) => v[i] + 2,
            None => i as u64 + 2,
        };
        items.push((pos, name, *kind));
    }
    let mut out = Vec::new();
    let mut next = None;
    for (pos, name, kind) in items.into_iter().filter(|it| it.0 >= start) {
        let reclen = (19 + name.len() + 1).next_multiple_of(8);
        if out.len() + reclen > count {
            if out.is_empty() {
                return Err(Errno::EINVAL);
            }
            break;
        }
        let mut r = vec![0u8; reclen];
        r[0..8].copy_from_slice(&(pos + 1000).to_ne_bytes());
        r[8..16].copy_from_slice(&(pos as i64 + 1).to_ne_bytes());
        r[16..18].copy_from_slice(&(reclen as u16).to_ne_bytes());
        r[18] = kind;
        r[19..19 + name.len()].copy_from_slice(name);
        out.extend_from_slice(&r);
        next = Some(pos + 1);
    }
    if let Some(n) = next {
        o.seek(n as i64, SEEK_SET)?;
    }
    Ok(out)
}

/// `getdents64(fd, buf, count)`.
pub fn sys_getdents64(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, buf, count) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2));
    let file = fd::file(ctx, fd)?;
    if crate::io::carry::getdents64(ctx, &file, buf, u64::from(count)) {
        return Ok(0);
    }
    let out = dents64_of(ctx, &file, count)?;
    let offs = record_offsets(&out);
    deliver_dents(ctx, fd, buf, &out, &offs)
}

/// Each record's end in a `getdents64` buffer and its `d_off`, the position after it.
fn record_offsets(buf: &[u8]) -> Vec<(usize, i64)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 19 <= buf.len() {
        let reclen = usize::from(u16::from_ne_bytes([buf[at + 16], buf[at + 17]]));
        if reclen == 0 || at + reclen > buf.len() {
            break;
        }
        let mut off = [0u8; 8];
        off.copy_from_slice(&buf[at + 8..at + 16]);
        at += reclen;
        out.push((at, i64::from_ne_bytes(off)));
    }
    out
}

/// Writes the records to the application: where only some fit the writable memory, the whole
/// records that fit, the directory set back to the first record that did not (as the kernel
/// stops at the record whose copy faults); none at all `EFAULT`.
fn deliver_dents(
    ctx: &mut ThreadContext,
    fd: i32,
    buf: u64,
    out: &[u8],
    offs: &[(usize, i64)],
) -> SysResult<u64> {
    let Err(e) = ctx.space.write(buf, out) else {
        return Ok(out.len() as u64);
    };
    let mut written = 0usize;
    let mut last = None;
    for &(end, off) in offs {
        if ctx
            .space
            .write(buf + written as u64, &out[written..end])
            .is_err()
        {
            break;
        }
        written = end;
        last = Some(off);
    }
    let Some(off) = last else {
        return Err(e);
    };
    let file = fd::file(ctx, fd)?;
    match (file.raw(), crate::io::file::sentry_of(&file)) {
        (Some(real), _) => {
            ctx.kernel.host().io_lseek(real, off, 0)?;
        }
        // A sentry directory's `d_off` is the index of the record after it, its position.
        (None, Some(o)) => {
            o.seek(off, 0)?;
        }
        (None, None) => {}
    }
    Ok(written as u64)
}

/// Converts `getdents64` records in place to the old form: the name one byte sooner, the type in
/// the record's last byte.
pub fn to_old_dirents(buf: &mut [u8]) {
    let mut at = 0;
    while at + 19 <= buf.len() {
        let reclen = usize::from(u16::from_ne_bytes([buf[at + 16], buf[at + 17]]));
        if reclen < 20 || at + reclen > buf.len() {
            break;
        }
        let kind = buf[at + 18];
        buf.copy_within(at + 19..at + reclen, at + 18);
        buf[at + reclen - 1] = kind;
        at += reclen;
    }
}

/// `getdents(fd, buf, count)`: the 64-bit form converted.
pub fn sys_getdents(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, buf, count) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2));
    let mut out = dents64(ctx, fd, count)?;
    let offs = record_offsets(&out);
    to_old_dirents(&mut out);
    deliver_dents(ctx, fd, buf, &out, &offs)
}

#[cfg(test)]
#[path = "meta.test.rs"]
mod tests;
