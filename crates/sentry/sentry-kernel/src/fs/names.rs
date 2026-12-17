//! The name changes: `mkdir`, `mknod`, `symlink`, `unlink`, `rmdir`, `rename` and `link`, each
//! in its forms.
//!
//! A call splits its path into the parent and the last name and opens the parent `O_PATH |
//! O_DIRECTORY` under the view scope (a parent at its mount's root takes the mount's own
//! descriptor). The parent's view mount decides `EROFS`; a removed or moved name that is a view
//! mount point answers `EBUSY`; a hard link or a rename between two view mounts answers `EXDEV`.

use std::sync::atomic::Ordering;

use super::fs_state;
use super::meta::{ByFd, by_fd, mount_of};
use super::path::{self, Parent, parent, resolve};
use super::trees::Tree;
use super::types::{
    AT_EMPTY_PATH, AT_FDCWD, AT_REMOVEDIR, AT_SYMLINK_FOLLOW, O_NOFOLLOW, O_PATH, PATH_MAX,
    RENAME_EXCHANGE, RENAME_NOREPLACE, RENAME_WHITEOUT, S_IFBLK, S_IFCHR, S_IFDIR, S_IFIFO, S_IFMT,
    S_IFREG, S_IFSOCK, W_OK, X_OK,
};
use crate::context::ThreadContext;
use crate::platform::{Errno, HostFd, SysResult};
use crate::task::cred::CAP_DAC_READ_SEARCH;

/// The answer of a name change below a tree: `/proc` by its lookup, the others `EROFS`.
fn tree_answer(ctx: &ThreadContext, p: &Parent, exists_answer: Errno) -> Errno {
    match p.target.tree() {
        Some(Tree::Proc) => {
            let view = ctx.thread.fs.context.get().state().view.clone();
            match p
                .name_target(&view)
                .and_then(|t| path::lstat_target(ctx, &t))
            {
                Ok(_) => exists_answer,
                Err(e) => e,
            }
        }
        _ => Errno::EROFS,
    }
}

/// The answer of a change of a name that exists in a `/proc` directory: the directory of a
/// process or a thread is immutable (`EPERM`); another refuses the write by its mode (`EACCES`)
/// unless the caller holds `CAP_DAC_OVERRIDE`, and then `/proc` refuses the change (`EPERM`).
fn proc_change_answer(ctx: &ThreadContext, p: &Parent) -> Errno {
    if super::meta::immutable_proc_dir(&p.target.rel)
        || ctx
            .thread
            .creds
            .get()
            .has(crate::task::cred::CAP_DAC_OVERRIDE)
    {
        Errno::EPERM
    } else {
        Errno::EACCES
    }
}

/// Whether the name exists, looked at with no follow.
fn name_exists(ctx: &mut ThreadContext, p: &Parent) -> SysResult<bool> {
    let view = fs_state(ctx).view.clone();
    let t = p.name_target(&view)?;
    match path::lstat_target(ctx, &t) {
        Ok(_) => Ok(true),
        Err(e) if e == Errno::ENOENT => Ok(false),
        Err(e) => Err(e),
    }
}

/// The kernel's create order of a new name: where the path has a trailing `/` and the call makes
/// no directory, or the parent's mount is read-only, the name is looked up first (an existing
/// name `EEXIST`, a trailing `/` on a missing one `ENOENT`); then a read-only mount `EROFS`.
fn new_name(ctx: &mut ThreadContext, p: &Parent, makes_dir: bool) -> SysResult<i32> {
    if p.dotted() {
        return Err(Errno::EEXIST);
    }
    if p.target.tree().is_some() {
        return Err(tree_answer(ctx, p, Errno::EEXIST));
    }
    let ro = p.target.mount.read_only();
    if (p.trailing && !makes_dir) || ro {
        if name_exists(ctx, p)? {
            return Err(Errno::EEXIST);
        }
        if p.trailing && !makes_dir {
            return Err(Errno::ENOENT);
        }
    }
    if ro {
        return Err(Errno::EROFS);
    }
    p.dir(Errno::EROFS)
}

