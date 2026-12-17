//! Opens: `open`, `openat`, `creat` and `openat2`.
//!
//! The path resolves by the fast attempt and the walk; the resolved name opens under the view
//! scope from the mount's root or an anchor, non-blocking and close-on-exec, asking its type and
//! inode alone. Regular files, directories, links (`O_PATH`), FIFOs and sockets stay; any other
//! type closes and answers `EACCES`: no device node is ever opened.

use std::sync::Arc;

use super::fd::{self, FileKind, OpenFile, OpenFileInit, open_status};
use super::fs_state;
use super::path::{self, Scope, Target, resolve_plain, target_of, trailing_slash, walk_scoped_at};
use super::trees;
use super::types::{
    AT_FDCWD, FileId, MNT_NODEV, O_ACCMODE, O_ASYNC, O_CLOEXEC, O_CREAT, O_DIRECTORY, O_EXCL,
    O_NOCTTY, O_NOFOLLOW, O_NONBLOCK, O_PATH, O_RDONLY, O_TMPFILE, O_TMPFILE_BIT, O_TRUNC,
    O_WRONLY, RESOLVE_BENEATH, RESOLVE_CACHED, RESOLVE_IN_ROOT, RESOLVE_NO_MAGICLINKS,
    RESOLVE_NO_SYMLINKS, RESOLVE_NO_XDEV, S_IFDIR, S_IFIFO, S_IFLNK, S_IFREG, S_IFSOCK,
    VALID_OPEN_FLAGS,
};
use super::view::{Mount, Plain};
use crate::context::ThreadContext;
use crate::platform::{Errno, HostFd, SysResult};

/// `open(path, flags, mode)`.
pub fn sys_open(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (path, flags, mode) = (ctx.arg(0), ctx.arg_u32(1), ctx.arg_u32(2));
    open_classic(ctx, AT_FDCWD, path, flags, mode)
}

/// `openat(dirfd, path, flags, mode)`.
pub fn sys_openat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, path, flags, mode) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg_u32(2), ctx.arg_u32(3));
    open_classic(ctx, dirfd, path, flags, mode)
}

/// `creat(path, mode)`: `openat(AT_FDCWD, path, O_CREAT | O_WRONLY | O_TRUNC, mode)`.
pub fn sys_creat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (path, mode) = (ctx.arg(0), ctx.arg_u32(1));
    open_classic(ctx, AT_FDCWD, path, O_CREAT | O_WRONLY | O_TRUNC, mode)
}

/// Whether the flags make a file: `O_CREAT` or the full `O_TMPFILE`.
fn creates(flags: u32) -> bool {
    flags & O_CREAT != 0 || flags & O_TMPFILE == O_TMPFILE
}

/// The checks `open` and `openat` make before the path is read: unknown bits dropped (and every
/// flag but `O_DIRECTORY`, `O_NOFOLLOW`, `O_PATH` and `O_CLOEXEC` with `O_PATH`);
/// `O_CREAT | O_DIRECTORY` and an `O_TMPFILE` bit without `O_DIRECTORY` or with `O_RDONLY`
/// answer `EINVAL`.
pub fn classic_flags(flags: u32) -> SysResult<u32> {
    let mut flags = flags & VALID_OPEN_FLAGS;
    if flags & O_PATH != 0 {
        flags &= O_DIRECTORY | O_NOFOLLOW | O_PATH | O_CLOEXEC;
    }
    if flags & O_CREAT != 0 && flags & O_DIRECTORY != 0 && flags & O_TMPFILE_BIT == 0 {
        return Err(Errno::EINVAL);
    }
    if flags & O_TMPFILE_BIT != 0 && (flags & O_DIRECTORY == 0 || flags & O_ACCMODE == O_RDONLY) {
        return Err(Errno::EINVAL);
    }
    Ok(flags)
}

fn open_classic(
    ctx: &mut ThreadContext,
    dirfd: i32,
    addr: u64,
    flags: u32,
    mode: u32,
) -> SysResult<u64> {
    let flags = classic_flags(flags)?;
    let path = path::read_nonempty(ctx, addr)?;
    let mode = if creates(flags) { mode & 0o7777 } else { 0 };
    open_path_as(ctx, dirfd, &path, flags, mode, 0, true).map(|fd| fd as u64)
}

