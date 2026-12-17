//! The filesystem context (shared by `CLONE_FS`): the working directory, the root, the umask and
//! the view; and its calls `chdir`, `fchdir`, `getcwd`, `umask`, `chroot`.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use super::fd::{self, FileKind};
use super::fs_state;
use super::path::{self, Walked, target_of};
use super::types::{O_DIRECTORY, O_PATH, X_OK};
use super::view::{View, below};
use crate::context::ThreadContext;
use crate::lock::Lock;
use crate::platform::{Errno, HostFd, SysResult};
use crate::task::cred::CAP_SYS_CHROOT;

/// Generations of every filesystem context: no two states of any two contexts share one.
static GENERATION: AtomicU64 = AtomicU64::new(1);

/// What a filesystem context holds, copied whole at each change.
#[derive(Clone, Debug)]
pub struct FsState {
    /// The working directory's view path, which holds no link.
    pub cwd: Arc<[u8]>,
    /// Its real descriptor; none when the path did not open (or lies in a sentry tree).
    pub cwd_fd: Option<HostFd>,
    /// The view mount its open went through, 0 for none.
    pub cwd_mount: u64,
    /// The root a `chroot` set, as a view path; none for `/`.
    pub root: Option<Arc<[u8]>>,
    pub view: Arc<View>,
    /// The detached places the working directory or the root lie in, which they pin.
    pub pins: Vec<Arc<super::view::Pin>>,
}

/// A filesystem context: shared by `CLONE_FS`.
pub struct FsContext {
    state: Lock<Arc<FsState>>,
    generation: AtomicU64,
    umask: AtomicU32,
}

impl fmt::Debug for FsContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FsContext")
            .field("generation", &self.generation())
            .field("umask", &self.umask())
            .finish_non_exhaustive()
    }
}

impl FsContext {
    pub fn new(cwd: Vec<u8>, cwd_fd: Option<HostFd>, umask: u32, view: Arc<View>) -> FsContext {
        FsContext {
            state: Lock::new(Arc::new(FsState {
                cwd: cwd.into(),
                cwd_fd,
                cwd_mount: 0,
                root: None,
                view,
                pins: Vec::new(),
            })),
            generation: AtomicU64::new(GENERATION.fetch_add(1, Ordering::Relaxed)),
            umask: AtomicU32::new(umask & 0o777),
        }
    }

    /// The umask, read only by an open whose mode has bits.
    pub fn umask(&self) -> u32 {
        self.umask.load(Ordering::Relaxed)
    }

    /// Sets the umask; answers the old one.
    pub fn swap_umask(&self, mask: u32) -> u32 {
        self.umask.swap(mask & 0o777, Ordering::Relaxed)
    }

    /// The working directory's view path.
    #[track_caller]
    pub fn cwd(&self) -> Vec<u8> {
        self.state.lock().cwd.to_vec()
    }

    /// The current state.
    #[track_caller]
    pub fn state(&self) -> Arc<FsState> {
        Arc::clone(&self.state.lock())
    }

    /// The generation of the current state.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Changes the state: a copy is changed and put in place, and the old state is dropped with
    /// the lock released.
    #[track_caller]
    pub fn update(&self, change: impl FnOnce(&mut FsState)) {
        let old = {
            let mut g = self.state.lock();
            let mut next = g.as_ref().clone();
            change(&mut next);
            let old = std::mem::replace(&mut *g, Arc::new(next));
            self.generation.store(
                GENERATION.fetch_add(1, Ordering::Relaxed),
                Ordering::Release,
            );
            old
        };
        drop(old);
    }

    /// A copy, for a clone without `CLONE_FS` or an `unshare(CLONE_FS)`.
    pub fn copy(&self) -> FsContext {
        FsContext {
            state: Lock::new(self.state()),
            generation: AtomicU64::new(GENERATION.fetch_add(1, Ordering::Relaxed)),
            umask: AtomicU32::new(self.umask()),
        }
    }
}

/// A directory opened as a working directory or a root.
#[derive(Clone, Debug)]
pub struct OpenedDir {
    pub path: Arc<[u8]>,
    pub fd: Option<HostFd>,
    pub mount: u64,
}

