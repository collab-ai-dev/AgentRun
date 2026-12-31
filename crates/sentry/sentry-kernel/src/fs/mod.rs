//! Files: descriptors and their tables ([`fd`]), mount namespaces as views ([`view`]), the view's
//! mounts ([`mounts`]), path walks ([`path`]), opens ([`open`]), the metadata calls ([`meta`]),
//! the name changes ([`names`]), the filesystem context ([`cwd`]), names that are not UTF-8
//! ([`utf8`]), the sentry trees' hook ([`trees`]) and the holders of a path ([`holders`]).
//!
//! **Owner: step S5 (files and the view).** It plugs in at [`register`] (`open`, `openat`,
//! `openat2`, `creat`, `close`, `close_range`, `dup*`, the stat family, `access*`, `readlink*`,
//! `getdents*`, `truncate`, the name changes, the mode, owner and time calls, `statfs`,
//! `chdir`, `fchdir`, `getcwd`, `umask`, `chroot`), [`SpaceFs`] and [`HostFs`] (its parts of the
//! space and the host: path lookups of a space; descriptor life, paths and attributes), the
//! spawn's hooks [`ThreadPart::for_spawn`] (step 6), [`prepare_paths`] and [`resolve_cwd`] (step
//! 10), the run loop's [`drop_held`] and [`drop_cache`], the hooks of other subsystems
//! ([`ThreadPart::for_clone`], [`exec_files`], [`end_thread_files`], [`fd::install`],
//! [`fd::file`], [`KernelPart::set_lock_release`], [`KernelPart::set_trees`]), and its parts of the
//! state objects (`kernel.fs`: the first view, the move counters, the removed-directories count;
//! `thread.fs`: the sharing slots of the descriptor table and the filesystem context; `ctx.fs`:
//! the descriptor cache, the held numbers and the thread's copy of its filesystem context).
//!
//! **The rule of every path.** No lookup of the guest kernel follows a link of the view, and no
//! lookup crosses from one guest mount into another: each guest lookup starts at a view mount's
//! root (or an anchor below it) under the view scope. The sentry resolves every link itself, and
//! the view mount of the resolved file decides every check of the view.

pub mod acl;
pub mod cwd;
pub mod fd;
mod fdcalls;
pub mod fifo;
pub mod fsapi;
pub mod handle;
pub mod holders;
pub mod meta;
pub mod mount;
pub mod mounts;
pub mod names;
pub mod open;
pub mod path;
pub mod slots;
pub mod trees;
pub mod types;
pub mod utf8;
pub mod view;
pub mod xattr;

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

pub use cwd::{FsContext, FsState};
pub use fd::{Attached, AttachedKind, FdTable, FileKind, FileObject, OpenFile, OpenFileInit};
pub use types::{FileId, LauncherBind, Stat, StatFs};
pub use view::View;

use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::lock::{Lock, Slot};
use crate::platform::{Errno, Host, NumberHold, SysResult};
use crate::spawn::SpawnRequest;
use crate::sys::{CallTable, nr};