/// `openat2(dirfd, path, how, size)`: the struct's checks before the path is read, then an
/// ordinary open with no resolve bit, else the sentry's scoped walk name by name.
pub fn sys_openat2(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (dirfd, addr, how_addr, size) = (ctx.arg_i32(0), ctx.arg(1), ctx.arg(2), ctx.arg(3));
    if size < 24 {
        return Err(Errno::EINVAL);
    }
    if size > 4096 {
        return Err(Errno::E2BIG);
    }
    let mut how = vec![0u8; size as usize];
    ctx.space.read(how_addr, &mut how)?;
    if how[24..].iter().any(|&b| b != 0) {
        return Err(Errno::E2BIG);
    }
    let word = |i: usize| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&how[i * 8..i * 8 + 8]);
        u64::from_ne_bytes(b)
    };
    let (flags, mode, resolve) = (word(0), word(1), word(2));
    let flags = openat2_flags(flags, mode, resolve)?;
    if resolve & RESOLVE_CACHED != 0 && (flags & O_CREAT != 0 || flags & O_TRUNC != 0) {
        return Err(Errno::EAGAIN);
    }
    let path = path::read_nonempty(ctx, addr)?;
    open_path(
        ctx,
        dirfd,
        &path,
        flags,
        mode as u32,
        resolve & !RESOLVE_CACHED,
    )
    .map(|fd| fd as u64)
}

/// The checks of `openat2`'s flags, mode and resolve bits, in the kernel's order.
pub fn openat2_flags(flags: u64, mode: u64, resolve: u64) -> SysResult<u32> {
    if flags & !u64::from(VALID_OPEN_FLAGS) != 0 {
        return Err(Errno::EINVAL);
    }
    let all = RESOLVE_BENEATH
        | RESOLVE_IN_ROOT
        | RESOLVE_NO_MAGICLINKS
        | RESOLVE_NO_SYMLINKS
        | RESOLVE_NO_XDEV
        | RESOLVE_CACHED;
    if resolve & !all != 0
        || resolve & (RESOLVE_BENEATH | RESOLVE_IN_ROOT) == RESOLVE_BENEATH | RESOLVE_IN_ROOT
    {
        return Err(Errno::EINVAL);
    }
    let flags = flags as u32;
    if (mode != 0 && !creates(flags)) || mode > 0o7777 {
        return Err(Errno::EINVAL);
    }
    if flags & O_CREAT != 0 && flags & O_DIRECTORY != 0 && flags & O_TMPFILE_BIT == 0 {
        return Err(Errno::EINVAL);
    }
    if flags & O_TMPFILE_BIT != 0 && (flags & O_DIRECTORY == 0 || flags & O_ACCMODE == O_RDONLY) {
        return Err(Errno::EINVAL);
    }
    if flags & O_PATH != 0 && flags & !(O_PATH | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC) != 0 {
        return Err(Errno::EINVAL);
    }
    Ok(flags)
}

/// What the resolution of an open found: a real file with its view path and view mount, or a
/// tree's node.
enum Opened {
    Real(Arc<[u8]>, Arc<Mount>, HostFd, FileId),
    Tree(Target),
}

/// Whether an open is for `ioctl` only: access mode 3, which neither reads nor writes, and takes
/// no write access to its mount.
fn ioctl_only(flags: u32) -> bool {
    flags & O_ACCMODE == O_ACCMODE && flags & O_PATH == 0
}

/// Whether an open writes the file: a write access mode, a truncate, or an unnamed file.
fn open_writes(flags: u32) -> bool {
    matches!(flags & O_ACCMODE, 1 | 2) && flags & O_PATH == 0
        || flags & O_TRUNC != 0
        || flags & O_TMPFILE_BIT != 0
}

/// The flags of the guest's open: less `O_NOCTTY` and `O_ASYNC`, non-blocking and close-on-exec;
/// an `O_PATH` open passes only `O_PATH | O_DIRECTORY | O_NOFOLLOW` (and close-on-exec).
fn guest_flags(flags: u32) -> u32 {
    if flags & O_PATH != 0 {
        flags & (O_PATH | O_DIRECTORY | O_NOFOLLOW) | O_CLOEXEC
    } else {
        flags & !(O_NOCTTY | O_ASYNC) | O_NONBLOCK | O_CLOEXEC
    }
}

/// Opens `path` from `dirfd` with checked flags and a mode that has been masked to `0o7777`;
/// `resolve` holds `openat2`'s resolve bits. Answers the installed number.
pub fn open_path(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path: &[u8],
    flags: u32,
    mode: u32,
    resolve: u64,
) -> SysResult<i32> {
    open_path_as(ctx, dirfd, path, flags, mode, resolve, false)
}