/// Walks `path` from `dirfd` following every link, so the answered path holds none; the target
/// must be a directory (`ENOTDIR`) the worn identity may search (`EACCES`).
pub fn open_dir_at(ctx: &mut ThreadContext, dirfd: i32, path: &[u8]) -> SysResult<OpenedDir> {
    let state = fs_state(ctx);
    let start = if path.starts_with(b"/") {
        None
    } else {
        Some(path::base(ctx, &state, dirfd)?)
    };
    let floor = path::floor(&state);
    let start_path: &[u8] = start.as_ref().map_or(floor, |b| &b.path);
    // The base's own descriptor answers for the names below it, so a working directory deeper
    // than one path could hold still reaches its next name.
    let anchor = start
        .as_ref()
        .and_then(|b| b.anchor.as_ref().map(|(fd, m)| (fd, *m, &*b.path)));
    let Walked {
        path: walked,
        exists,
    } = path::walk_at(ctx, &state.view, floor, start_path, path, true, anchor)?;
    if !exists {
        return Err(Errno::ENOENT);
    }
    let t = target_of(&state.view, &walked, anchor)?;
    if t.tree().is_some() {
        let s = path::stat_target(ctx, &t, true)?;
        if !s.is_dir() {
            return Err(Errno::ENOTDIR);
        }
        return Ok(OpenedDir {
            path: walked.into(),
            fd: None,
            mount: t.mount.id,
        });
    }
    let host = &**ctx.kernel.host();
    let fd = match (t.at_mount_root(), t.mount.root()) {
        (true, Some(root)) => {
            if !host.fstat(root.raw())?.is_dir() {
                return Err(Errno::ENOTDIR);
            }
            root.clone()
        }
        _ => path::open_target(ctx, &t, O_PATH | O_DIRECTORY, 0)?.0,
    };
    host.access_at(fd.raw(), b"", X_OK, 0)?;
    Ok(OpenedDir {
        path: walked.into(),
        fd: Some(fd),
        mount: t.mount.id,
    })
}

/// Walks a working directory's path from the root.
pub fn open_dir_path(ctx: &mut ThreadContext, path: &[u8]) -> SysResult<OpenedDir> {
    open_dir_at(ctx, super::types::AT_FDCWD, path)
}

fn set_cwd(ctx: &mut ThreadContext, dir: OpenedDir) {
    set_cwd_pinned(ctx, dir, None);
}

/// Sets the working directory; a directory in a detached place brings the place's pin. The pins
/// that neither the working directory nor the root lie in any more go.
fn set_cwd_pinned(ctx: &mut ThreadContext, dir: OpenedDir, pin: Option<Arc<super::view::Pin>>) {
    let context = ctx.thread.fs.context.get();
    context.update(|s| {
        s.cwd = dir.path;
        s.cwd_fd = dir.fd;
        s.cwd_mount = dir.mount;
        s.pins.extend(pin);
        let (cwd, root) = (Arc::clone(&s.cwd), s.root.clone());
        s.pins.retain(|p| {
            let holds = |path: &[u8]| {
                path.strip_prefix(p.place())
                    .is_some_and(|rest| rest.is_empty() || rest[0] == b'/')
            };
            holds(&cwd) || root.as_deref().is_some_and(holds)
        });
    });
}

/// `chdir(path)`: always walks, so the stored path holds no link.
pub fn sys_chdir(ctx: &mut ThreadContext) -> SysResult<u64> {
    let p = path::read_nonempty(ctx, ctx.arg(0))?;
    let dir = open_dir_at(ctx, super::types::AT_FDCWD, &p)?;
    set_cwd(ctx, dir);
    Ok(0)
}