/// Registers the file calls.
pub(crate) fn register(table: &mut CallTable) {
    // Descriptors.
    table.handle(nr::CLOSE, fdcalls::sys_close);
    table.handle(nr::DUP, fdcalls::sys_dup);
    table.handle(nr::DUP2, fdcalls::sys_dup2);
    table.handle(nr::DUP3, fdcalls::sys_dup3);
    table.handle(nr::CLOSE_RANGE, fdcalls::sys_close_range);
    // Opens.
    table.handle(nr::OPEN, open::sys_open);
    table.handle(nr::OPENAT, open::sys_openat);
    table.handle(nr::OPENAT2, open::sys_openat2);
    table.handle(nr::CREAT, open::sys_creat);
    // Metadata.
    table.handle(nr::STAT, meta::sys_stat);
    table.handle(nr::LSTAT, meta::sys_lstat);
    table.handle(nr::FSTAT, meta::sys_fstat);
    table.handle(nr::NEWFSTATAT, meta::sys_newfstatat);
    table.handle(nr::STATX, meta::sys_statx);
    table.handle(nr::ACCESS, meta::sys_access);
    table.handle(nr::FACCESSAT, meta::sys_faccessat);
    table.handle(nr::FACCESSAT2, meta::sys_faccessat2);
    table.handle(nr::READLINK, meta::sys_readlink);
    table.handle(nr::READLINKAT, meta::sys_readlinkat);
    table.handle(nr::CHMOD, meta::sys_chmod);
    table.handle(nr::FCHMOD, meta::sys_fchmod);
    table.handle(nr::FCHMODAT, meta::sys_fchmodat);
    table.handle(nr::FCHMODAT2, meta::sys_fchmodat2);
    table.handle(nr::CHOWN, meta::sys_chown);
    table.handle(nr::LCHOWN, meta::sys_lchown);
    table.handle(nr::FCHOWN, meta::sys_fchown);
    table.handle(nr::FCHOWNAT, meta::sys_fchownat);
    table.handle(nr::UTIME, meta::sys_utime);
    table.handle(nr::UTIMES, meta::sys_utimes);
    table.handle(nr::FUTIMESAT, meta::sys_futimesat);
    table.handle(nr::UTIMENSAT, meta::sys_utimensat);
    table.handle(nr::TRUNCATE, meta::sys_truncate);
    table.handle(nr::STATFS, meta::sys_statfs);
    table.handle(nr::FSTATFS, meta::sys_fstatfs);
    table.handle(nr::GETDENTS64, meta::sys_getdents64);
    table.handle(nr::GETDENTS, meta::sys_getdents);
    // Name changes.
    table.handle(nr::MKDIR, names::sys_mkdir);
    table.handle(nr::MKDIRAT, names::sys_mkdirat);
    table.handle(nr::MKNOD, names::sys_mknod);
    table.handle(nr::MKNODAT, names::sys_mknodat);
    table.handle(nr::UNLINK, names::sys_unlink);
    table.handle(nr::RMDIR, names::sys_rmdir);
    table.handle(nr::UNLINKAT, names::sys_unlinkat);
    table.handle(nr::RENAME, names::sys_rename);
    table.handle(nr::RENAMEAT, names::sys_renameat);
    table.handle(nr::RENAMEAT2, names::sys_renameat2);
    table.handle(nr::LINK, names::sys_link);
    table.handle(nr::LINKAT, names::sys_linkat);
    table.handle(nr::SYMLINK, names::sys_symlink);
    table.handle(nr::SYMLINKAT, names::sys_symlinkat);
    // The filesystem context.
    table.handle(nr::CHDIR, cwd::sys_chdir);
    table.handle(nr::FCHDIR, cwd::sys_fchdir);
    table.handle(nr::GETCWD, cwd::sys_getcwd);
    table.handle(nr::UMASK, cwd::sys_umask);
    table.handle(nr::CHROOT, cwd::sys_chroot);
    // Mounts.
    mount::register(table);
    fsapi::register(table);
    // Extended attributes, handles and syncs.
    xattr::register(table);
    handle::register(table);
}

/// The files part of the space: path lookups with no descriptor, each "not offered" (`None`) by
/// default, when the caller does the work through the host.
pub trait SpaceFs {
    /// `PATH_STATX`: the stat of `path` below directory `dir` under `resolve`, following the last
    /// name when `follow`.
    fn path_stat(
        &self,
        _dir: i32,
        _path: &[u8],
        _resolve: u64,
        _follow: bool,
    ) -> Option<SysResult<Stat>> {
        None
    }

    /// `PATH_ACCESS`: the access check of `path` with the worn identity (`AT_EACCESS`); answers
    /// the file's type bits.
    fn path_access(
        &self,
        _dir: i32,
        _path: &[u8],
        _mode: u32,
        _resolve: u64,
    ) -> Option<SysResult<u32>> {
        None
    }

    /// `PATH_ACCESS` that answers a denial rather than failing with it: the file's type bits and
    /// the errno that refuses `mode`, if any.
    fn path_access_kind(
        &self,
        _dir: i32,
        _path: &[u8],
        _mode: u32,
        _resolve: u64,
    ) -> Option<SysResult<(u32, Option<Errno>)>> {
        None
    }

    /// `PATH_READLINK`: the link's text into `buf`.
    fn path_readlink(
        &self,
        _dir: i32,
        _path: &[u8],
        _resolve: u64,
        _buf: &mut [u8],
    ) -> Option<SysResult<usize>> {
        None
    }

    /// `PATH_LISTXATTR`: the names of the extended attributes of `path` into `buf` (an empty
    /// buffer asks the length), following the last name when `follow`.
    fn path_listxattr(
        &self,
        _dir: i32,
        _path: &[u8],
        _resolve: u64,
        _follow: bool,
        _buf: &mut [u8],
    ) -> Option<SysResult<usize>> {
        None
    }
}