/// [`open_path`]; a `classic` open (`open`, `creat`, `openat`) gives a regular real file its slot
/// in the pages of numbers as it gives it its number.
fn open_path_as(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path: &[u8],
    flags: u32,
    mode: u32,
    resolve: u64,
    classic: bool,
) -> SysResult<i32> {
    let trailing = trailing_slash(path);
    if trailing && flags & O_CREAT != 0 {
        return Err(Errno::EISDIR);
    }
    let create = creates(flags);
    // An open that makes no file has mode 0 and reads no umask.
    let mode = if create && mode != 0 {
        mode & !super::context(ctx).umask()
    } else {
        0
    };
    let follow = flags & O_NOFOLLOW == 0 && flags & (O_CREAT | O_EXCL) != O_CREAT | O_EXCL;
    let gflags = guest_flags(flags);
    let opened = if resolve == 0 {
        resolve_open(ctx, dirfd, path, follow, flags, gflags, mode)?
    } else {
        scoped_open(
            ctx,
            dirfd,
            path,
            follow || trailing,
            flags,
            gflags,
            mode,
            resolve,
        )?
    };
    let file = match opened {
        Opened::Tree(t) => {
            let tree = t.tree().ok_or(Errno::EACCES)?;
            let inner = path::tree_path(&t.rel);
            // A device through a `nodev` mount does not open; a path open names it.
            if flags & O_PATH == 0
                && t.mount.has(MNT_NODEV)
                && crate::pseudo::trees::nodev_refuses(tree, &inner)
            {
                return Err(Errno::EACCES);
            }
            let file = trees::open(ctx, tree, &inner, flags, mode)?;
            // A directory of a tree that has no one place (a devpts instance, an mqueue mount,
            // a masked path's cover) is a base at the view path its open went through; any
            // other file of a tree keeps the view mount it was opened through.
            if file.kind == FileKind::PseudoDir
                && matches!(
                    tree,
                    trees::Tree::Devpts(_) | trees::Tree::Mqueue | trees::Tree::Empty
                )
            {
                file.at_view_path(t.path.clone().into(), t.mount.id)
            } else if file.mount == 0 {
                file.through_mount(t.mount.id)
            } else {
                file
            }
        }
        Opened::Real(view_path, mount, fd, id) => {
            // The type check: anything but a regular file, a directory, a link, a FIFO and a
            // socket closes and answers `EACCES`, also under `O_PATH`.
            if !matches!(id.kind, S_IFREG | S_IFDIR | S_IFLNK | S_IFIFO | S_IFSOCK) {
                drop(fd);
                return Err(Errno::EACCES);
            }
            if id.kind != S_IFDIR
                && (trailing || (flags & O_DIRECTORY != 0 && flags & O_TMPFILE != O_TMPFILE))
            {
                drop(fd);
                return Err(Errno::ENOTDIR);
            }
            let writes = matches!(flags & O_ACCMODE, 1 | 2) && flags & O_PATH == 0;
            let through = super::view::Through::new(&mount.live, writes);
            OpenFile::new_through(
                OpenFileInit {
                    kind: FileKind::of_type(id.kind),
                    status: open_status(flags),
                    real: Some(fd),
                    path: Some(view_path),
                    mount: mount.id,
                    id,
                    object: None,
                },
                Some(through),
            )
        }
    };
    if classic {
        return super::slots::install_opened(ctx, file, flags & O_CLOEXEC != 0);
    }
    fd::install(ctx, file, 0, flags & O_CLOEXEC != 0)
}