/// `fchdir(fd)`: a descriptor without a path, or not a directory, `ENOTDIR`; the search right
/// `EACCES`.
pub fn sys_fchdir(ctx: &mut ThreadContext) -> SysResult<u64> {
    let file = fd::file(ctx, ctx.arg_i32(0))?;
    if !matches!(file.kind, FileKind::Directory | FileKind::PseudoDir) {
        return Err(Errno::ENOTDIR);
    }
    let path = file.view_path().ok_or(Errno::ENOTDIR)?;
    let view = Arc::clone(&ctx.thread.fs.context.get().state().view);
    let followed = super::path::followed(&view, Arc::clone(&path));
    if let Some(real) = &file.real {
        ctx.kernel.host().access_at(real.raw(), b"", X_OK, 0)?;
    }
    // A tree attached since is no detached place any more: nothing to pin.
    let pin = file
        .detached
        .get()
        .filter(|_| Arc::ptr_eq(&followed, &path))
        .map(|(_, pin)| Arc::clone(pin));
    let path = followed;
    set_cwd_pinned(
        ctx,
        OpenedDir {
            path,
            fd: file.real.clone(),
            mount: file.mount,
        },
        pin,
    );
    Ok(0)
}

/// The path `getcwd` shows: below the root, else `(unreachable)` and the view path.
pub fn shown_cwd(cwd: &[u8], root: Option<&[u8]>) -> Vec<u8> {
    if let Some(place) = super::view::place_of(cwd) {
        let mut v = b"(unreachable)/".to_vec();
        v.extend_from_slice(cwd[place.len()..].strip_prefix(b"/").unwrap_or_default());
        return v;
    }
    match root {
        None => cwd.to_vec(),
        Some(root) => match below(root, cwd) {
            Some(rest) => {
                let mut v = Vec::with_capacity(rest.len() + 1);
                v.push(b'/');
                v.extend_from_slice(rest);
                v
            }
            None => {
                let mut v = b"(unreachable)".to_vec();
                v.extend_from_slice(cwd);
                v
            }
        },
    }
}

/// `getcwd(buf, size)`: after any removed directory, a working directory with no links answers
/// `ENOENT`; a path that with its NUL passes 4,096 bytes `ENAMETOOLONG`; a buffer too small
/// `ERANGE`. Answers the length with the NUL.
pub fn sys_getcwd(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (buf, size) = (ctx.arg(0), ctx.arg(1));
    let state = fs_state(ctx);
    let removed = ctx.kernel.fs.removed_dirs.load(Ordering::Acquire);
    if removed != ctx.fs.removed_seen {
        if let Some(fd) = &state.cwd_fd
            && ctx.kernel.host().fstat(fd.raw())?.nlink == 0
        {
            return Err(Errno::ENOENT);
        }
        ctx.fs.removed_seen = removed;
    }
    let mut shown = shown_cwd(&state.cwd, state.root.as_deref());
    shown.push(0);
    if shown.len() > 4096 {
        return Err(Errno::ENAMETOOLONG);
    }
    if size < shown.len() as u64 {
        return Err(Errno::ERANGE);
    }
    crate::io::user::land(ctx, buf, &shown)?;
    Ok(shown.len() as u64)
}

/// `umask(mask)`: `& 0o777`; answers the old mask.
pub fn sys_umask(ctx: &mut ThreadContext) -> SysResult<u64> {
    let mask = ctx.arg_u32(0);
    Ok(u64::from(ctx.thread.fs.context.get().swap_umask(mask)))
}

/// `chroot(path)`: a searchable directory (`ENOTDIR`, `EACCES`), then `CAP_SYS_CHROOT`
/// (`EPERM`). A root of `/` clears the root.
pub fn sys_chroot(ctx: &mut ThreadContext) -> SysResult<u64> {
    let p = path::read_nonempty(ctx, ctx.arg(0))?;
    let dir = open_dir_at(ctx, super::types::AT_FDCWD, &p)?;
    if !ctx.creds().has_own(CAP_SYS_CHROOT) {
        return Err(Errno::EPERM);
    }
    let root: Option<Arc<[u8]>> = if &*dir.path == b"/" {
        None
    } else {
        Some(dir.path)
    };
    let context = ctx.thread.fs.context.get();
    context.update(|s| s.root = root);
    Ok(0)
}

#[cfg(test)]
#[path = "cwd.test.rs"]
mod tests;