/// The files part of the host: descriptor life, paths, attributes and the start's binds. Every
/// path request names a directory descriptor and a path below it, with the resolve flags of the
/// lookup; the default of each answers `ENOSYS`.
pub trait HostFs {
    /// Puts the placeholder on number `fd` in one step (`dup3(placeholder, fd, O_CLOEXEC)`); a
    /// failure stops the sentry.
    fn retire(&self, _fd: i32) {}

    /// The answer of the calling thread's last close of `fd`, once.
    fn close_answer(&self, _fd: i32) -> SysResult<()> {
        Ok(())
    }

    /// The explicit flush: a copy of the descriptor made and closed; `EIO` when no copy is made.
    fn flush(&self, _fd: i32) -> SysResult<()> {
        Ok(())
    }

    /// Whether the file's filesystem flushes at each close (NFS, FUSE, or a type it cannot read);
    /// `dev` is the file's device where its open already knew it, so no stat is made for it.
    fn flushes_at_close(&self, _fd: i32, _dev: Option<u64>) -> bool {
        false
    }

    /// Whether the filesystem of real descriptor `fd` may serve the switcher's file answers
    /// (ext4, tmpfs, XFS, Btrfs, NFS, an overlay, a FUSE file that seeks); asked once a file.
    /// `dev` is the file's device where its open already knew it.
    fn runs_direct(&self, _fd: i32, _dev: Option<u64>) -> bool {
        false
    }

    /// `fcntl(fd, F_DUPFD_CLOEXEC, min)`, for the room of the real table.
    fn dup_min(&self, _fd: i32, _min: i32) -> SysResult<i32> {
        Err(Errno::ENOSYS)
    }

    /// The binds the launcher gave at the start, read once by the first view.
    fn launcher_binds(&self) -> Vec<LauncherBind> {
        Vec::new()
    }

    /// The broker's copy of the guest mount of `source` (a directory), with `ro` and `noexec` set
    /// as asked, on a fresh scratch name (the trash emptied first); answers the copy's root
    /// descriptor and the token its release names. `ENODEV`: no copy, the view alone holds the
    /// flags.
    fn mount_copy(&self, _source: i32, _ro: bool, _noexec: bool) -> SysResult<MadeMount> {
        Err(Errno::ENODEV)
    }

    /// The last view mount that showed the guest mount or scratch directory `token` names
    /// dropped: its scratch name goes to the trash. Makes no request: the trash is emptied later.
    fn mount_release(&self, _token: u64) {}

    /// Empties the trash in the sentry's own identity: a mounted scratch name is unmounted lazily
    /// by the broker and removed, a directory removed with its tree.
    fn empty_trash(&self) {}

    /// Sets and clears read-only (`0x1`) and noexec (`0x8`) on the guest mount whose root `root`
    /// names, through the broker; the guest kernel's answer comes as it is (`EBUSY`, `EPERM` for
    /// a floor attribute). `ENODEV`: no guest mount of the sentry's own, the view alone changes.
    fn mount_change(&self, _root: i32, _set: u32, _clear: u32) -> SysResult<()> {
        Err(Errno::ENODEV)
    }

    /// A tenant `tmpfs`: a scratch directory made as the sentry, then the broker's mount on it
    /// with `attrs` (the time mode, read-only `0x1`, noexec `0x8`) and the options (comma
    /// separated, already checked). Answers the mount's root and its token. `ENODEV`: a sentry
    /// with no mount namespace of its own.
    fn mount_tmpfs(&self, _attrs: u32, _options: &[u8]) -> SysResult<MadeMount> {
        Err(Errno::ENODEV)
    }

    /// Reconfigures the tenant `tmpfs` of `token` with the options (and `ro` or `rw` when named),
    /// through the broker.
    fn tmpfs_reconfigure(&self, _token: u64, _options: &[u8]) -> SysResult<()> {
        Err(Errno::ENODEV)
    }

    /// A tenant `ramfs`: a scratch directory made in the worn identity with `mode`, given to
    /// `owner` in the sentry's own identity when that differs from the worn one. Answers an
    /// `O_PATH` descriptor of the directory and its token. `ENODEV`: no scratch tmpfs.
    fn mount_ramfs(&self, _mode: u32, _owner: Option<(u32, u32)>) -> SysResult<MadeMount> {
        Err(Errno::ENODEV)
    }