/// The path of a Unix socket's bind, resolved in the view as the kernel makes a new name: the
/// parent opened `O_PATH | O_DIRECTORY` (`ECONNREFUSED` below a sentry tree); a last name that
/// is `.`, `..` or empty, or that exists (a link is not followed), `EADDRINUSE`; a trailing `/`
/// on a missing name `ENOENT`; a read-only mount `EROFS`. Answers the parent's descriptor and
/// the last name, for the guest's `/proc/self/fd/<dir>/<name>`.
pub fn unix_bind_path(ctx: &mut ThreadContext, path: &[u8]) -> SysResult<(HostFd, Vec<u8>)> {
    let par = parent(ctx, AT_FDCWD, path)?;
    if par.target.tree().is_some() {
        return Err(Errno::ECONNREFUSED);
    }
    if par.dotted() || name_exists(ctx, &par)? {
        return Err(Errno::EADDRINUSE);
    }
    if par.trailing {
        return Err(Errno::ENOENT);
    }
    if par.target.mount.read_only() {
        return Err(Errno::EROFS);
    }
    let dir = par.fd.clone().ok_or(Errno::ECONNREFUSED)?;
    Ok((dir, par.name))
}

/// The socket file of a Unix connect or send, resolved in the view with its last name followed
/// and opened `O_PATH`: a sentry tree `ECONNREFUSED`; a path that ends in `/`, `.` or `..`
/// needs a directory there (`ENOTDIR`). Answers the descriptor, for the guest's
/// `/proc/self/fd/<socket>`, and the file's identity, the key of its listener.
pub fn unix_socket_path(
    ctx: &mut ThreadContext,
    path: &[u8],
) -> SysResult<(HostFd, super::types::FileId)> {
    let (opened, id) = resolve(ctx, AT_FDCWD, path, true, |ctx, t| {
        if t.tree().is_some() {
            // A link of the tree on the way (`/proc/<id>/root/...`) sends the lookup to the
            // walk; a node of the tree itself is no socket.
            path::stat_target(ctx, t, true)?;
            return Err(Errno::ECONNREFUSED);
        }
        path::open_target(ctx, t, O_PATH, 0)
    })?;
    if path::needs_dir(path) && id.kind != S_IFDIR {
        return Err(Errno::ENOTDIR);
    }
    Ok((opened, id))
}

fn umask(ctx: &mut ThreadContext) -> u32 {
    super::context(ctx).umask()
}

/// `mkdir(path, mode)`.
pub fn sys_mkdir(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, mode) = (ctx.arg(0), ctx.arg_u32(1));
    mkdir(ctx, AT_FDCWD, addr, mode)
}

/// `mkdirat(dirfd, path, mode)`.
pub fn sys_mkdirat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, mode) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2));
    mkdir(ctx, dirfd, addr, mode)
}

fn mkdir(ctx: &mut ThreadContext, dirfd: i32, addr: u64, mode: u32) -> SysResult<u64> {
    let p = path::read_nonempty(ctx, addr)?;
    let par = parent(ctx, dirfd, &p)?;
    let dir = new_name(ctx, &par, true)?;
    let mode = mode & 0o7777 & !umask(ctx);
    ctx.kernel.host().mkdir_at(dir, &par.name, mode)?;
    Ok(0)
}

/// `mknod(path, mode, dev)`.
pub fn sys_mknod(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (addr, mode, dev) = (ctx.arg(0), ctx.arg_u32(1), ctx.arg_u32(2));
    mknod(ctx, AT_FDCWD, addr, mode, dev)
}

/// `mknodat(dirfd, path, mode, dev)`.
pub fn sys_mknodat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, mode, dev) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2), ctx.arg_u32(3));
    mknod(ctx, dirfd, addr, mode, dev)
}