/// The view's read-only checks of an open that writes or creates, in the kernel's order before
/// the guest's own refusal; answers the flags the open then takes (a create that only reads opens
/// an existing name without `O_CREAT | O_EXCL`).
fn read_only_checks(ctx: &ThreadContext, t: &Target, flags: u32, follow: bool) -> SysResult<u32> {
    let writes = open_writes(flags);
    // An open for `ioctl` only takes no write access to the mount, but a read-only superblock
    // still refuses it the file.
    let sb_refuses = ioctl_only(flags) && t.mount.sb_read_only();
    if !sb_refuses && (!(writes || creates(flags)) || !t.mount.read_only()) {
        return Ok(flags);
    }
    let found = path::stat_target(ctx, t, follow && flags & O_EXCL == 0);
    match found {
        Err(e) if e == Errno::ENOENT => {
            if creates(flags) && flags & O_TMPFILE != O_TMPFILE {
                // A missing parent answers its own error, looked up from where the target's own
                // lookup starts.
                let (dir, rel) = t.real(Errno::EROFS)?;
                if let Some(i) = rel.iter().rposition(|&b| b == b'/') {
                    path::stat_below(ctx, dir, &rel[..i], true)?;
                }
                return Err(Errno::EROFS);
            }
            Err(e)
        }
        Err(e) => Err(e),
        Ok(s) => {
            if flags & O_TMPFILE == O_TMPFILE {
                return Err(Errno::EROFS);
            }
            if flags & (O_CREAT | O_EXCL) == O_CREAT | O_EXCL {
                return Err(Errno::EEXIST);
            }
            match s.kind() {
                S_IFLNK => Err(Errno::ELOOP),
                // Every way in to a directory here answers `EISDIR`: a write, mode 3, or a
                // create that only reads.
                S_IFDIR => Err(Errno::EISDIR),
                S_IFIFO | S_IFSOCK | super::types::S_IFCHR | super::types::S_IFBLK => {
                    Ok(flags & !(O_CREAT | O_EXCL))
                }
                _ if writes || sb_refuses => Err(Errno::EROFS),
                _ => Ok(flags & !(O_CREAT | O_EXCL)),
            }
        }
    }
}

fn open_target(
    ctx: &ThreadContext,
    t: &Target,
    flags: u32,
    gflags: u32,
    mode: u32,
    follow: bool,
) -> SysResult<Opened> {
    if let Some(tree) = t.tree() {
        // A create: an existing node with `O_EXCL` answers `EEXIST`; a missing one in `/proc`
        // the lookup's error, in another tree `EROFS`.
        if flags & O_CREAT != 0 {
            match super::trees::lookup(ctx, tree, &path::tree_path(&t.rel)) {
                Ok(_) if flags & O_EXCL != 0 => return Err(Errno::EEXIST),
                Ok(_) => {}
                Err(e) if tree == super::trees::Tree::Proc => return Err(e),
                Err(_) => return Err(Errno::EROFS),
            }
        }
        // A path that goes on past a link, a followed link, or a magic link to an object a path
        // opens, goes to the walk.
        match super::trees::lookup(ctx, tree, &path::tree_path(&t.rel)) {
            Err(e) if e == Errno::ELOOP => return Err(Errno::ELOOP),
            Ok(super::trees::Node::Link(_)) if follow => return Err(Errno::ELOOP),
            Ok(super::trees::Node::Magic(Some(p))) if follow && p.starts_with(b"/") => {
                return Err(Errno::ELOOP);
            }
            _ => {}
        }
        return Ok(Opened::Tree(t.clone()));
    }
    let flags = read_only_checks(ctx, t, flags, follow)?;
    let gflags = if flags & O_CREAT == 0 {
        gflags & !(O_CREAT | O_EXCL)
    } else {
        gflags
    };
    let (fd, id) = match path::open_target(ctx, t, gflags, mode) {
        // No reader yet: a blocking write-only open of a FIFO waits for one.
        Err(e)
            if e == Errno::ENXIO
                && flags & O_NONBLOCK == 0
                && flags & O_ACCMODE == O_WRONLY
                && path::stat_target(ctx, t, follow).is_ok_and(|s| s.kind() == S_IFIFO) =>
        {
            super::fifo::wait_for_reader(ctx, || path::open_target(ctx, t, gflags, mode))?
        }
        answer => answer?,
    };
    if id.kind == S_IFIFO {
        opened_fifo(ctx, &fd, &id, flags)?;
    }
    Ok(Opened::Real(
        t.path.as_slice().into(),
        Arc::clone(&t.mount),
        fd,
        id,
    ))
}

/// A FIFO opened: a writer counted, or a blocking reader waiting for its writer.
fn opened_fifo(ctx: &ThreadContext, fd: &HostFd, id: &FileId, flags: u32) -> SysResult<()> {
    match flags & O_ACCMODE {
        O_WRONLY | super::types::O_RDWR => ctx.kernel.fs.fifos.opened_for_write(id),
        _ if flags & O_NONBLOCK == 0 && flags & O_PATH == 0 => {
            super::fifo::wait_for_writer(ctx, fd.raw(), id)?;
        }
        _ => {}
    }
    Ok(())
}