    /// Opens `path` below `dir` and asks its type and inode alone.
    fn open_at(
        &self,
        _dir: i32,
        _path: &[u8],
        _flags: u32,
        _mode: u32,
        _resolve: u64,
    ) -> SysResult<(i32, FileId)> {
        Err(Errno::ENOSYS)
    }

    /// Opens the object `fd` names again through the sentry's own `/proc/self/fd/<fd>`, with
    /// `flags`, in the worn identity: a new open file with its own offset and status.
    fn reopen(&self, fd: i32, flags: u32) -> SysResult<(i32, FileId)> {
        self.open_at(
            types::AT_FDCWD,
            format!("/proc/self/fd/{fd}").as_bytes(),
            flags,
            0,
            0,
        )
    }

    /// The stat of `path` below `dir`; an empty path stats `dir` itself.
    fn stat_at(&self, _dir: i32, _path: &[u8], _resolve: u64, _follow: bool) -> SysResult<Stat> {
        Err(Errno::ENOSYS)
    }

    /// `fstat`.
    fn fstat(&self, fd: i32) -> SysResult<Stat> {
        self.stat_at(fd, b"", 0, false)
    }

    /// The text of the link at `path` below `dir`; an empty path reads the link `dir` names.
    fn readlink_at(
        &self,
        _dir: i32,
        _path: &[u8],
        _resolve: u64,
        _buf: &mut [u8],
    ) -> SysResult<usize> {
        Err(Errno::ENOSYS)
    }

    /// `faccessat2` with `AT_EACCESS` in the worn identity; an empty path checks `dir` itself.
    fn access_at(&self, _dir: i32, _path: &[u8], _mode: u32, _resolve: u64) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    fn mkdir_at(&self, _dir: i32, _name: &[u8], _mode: u32) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    fn mknod_at(&self, _dir: i32, _name: &[u8], _mode: u32, _dev: u64) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    fn unlink_at(&self, _dir: i32, _name: &[u8], _flags: u32) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    fn symlink_at(&self, _target: &[u8], _dir: i32, _name: &[u8]) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// A hard link of the file `fd` names (`linkat(fd, "", dir, name, AT_EMPTY_PATH)`).
    fn link_at(&self, _fd: i32, _dir: i32, _name: &[u8]) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    fn rename_at(
        &self,
        _old_dir: i32,
        _old: &[u8],
        _new_dir: i32,
        _new: &[u8],
        _flags: u32,
    ) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// `fchmodat(fd, "", mode, AT_EMPTY_PATH)`.
    fn chmod_fd(&self, _fd: i32, _mode: u32) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// The mode of a descriptor open for more than its path: `fchmod`, with no lookup of an empty
    /// path; default: [`HostFs::chmod_fd`].
    fn chmod_open(&self, fd: i32, mode: u32) -> SysResult<()> {
        self.chmod_fd(fd, mode)
    }

    /// `fchownat(fd, "", uid, gid, AT_EMPTY_PATH)`; `u32::MAX` keeps an ID.
    fn chown_fd(&self, _fd: i32, _uid: u32, _gid: u32) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// `utimensat(fd, "", times, AT_EMPTY_PATH)`; `None` is now for both.
    fn utimens_fd(&self, _fd: i32, _times: Option<[(i64, i64); 2]>) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// Truncates the file `fd` names through its own `/proc/self/fd/<fd>` path.
    fn truncate_fd(&self, _fd: i32, _len: i64) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    fn fstatfs(&self, _fd: i32) -> SysResult<StatFs> {
        Err(Errno::ENOSYS)
    }

    /// `getdents64` into `buf`.
    fn getdents64(&self, _fd: i32, _buf: &mut [u8]) -> SysResult<usize> {
        Err(Errno::ENOSYS)
    }

    /// The value of the extended attribute `name` of the file `fd` names, into `buf`; an empty
    /// buffer asks the value's length. `opath`: `fd` is an `O_PATH` descriptor, reached through
    /// its own `/proc/self/fd` link.
    fn xattr_get(&self, _fd: i32, _opath: bool, _name: &[u8], _buf: &mut [u8]) -> SysResult<usize> {
        Err(Errno::ENOSYS)
    }