/// `mknod`: the type before the path (regular or 0, character, block, FIFO and socket pass; a
/// directory `EPERM`; any other `EINVAL`); the new-name order; a device then answers `EPERM`
/// after the parent's write and search right, with `CAP_MKNOD` too.
fn mknod(ctx: &mut ThreadContext, dirfd: i32, addr: u64, mode: u32, _dev: u32) -> SysResult<u64> {
    let kind = mode & S_IFMT;
    match kind {
        0 | S_IFREG | S_IFCHR | S_IFBLK | S_IFIFO | S_IFSOCK => {}
        S_IFDIR => return Err(Errno::EPERM),
        _ => return Err(Errno::EINVAL),
    }
    let p = path::read_nonempty(ctx, addr)?;
    let par = parent(ctx, dirfd, &p)?;
    let dir = new_name(ctx, &par, false)?;
    if kind == S_IFCHR || kind == S_IFBLK {
        if name_exists(ctx, &par)? {
            return Err(Errno::EEXIST);
        }
        let host = ctx.kernel.host();
        if host.fstat(dir)?.nlink == 0 {
            return Err(Errno::ENOENT);
        }
        host.access_at(dir, b"", W_OK | X_OK, 0)?;
        return Err(Errno::EPERM);
    }
    let kind = if kind == 0 { S_IFREG } else { kind };
    let perm = mode & 0o7777 & !umask(ctx);
    ctx.kernel.host().mknod_at(dir, &par.name, kind | perm, 0)?;
    Ok(0)
}

/// `symlink(target, path)`.
pub fn sys_symlink(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (target, addr) = (ctx.arg(0), ctx.arg(1));
    symlink(ctx, target, AT_FDCWD, addr)
}

/// `symlinkat(target, dirfd, path)`.
pub fn sys_symlinkat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (target, dirfd, addr) = (ctx.arg(0), ctx.arg_i32(1), ctx.arg(2));
    symlink(ctx, target, dirfd, addr)
}

/// `symlink`: the target first (raw bytes, at most 4,095, empty `ENOENT`), then the new-name
/// order (a trailing `/` makes nothing).
fn symlink(ctx: &mut ThreadContext, target: u64, dirfd: i32, addr: u64) -> SysResult<u64> {
    let text = path::read_nonempty(ctx, target)?;
    if text.len() > PATH_MAX {
        return Err(Errno::ENAMETOOLONG);
    }
    let p = path::read_nonempty(ctx, addr)?;
    let par = parent(ctx, dirfd, &p)?;
    let dir = new_name(ctx, &par, false)?;
    ctx.kernel.host().symlink_at(&text, dir, &par.name)?;
    Ok(0)
}

/// `unlink(path)`.
pub fn sys_unlink(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    unlink(ctx, AT_FDCWD, addr, 0)
}

/// `rmdir(path)`.
pub fn sys_rmdir(ctx: &mut ThreadContext) -> SysResult<u64> {
    let addr = ctx.arg(0);
    unlink(ctx, AT_FDCWD, addr, AT_REMOVEDIR)
}

/// `unlinkat(dirfd, path, flags)`: a flag other than `AT_REMOVEDIR` `EINVAL`.
pub fn sys_unlinkat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, flags) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2));
    if flags & !AT_REMOVEDIR != 0 {
        return Err(Errno::EINVAL);
    }
    unlink(ctx, dirfd, addr, flags)
}