/// The open of a path's plain place on a real mount of a directory, with no target built. Gives
/// the open to the target's path (none) where the view's read-only rules apply (a write,
/// truncate, unnamed file or create on a read-only mount; an open for `ioctl` only on a
/// read-only superblock) and where a FIFO has no reader yet (`ENXIO`).
fn open_plain(
    ctx: &ThreadContext,
    p: &Plain<'_>,
    flags: u32,
    gflags: u32,
    mode: u32,
) -> Option<SysResult<Opened>> {
    // The flags first: most opens neither write nor create, and ask no mount.
    if (open_writes(flags) || creates(flags)) && p.mount.read_only() {
        return None;
    }
    if ioctl_only(flags) && p.mount.sb_read_only() {
        return None;
    }
    let gflags = if flags & O_CREAT == 0 {
        gflags & !(O_CREAT | O_EXCL)
    } else {
        gflags
    };
    let (fd, id) = match path::open_below(ctx, p.dir, p.rel, gflags, mode) {
        Err(e) if e == Errno::ENXIO => return None,
        answer => match answer {
            Ok(opened) => opened,
            Err(e) => return Some(Err(e)),
        },
    };
    if id.kind == S_IFIFO
        && let Err(e) = opened_fifo(ctx, &fd, &id, flags)
    {
        return Some(Err(e));
    }
    Some(Ok(Opened::Real(
        p.path.into(),
        Arc::clone(&p.mount),
        fd,
        id,
    )))
}

fn resolve_open(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path: &[u8],
    follow: bool,
    flags: u32,
    gflags: u32,
    mode: u32,
) -> SysResult<Opened> {
    resolve_plain(
        ctx,
        dirfd,
        path,
        follow,
        Some(|ctx: &ThreadContext, p: &Plain<'_>| open_plain(ctx, p, flags, gflags, mode)),
        |ctx, t| open_target(ctx, t, flags, gflags, mode, follow),
    )
}

/// `openat2` with resolve bits: the sentry walks by hand from the walk's floor (the directory
/// under a scope, else the process root), then the final open takes the view scope. `ELOOP`
/// there answers `EAGAIN` (a name became a link), but a last-name link under `O_NOFOLLOW` answers
/// `ELOOP`.
#[allow(clippy::too_many_arguments)]
fn scoped_open(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path: &[u8],
    follow: bool,
    flags: u32,
    gflags: u32,
    mode: u32,
    resolve: u64,
) -> SysResult<Opened> {
    let scoped = resolve & (RESOLVE_BENEATH | RESOLVE_IN_ROOT) != 0;
    let how = (follow, flags, gflags, mode, resolve);
    if path.starts_with(b"/") && !scoped {
        // No base: the thread's copy of its state is lent, not cloned.
        let (ctx, state) = super::fs_state_lent(ctx);
        return scoped_in(ctx, &state, None, path, how);
    }
    let state = fs_state(ctx);
    let base = path::base(ctx, &state, dirfd)?;
    scoped_in(ctx, &state, Some(&base), path, how)
}

/// The scoped open from its base (none for an absolute path under no scope); `how` holds
/// whether the last name is followed, the open's flags, the guest's flags, the mode and the
/// resolve bits.
fn scoped_in(
    ctx: &ThreadContext,
    state: &super::FsState,
    base: Option<&path::Base>,
    path: &[u8],
    how: (bool, u32, u32, u32, u64),
) -> SysResult<Opened> {
    let (follow, flags, gflags, mode, resolve) = how;
    let scope = Scope {
        resolve,
        moves: ctx.kernel.fs.moves(),
        mounts: state.view.generation(),
    };
    let scoped = resolve & (RESOLVE_BENEATH | RESOLVE_IN_ROOT) != 0;
    let root = path::floor(state);
    let start: &[u8] = base.map_or(root, |b| &b.path);
    let floor = if scoped { start } else { root };
    let anchor: path::Anchor =
        base.and_then(|b| b.anchor.as_ref().map(|(fd, m)| (fd, *m, &*b.path)));
    let walked = walk_scoped_at(ctx, &state.view, floor, start, path, follow, scope, anchor)?;
    let t = target_of(&state.view, &walked.path, anchor)?;
    if trailing_slash(path) && walked.exists && !path::lstat_target(ctx, &t)?.is_dir() {
        return Err(Errno::ENOTDIR);
    }
    match open_target(ctx, &t, flags, gflags, mode, follow) {
        Err(e) if e == Errno::ELOOP => {
            let last_link =
                flags & O_NOFOLLOW != 0 && path::lstat_target(ctx, &t).is_ok_and(|s| s.is_link());
            Err(if last_link {
                Errno::ELOOP
            } else {
                Errno::EAGAIN
            })
        }
        answer => answer,
    }
}

#[cfg(test)]
#[path = "open.test.rs"]
mod tests;