    /// Sets the extended attribute `name` of the file `fd` names (`XATTR_CREATE`,
    /// `XATTR_REPLACE` in `flags`).
    fn xattr_set(
        &self,
        _fd: i32,
        _opath: bool,
        _name: &[u8],
        _value: &[u8],
        _flags: u32,
    ) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// The names of the extended attributes of the file `fd` names, into `buf`; an empty buffer
    /// asks the list's length.
    fn xattr_list(&self, _fd: i32, _opath: bool, _buf: &mut [u8]) -> SysResult<usize> {
        Err(Errno::ENOSYS)
    }

    /// Removes the extended attribute `name` of the file `fd` names.
    fn xattr_remove(&self, _fd: i32, _opath: bool, _name: &[u8]) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// `syncfs` of the filesystem of `fd`.
    fn syncfs(&self, _fd: i32) -> SysResult<()> {
        Err(Errno::ENOSYS)
    }

    /// The guest's `name_to_handle_at(fd, "", AT_EMPTY_PATH)` with room for `room` bytes of
    /// handle (`fid`: `AT_HANDLE_FID`).
    fn name_to_handle(&self, _fd: i32, _room: u32, _fid: bool) -> SysResult<handle::FileHandle> {
        Err(Errno::ENOSYS)
    }
}

/// A guest mount (or scratch directory) the host made for the view: its root's descriptor and
/// the token its release names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MadeMount {
    pub root: i32,
    pub token: u64,
}

/// The default umask of a spawned process.
pub const DEFAULT_UMASK: u32 = 0o022;

/// What releases a table's POSIX locks on a file whose number went: the owner and the file.
pub type LockRelease = Box<dyn Fn(&Kernel, u64, &OpenFile) + Send + Sync>;

/// A counter alone on its cache lines.
#[derive(Debug, Default)]
#[repr(align(128))]
pub struct Padded(pub AtomicU64);

/// The move counters: 16, cache-padded.
pub const MOVE_COUNTERS: usize = 16;

/// The sentry-wide part, `kernel.fs`.
pub struct KernelPart {
    /// The first view: the mount namespace the launcher's mounts change.
    pub first_view: Arc<View>,
    /// Raised by each successful rename, mount, unmount, pivot and move, one counter a thread by
    /// ID: a scoped walk's `..` answers `EAGAIN` once their sum moved.
    pub moves: [Padded; MOVE_COUNTERS],
    /// Raised by each removed directory: `getcwd` stats its directory only after it moved.
    pub removed_dirs: AtomicU64,
    /// The release of POSIX locks, set by the record-lock code.
    pub lock_release: OnceLock<LockRelease>,
    /// The sentry trees, set by the pseudo files.
    pub trees: OnceLock<Arc<dyn trees::Trees>>,
    /// The view copies processes made that live.
    pub views_live: Arc<std::sync::atomic::AtomicUsize>,
    /// Held across a remount's change of the guest mount and of the view, so two remounts at once
    /// leave the two alike; no hot path takes it.
    pub remount_lock: Lock<()>,
    /// The write opens of FIFOs, which a blocking read-only open waits for.
    pub fifos: fifo::Fifos,
}

impl fmt::Debug for KernelPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KernelPart")
            .field("first_view", &self.first_view)
            .finish_non_exhaustive()
    }
}

impl KernelPart {
    /// The first view, from the launcher's binds and the sentry trees.
    pub fn new(host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        Ok(KernelPart {
            first_view: Arc::new(mounts::first_view(host)?),
            moves: std::array::from_fn(|_| Padded::default()),
            removed_dirs: AtomicU64::new(0),
            lock_release: OnceLock::new(),
            trees: OnceLock::new(),
            views_live: Arc::default(),
            remount_lock: Lock::with_class((), "remount"),
            fifos: fifo::Fifos::default(),
        })
    }

    /// Sets the release of POSIX locks, once.
    pub fn set_lock_release(&self, release: LockRelease) {
        let _ = self.lock_release.set(release);
    }

    /// Sets the sentry trees, once.
    pub fn set_trees(&self, trees: Arc<dyn trees::Trees>) {
        let _ = self.trees.set(trees);
    }

    /// The sum of the move counters.
    pub fn moves(&self) -> u64 {
        self.moves
            .iter()
            .map(|c| c.0.load(Ordering::Acquire))
            .fold(0, u64::wrapping_add)
    }