/// A removed name: the parent; the dotted names; the parent's mount writable (`EROFS`); a
/// trailing `/` on an `unlink`; no view mount at the name (`EBUSY`).
fn unlink(ctx: &mut ThreadContext, dirfd: i32, addr: u64, flags: u32) -> SysResult<u64> {
    let rmdir = flags & AT_REMOVEDIR != 0;
    let p = path::read_nonempty(ctx, addr)?;
    let par = parent(ctx, dirfd, &p)?;
    if par.dotted() {
        return Err(if !rmdir {
            Errno::EISDIR
        } else if par.name == b"." {
            Errno::EINVAL
        } else if par.name == b".." {
            Errno::ENOTEMPTY
        } else {
            Errno::EBUSY
        });
    }
    if par.target.tree().is_some() {
        let view = fs_state(ctx).view.clone();
        if rmdir
            && let Ok(t) = par.name_target(&view)
            && path::lstat_target(ctx, &t).is_ok_and(|s| !s.is_dir())
        {
            return Err(Errno::ENOTDIR);
        }
        // A name of an mqueue mount unlinks its queue.
        if par.target.tree() == Some(Tree::Mqueue) && !rmdir && !par.trailing {
            if par.target.mount.read_only() {
                return Err(Errno::EROFS);
            }
            if !path::tree_path(&par.target.rel).iter().all(|&b| b == b'/') {
                return Err(Errno::ENOENT);
            }
            return crate::ipc::mq::unlink_in_tree(ctx, &par.name).map(|()| 0);
        }
        let answer = proc_change_answer(ctx, &par);
        return Err(tree_answer(ctx, &par, answer));
    }
    if par.target.mount.read_only() {
        return Err(Errno::EROFS);
    }
    let view = fs_state(ctx).view.clone();
    if !rmdir && par.trailing {
        let t = par.name_target(&view)?;
        let s = path::lstat_target(ctx, &t)?;
        return Err(if s.is_dir() {
            Errno::EISDIR
        } else {
            Errno::ENOTDIR
        });
    }
    if view.is_mount_root(&par.path()) {
        if !name_exists(ctx, &par)? {
            return Err(Errno::ENOENT);
        }
        return Err(Errno::EBUSY);
    }
    let dir = par.dir(Errno::EROFS)?;
    ctx.kernel.host().unlink_at(dir, &par.name, flags)?;
    if rmdir {
        ctx.kernel.fs.removed_dirs.fetch_add(1, Ordering::AcqRel);
    }
    Ok(0)
}

/// `rename(old, new)`.
pub fn sys_rename(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (old, new) = (ctx.arg(0), ctx.arg(1));
    rename(ctx, AT_FDCWD, old, AT_FDCWD, new, 0)
}

/// `renameat(olddirfd, old, newdirfd, new)`.
pub fn sys_renameat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (od, old, nd, new) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_i32(2), ctx.arg(3));
    rename(ctx, od, old, nd, new, 0)
}

/// `renameat2(olddirfd, old, newdirfd, new, flags)`.
pub fn sys_renameat2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (od, old, nd, new, flags) = (
        ctx.arg_i32(0),
        ctx.arg(1),
        ctx.arg_i32(2),
        ctx.arg(3),
        ctx.arg_u32(4),
    );
    rename(ctx, od, old, nd, new, flags)
}