    /// Raises the move counter of thread `tid`.
    pub fn moved(&self, tid: i32) {
        self.moves[(tid as usize) & (MOVE_COUNTERS - 1)]
            .0
            .fetch_add(1, Ordering::Release);
    }
}

/// The process's part, `process.fs`.
#[derive(Debug, Default)]
pub struct ProcessPart {}

/// The part under the process's state lock, `state.fs`.
#[derive(Debug, Default)]
pub struct StatePart {}

/// The thread's part, `thread.fs`: the sharing slots of the descriptor table and of the
/// filesystem context, which come before the process state in the lock order.
#[derive(Debug)]
pub struct ThreadPart {
    pub files: Slot<FdTable>,
    pub context: Slot<FsContext>,
}

impl ThreadPart {
    /// Step 6 of a spawn: a descriptor table from the attached descriptors, the working directory
    /// opened through the view with the sentry's own identity (a path that does not open leaves
    /// no descriptor), and a filesystem context with the umask asked (`022` by default), masked
    /// with `0777`.
    pub fn for_spawn(kernel: &Kernel, req: &SpawnRequest) -> SysResult<ThreadPart> {
        let files = FdTable::from_attached(req.attached.clone())?;
        let view = Arc::clone(&kernel.fs.first_view);
        let cwd: Vec<u8> = if req.cwd.is_empty() {
            b"/".to_vec()
        } else {
            req.cwd.clone()
        };
        let opened = view.open_dir(&**kernel.host(), &cwd);
        let (cwd_fd, cwd_mount) = match opened {
            Some((fd, mount)) => (Some(fd), mount),
            None => (None, 0),
        };
        let context = FsContext::new(
            cwd,
            cwd_fd,
            req.umask.unwrap_or(DEFAULT_UMASK) & 0o777,
            view,
        );
        if cwd_mount != 0 {
            context.update(|s| s.cwd_mount = cwd_mount);
        }
        Ok(ThreadPart {
            files: Slot::new(Arc::new(files)),
            context: Slot::new(Arc::new(context)),
        })
    }

    /// A clone's part: the same table with `CLONE_FILES`, else a copy sharing the open files with
    /// fresh change counts and a new lock owner; the same context with `CLONE_FS`, else a copy.
    pub fn for_clone(&self, share_files: bool, share_fs: bool) -> ThreadPart {
        let files = self.files.get();
        let files = if share_files {
            files.joined();
            files
        } else {
            Arc::new(files.copy())
        };
        let context = self.context.get();
        let context = if share_fs {
            context
        } else {
            Arc::new(context.copy())
        };
        ThreadPart {
            files: Slot::new(files),
            context: Slot::new(context),
        }
    }
}

impl Drop for ThreadPart {
    /// The thread leaves the table its slot holds.
    fn drop(&mut self) {
        self.files.get().left();
    }
}

/// The context's part, `ctx.fs`.
#[derive(Debug, Default)]
pub struct ContextPart {
    /// The descriptor cache and the thread's table.
    pub cache: fd::Cache,
    /// The holds of the numbers of the last two descriptors the thread carried.
    pub holds: [Option<NumberHold>; 2],
    next_hold: usize,
    /// The thread's filesystem context, held so a call writes no count the context's other
    /// users share.
    context: Option<Arc<FsContext>>,
    /// The thread's copy of its filesystem context and the generation it copied.
    state: Option<(u64, Arc<FsState>)>,
    /// The removed-directories count `getcwd` saw last.
    pub removed_seen: u64,
}

impl ContextPart {
    /// Holds `fd`'s number for a carried call: two slots, filled in turn; a number held already
    /// takes no slot.
    pub fn hold(&mut self, fd: &crate::platform::HostFd) {
        if self.holds.iter().flatten().any(|h| h.names(fd)) {
            return;
        }
        self.holds[self.next_hold] = Some(fd.hold());
        self.next_hold = (self.next_hold + 1) % self.holds.len();
    }
}

/// The calling thread's filesystem context, as the thread copied it at the context's current
/// generation: a change of another thread that shares the context shows at the next call.
pub fn fs_state(ctx: &mut ThreadContext) -> Arc<FsState> {
    refresh_state(ctx);
    match &ctx.fs.state {
        Some((_, state)) => Arc::clone(state),
        None => ctx.thread.fs.context.get().state(),
    }
}