/// `rename`: the flags; both parents, the old one first (one open when both names have the same
/// directory text and base); the dotted names; a trailing `/`; two view mounts `EXDEV` before
/// any flag of either; `EROFS`; busy names; `RENAME_WHITEOUT` `EINVAL`.
fn rename(
    ctx: &mut ThreadContext,
    od: i32,
    old: u64,
    nd: i32,
    new: u64,
    flags: u32,
) -> SysResult<u64> {
    if flags & !(RENAME_NOREPLACE | RENAME_EXCHANGE | RENAME_WHITEOUT) != 0
        || (flags & RENAME_EXCHANGE != 0 && flags & (RENAME_NOREPLACE | RENAME_WHITEOUT) != 0)
    {
        return Err(Errno::EINVAL);
    }
    let old_path = path::read_nonempty(ctx, old)?;
    let new_path = path::read_nonempty(ctx, new)?;
    let op = parent(ctx, od, &old_path)?;
    let same = od == nd && path::split(&old_path).0 == path::split(&new_path).0;
    let np = if same {
        let (_, name, trailing) = path::split(&new_path);
        Parent {
            target: op.target.clone(),
            fd: op.fd.clone(),
            name: name.to_vec(),
            trailing,
        }
    } else {
        parent(ctx, nd, &new_path)?
    };
    if op.dotted() {
        return Err(Errno::EBUSY);
    }
    if np.dotted() {
        return Err(if flags & RENAME_NOREPLACE != 0 {
            Errno::EEXIST
        } else {
            Errno::EBUSY
        });
    }
    let view = fs_state(ctx).view.clone();
    let exchange = flags & RENAME_EXCHANGE != 0;
    if op.trailing || np.trailing {
        let ot = op.name_target(&view)?;
        let os = path::lstat_target(ctx, &ot)?;
        if exchange {
            for p in [&op, &np] {
                if p.trailing {
                    let t = p.name_target(&view)?;
                    if !path::lstat_target(ctx, &t)?.is_dir() {
                        return Err(Errno::ENOTDIR);
                    }
                }
            }
        } else if !os.is_dir() {
            return Err(Errno::ENOTDIR);
        }
    }
    let (ot, nt) = (op.target.tree(), np.target.tree());
    if op.target.mount.id != np.target.mount.id {
        return Err(Errno::EXDEV);
    }
    if ot.is_some() || nt.is_some() {
        return rename_in_tree(ctx, &op, &np, flags);
    }
    if op.target.mount.read_only() {
        return Err(Errno::EROFS);
    }
    if view.mount_at_or_below(&op.path()) {
        return Err(Errno::EBUSY);
    }
    if flags & RENAME_NOREPLACE == 0 {
        let busy = if exchange {
            view.mount_at_or_below(&np.path())
        } else {
            view.is_mount_root(&np.path())
        };
        if busy {
            return Err(Errno::EBUSY);
        }
    }
    if flags & RENAME_WHITEOUT != 0 {
        return Err(Errno::EINVAL);
    }
    let (odir, ndir) = (op.dir(Errno::EROFS)?, np.dir(Errno::EROFS)?);
    ctx.kernel
        .host()
        .rename_at(odir, &op.name, ndir, &np.name, flags)?;
    ctx.kernel.fs.moved(ctx.thread.id());
    if !exchange {
        ctx.kernel.fs.removed_dirs.fetch_add(1, Ordering::AcqRel);
    }
    Ok(0)
}

/// A rename within a sentry tree: read-only trees `EROFS`; one node renamed to itself 0
/// (`EEXIST` with no-replace); a missing new name `ENOENT`, an existing one `EEXIST` with
/// no-replace.
fn rename_in_tree(ctx: &mut ThreadContext, op: &Parent, np: &Parent, flags: u32) -> SysResult<u64> {
    if op.target.mount.read_only() {
        return Err(Errno::EROFS);
    }
    let view = fs_state(ctx).view.clone();
    let ot = op.name_target(&view)?;
    let same = op.target.tree() == np.target.tree()
        && np.name_target(&view).is_ok_and(|nt| nt.path == ot.path);
    if op.target.tree() != Some(Tree::Proc) && !same {
        return Err(Errno::EROFS);
    }
    path::lstat_target(ctx, &ot)?;
    let nt = np.name_target(&view)?;
    let exists = path::lstat_target(ctx, &nt).is_ok();
    if ot.path == nt.path {
        return if flags & RENAME_NOREPLACE != 0 {
            Err(Errno::EEXIST)
        } else {
            Ok(0)
        };
    }
    if !exists {
        return Err(Errno::ENOENT);
    }
    Err(if flags & RENAME_NOREPLACE != 0 {
        Errno::EEXIST
    } else {
        proc_change_answer(ctx, op)
    })
}

/// `link(old, new)`.
pub fn sys_link(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (old, new) = (ctx.arg(0), ctx.arg(1));
    link(ctx, AT_FDCWD, old, AT_FDCWD, new, 0)
}

/// `linkat(olddirfd, old, newdirfd, new, flags)`.
pub fn sys_linkat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (od, old, nd, new, flags) = (
        ctx.arg_i32(0),
        ctx.arg(1),
        ctx.arg_i32(2),
        ctx.arg(3),
        ctx.arg_u32(4),
    );
    link(ctx, od, old, nd, new, flags)
}

/// What a hard link links.
enum Source {
    /// A path's file: its view mount and an `O_PATH` descriptor of it.
    Path(u64, crate::platform::HostFd),
    /// A descriptor's file.
    Fd(ByFd),
}