/// Copies the thread's filesystem context when the copy's generation moved.
#[inline]
fn refresh_state(ctx: &mut ThreadContext) {
    let thread = &ctx.thread;
    let part = &mut ctx.fs;
    let shared = part.context.get_or_insert_with(|| thread.fs.context.get());
    let generation = shared.generation();
    if matches!(&part.state, Some((seen, _)) if *seen == generation) {
        return;
    }
    part.state = Some((generation, Arc::new(shared.state().as_ref().clone())));
}

/// The thread's filesystem state as a call reads it: its current copy borrowed from the
/// context, or (with no copy kept) the context's state read now.
#[derive(Debug)]
pub enum StateRef<'a> {
    Kept(&'a FsState),
    Read(Arc<FsState>),
}

impl std::ops::Deref for StateRef<'_> {
    type Target = FsState;

    fn deref(&self) -> &FsState {
        match self {
            StateRef::Kept(s) => s,
            StateRef::Read(s) => s,
        }
    }
}

/// The thread's copy of its filesystem state, refreshed when the generation moved, borrowed
/// with no count taken.
pub fn fs_state_ref(ctx: &mut ThreadContext) -> StateRef<'_> {
    fs_state_lent(ctx).1
}

/// [`fs_state_ref`], with the context lent beside it for the rest of the call.
pub fn fs_state_lent(ctx: &mut ThreadContext) -> (&ThreadContext, StateRef<'_>) {
    refresh_state(ctx);
    let ctx = &*ctx;
    let state = match &ctx.fs.state {
        Some((_, state)) => StateRef::Kept(state),
        None => StateRef::Read(ctx.thread.fs.context.get().state()),
    };
    (ctx, state)
}

/// The calling thread's filesystem context.
pub fn context(ctx: &mut ThreadContext) -> &Arc<FsContext> {
    let thread = &ctx.thread;
    ctx.fs
        .context
        .get_or_insert_with(|| thread.fs.context.get())
}

/// Replaces the calling thread's filesystem context (an `unshare(CLONE_FS)`, a `setns` of a
/// mount namespace): the thread's copies go, and the old reference goes back to the caller, to
/// drop with no lock held.
pub fn replace_context(ctx: &mut ThreadContext, context: Arc<FsContext>) -> Arc<FsContext> {
    ctx.fs.context = None;
    ctx.fs.state = None;
    ctx.thread.fs.context.replace(context)
}

/// Mount namespaces processes made, alive at once, at most.
pub const MAX_VIEW_COPIES: usize = 1024;

/// A view copy that counts against [`MAX_VIEW_COPIES`] while it lives.
struct CountedView {
    live: Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for CountedView {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::AcqRel);
    }
}

/// `CLONE_NEWNS`: a copy of `context` over a copy of its view, the working directory moved into
/// the copy (opened again there, through the copy's mount). `ENOSPC` while
/// [`MAX_VIEW_COPIES`] copies live.
pub fn copy_for_new_view(
    kernel: &Kernel,
    context: &FsContext,
    owner: u64,
) -> SysResult<Arc<FsContext>> {
    let live = &kernel.fs.views_live;
    if live
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < MAX_VIEW_COPIES).then_some(n + 1)
        })
        .is_err()
    {
        return Err(Errno::ENOSPC);
    }
    let counted = CountedView {
        live: Arc::clone(live),
    };
    let state = context.state();
    let (view, ids) = state
        .view
        .copy(kernel.host(), &kernel.fs.remount_lock, owner)?;
    view.hold_counted(Box::new(counted));
    let view = Arc::new(view);
    let copy = context.copy();
    let opened = view.open_dir(&**kernel.host(), &state.cwd);
    let cwd_mount = ids.get(&state.cwd_mount).copied().unwrap_or(0);
    copy.update(|s| {
        s.view = Arc::clone(&view);
        match opened {
            Some((fd, mount)) => {
                s.cwd_fd = Some(fd);
                s.cwd_mount = mount;
            }
            None => s.cwd_mount = cwd_mount,
        }
    });
    Ok(Arc::new(copy))
}

/// A `setns` of a mount namespace: a copy of `context` over `view`, whose working directory and
/// root are reset to the view's root.
pub fn context_in_view(kernel: &Kernel, context: &FsContext, view: Arc<View>) -> Arc<FsContext> {
    let copy = context.copy();
    let opened = view.open_dir(&**kernel.host(), b"/");
    copy.update(|s| {
        s.view = Arc::clone(&view);
        s.cwd = Arc::from(&b"/"[..]);
        s.root = None;
        match opened {
            Some((fd, mount)) => {
                s.cwd_fd = Some(fd);
                s.cwd_mount = mount;
            }
            None => {
                s.cwd_fd = None;
                s.cwd_mount = 0;
            }
        }
    });
    Arc::new(copy)
}