/// `link`: the flags; the old name's lookup (a descriptor's file needs the opener's credentials
/// or `CAP_DAC_READ_SEARCH`, and a real file, else `ENOENT`; a followed descriptor's link names
/// its file); the new-name order; two view mounts `EEXIST` when the new name exists, else
/// `EXDEV`; a tree source `EXDEV` once the new name is ready; a directory source the new name's
/// existence, a removed parent `ENOENT`, the parent's write right, then `EPERM`.
fn link(
    ctx: &mut ThreadContext,
    od: i32,
    old: u64,
    nd: i32,
    new: u64,
    flags: u32,
) -> SysResult<u64> {
    if flags & !(AT_SYMLINK_FOLLOW | AT_EMPTY_PATH) != 0 {
        return Err(Errno::EINVAL);
    }
    let old_path = path::read_path(ctx, old)?;
    let (source, dir_source) = if old_path.is_empty() {
        if flags & AT_EMPTY_PATH == 0 {
            return Err(Errno::ENOENT);
        }
        let f = by_fd(ctx, od)?;
        let creds = ctx.creds();
        let opener = f.file.as_ref().map_or(0, |x| x.opener());
        if opener != ctx.thread.creds.id() && !creds.has(CAP_DAC_READ_SEARCH) {
            return Err(Errno::ENOENT);
        }
        if f.real().is_none() {
            return Err(Errno::ENOENT);
        }
        let dir = super::meta::stat_file(ctx, &f)?.is_dir();
        (Source::Fd(f), dir)
    } else {
        let follow = flags & AT_SYMLINK_FOLLOW != 0;
        let resolved = resolve(ctx, od, &old_path, follow, |ctx, t| {
            let s = path::stat_target(ctx, t, follow)?;
            if t.tree().is_some() {
                // A followed descriptor's link names the descriptor's file: the name is the
                // link's, so no opener's right is asked.
                if follow
                    && let Some(f) = super::meta::linked(ctx, t)
                    && f.real().is_some()
                {
                    return Ok(Some((Source::Fd(f), s.is_dir())));
                }
                return Ok(None);
            }
            let (fd, _) = path::open_target(ctx, t, O_PATH | O_NOFOLLOW, 0)?;
            Ok(Some((Source::Path(t.mount.id, fd), s.is_dir())))
        })?;
        match resolved {
            Some(s) => s,
            // A tree source: a new name in `/proc` answers its own lookup first.
            None => {
                let new_path = path::read_nonempty(ctx, new)?;
                let np = parent(ctx, nd, &new_path)?;
                if np.target.tree() == Some(Tree::Proc) {
                    // The new name is looked up first: an existing one `EEXIST`.
                    return Err(tree_answer(ctx, &np, Errno::EEXIST));
                }
                // The new name's own answers (`EEXIST`, `EROFS`) come before the mounts'.
                new_name(ctx, &np, false)?;
                return Err(Errno::EXDEV);
            }
        }
    };
    let new_path = path::read_nonempty(ctx, new)?;
    let np = parent(ctx, nd, &new_path)?;
    let dir = new_name(ctx, &np, false)?;
    let (mount, fd) = match &source {
        Source::Path(m, fd) => (*m, fd.raw()),
        Source::Fd(f) => {
            let m = mount_of(ctx, f.mount, f.path()).map_or(0, |m| m.id);
            let real = f.real().ok_or(Errno::ENOENT)?;
            (m, real.raw())
        }
    };
    if mount != np.target.mount.id {
        return Err(if name_exists(ctx, &np)? {
            Errno::EEXIST
        } else {
            Errno::EXDEV
        });
    }
    if dir_source {
        // The kernel's checks of a create come before a directory's refusal.
        if name_exists(ctx, &np)? {
            return Err(Errno::EEXIST);
        }
        let host = ctx.kernel.host();
        if host.fstat(dir)?.nlink == 0 {
            return Err(Errno::ENOENT);
        }
        host.access_at(dir, b"", W_OK | X_OK, 0)?;
        return Err(Errno::EPERM);
    }
    ctx.kernel.host().link_at(fd, dir, &np.name)?;
    drop(source);
    Ok(0)
}

#[cfg(test)]
#[path = "names.test.rs"]
mod tests;