/// Step 10 of a spawn: the view's read-only and masked paths ([`mounts::prepare_paths`]).
pub fn prepare_paths(
    ctx: &mut ThreadContext,
    read_only: &[Vec<u8>],
    masked: &[Vec<u8>],
) -> SysResult<()> {
    if read_only.is_empty() && masked.is_empty() {
        return Ok(());
    }
    mounts::prepare_paths(ctx, read_only, masked)
}

/// Step 10 of a spawn: resolves a working directory that has no descriptor yet through the
/// view's own walk, following every link, so the stored path holds no link. A path that does not
/// resolve to a directory leaves the context as it is.
pub fn resolve_cwd(ctx: &mut ThreadContext) -> SysResult<()> {
    let state = fs_state(ctx);
    if state.cwd_fd.is_some() || state.view.is_empty() {
        return Ok(());
    }
    if let Ok(dir) = cwd::open_dir_path(ctx, &state.cwd.clone()) {
        let context = ctx.thread.fs.context.get();
        context.update(|s| {
            s.cwd = dir.path.clone();
            s.cwd_fd = dir.fd.clone();
            s.cwd_mount = dir.mount;
        });
    }
    Ok(())
}

/// Lets go of the descriptor numbers held for a carried call.
#[inline]
pub fn drop_held(ctx: &mut ThreadContext) {
    // Every call that follows no carried call holds nothing.
    if ctx.carry.held == [-1, -1] && ctx.fs.holds.iter().all(Option::is_none) {
        return;
    }
    ctx.carry.held = [-1, -1];
    ctx.fs.holds = [None, None];
}

/// Drops the descriptor cache, the held numbers and the context copy of a thread whose end
/// another thread made.
pub fn drop_cache(ctx: &mut ThreadContext) {
    ctx.fs.cache.clear();
    ctx.fs.holds = [None, None];
    ctx.fs.context = None;
    ctx.fs.state = None;
}

/// An exec's descriptors: a table another process shares is copied first (its slots cleared);
/// the table starts over with the pages of numbers; then every close-on-exec entry goes, each
/// ended with no lock held.
pub fn exec_files(ctx: &mut ThreadContext) {
    if fd::table_shared(ctx) {
        let old = fd::table(ctx);
        old.clear_slots(false);
        let copy = Arc::new(old.copy());
        drop(old);
        drop(fd::replace_table(ctx, copy));
    }
    let table = fd::table(ctx);
    // The new image's space has its own pages: every slot cleared, naming on, the units at 0.
    table.reset_slots();
    let ended = table.take_cloexec();
    ctx.fs.cache.clear();
    for (_, entry) in ended {
        fd::release_locks(&ctx.kernel, table.owner(), &entry.file);
        fd::end_dropped(&ctx.kernel, &ctx.process, entry.file);
    }
}

/// A thread's end: its cache and its table go before its parent is told, so a reaping parent
/// finds the child's ends of pipes and sockets closed. The table's entries end only with its last
/// sharer.
pub fn end_thread_files(ctx: &mut ThreadContext) {
    drop_cache(ctx);
    let old = ctx.thread.fs.files.replace(Arc::new(FdTable::default()));
    // The last thread whose table it was ends it, whatever other references remain (a cache, a
    // `/proc` reader, the cache of a thread ended in its place).
    if old.left() {
        fd::end_table(&ctx.kernel, &ctx.process, &old, true);
    }
}

/// The room in the real descriptor table, taken while the sentry has one thread: one open
/// descriptor duplicated to `room - 1` and closed, from 1,024 down by halves while `EINVAL` or
/// `EMFILE` answers; at 64 nothing is asked. Any other error fails the start.
pub fn take_room(host: &dyn Host, any_fd: i32) -> SysResult<u32> {
    let mut room: u32 = 1024;
    while room > 64 {
        match host.dup_min(any_fd, room as i32 - 1) {
            Ok(copy) => {
                host.close(copy);
                return Ok(room);
            }
            Err(e) if e == Errno::EINVAL || e == Errno::EMFILE => room /= 2,
            Err(e) => return Err(e),
        }
    }
    Ok(64)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
