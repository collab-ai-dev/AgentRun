//! `fcntl`, `flock` and the file calls of an open descriptor: `fsync`, `fdatasync`, `ftruncate`,
//! `fallocate`, `readahead`, `fadvise64` and `sync_file_range`.
//!
//! An `O_PATH` descriptor takes only `F_DUPFD`, `F_DUPFD_CLOEXEC`, `F_GETFD`, `F_SETFD` and
//! `F_GETFL`; every other command answers `EBADF`. `F_SETFL` changes `O_APPEND`, `O_NONBLOCK`,
//! `O_DIRECT`, `O_ASYNC` and `O_NOATIME`: `O_NONBLOCK` stays the sentry's (the real descriptor is
//! always non-blocking), the others reach the real descriptor, whose guest checks answer. A sentry
//! file makes the kernel's two checks itself.

use std::sync::{Arc, Weak};

use crate::context::ThreadContext;
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{
    FileRef, O_ACCMODE, O_APPEND, O_ASYNC, O_DIRECT, O_NOATIME, O_NONBLOCK, lookup, positioned,
    sentry_of,
};
use crate::io::locks::{
    FileLockEnd, LockKey, LockTable, OFD_OWNER, OFFSET_MAX, Range, Refused, Request, file_owner,
};
use crate::io::rw::fsize_allowed;
use crate::io::sig::raise_thread;
use crate::io::user::{land, read};
use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, SysResult};
use crate::signals::SIGXFSZ;
use crate::sys::{CallTable, nr};
use crate::task::cred::CAP_FOWNER;
use crate::task::rlimit::RLIM_INFINITY;
use crate::wait::{Deadline, WaitEnd, Watch};

pub const F_DUPFD: u32 = 0;
pub const F_GETFD: u32 = 1;
pub const F_SETFD: u32 = 2;
pub const F_GETFL: u32 = 3;
pub const F_SETFL: u32 = 4;
pub const F_GETLK: u32 = 5;
pub const F_SETLK: u32 = 6;
pub const F_SETLKW: u32 = 7;
pub const F_SETOWN: u32 = 8;
pub const F_GETOWN: u32 = 9;
pub const F_SETSIG: u32 = 10;
pub const F_GETSIG: u32 = 11;
pub const F_SETOWN_EX: u32 = 15;
pub const F_GETOWN_EX: u32 = 16;
pub const F_OFD_GETLK: u32 = 36;
pub const F_OFD_SETLK: u32 = 37;
pub const F_OFD_SETLKW: u32 = 38;
pub const F_DUPFD_CLOEXEC: u32 = 1030;
pub const F_SETPIPE_SZ: u32 = 1031;
pub const F_GETPIPE_SZ: u32 = 1032;
pub const F_ADD_SEALS: u32 = 1033;
pub const F_GET_SEALS: u32 = 1034;
pub const FD_CLOEXEC: u64 = 1;

pub const F_RDLCK: i16 = 0;
pub const F_WRLCK: i16 = 1;
pub const F_UNLCK: i16 = 2;

pub const LOCK_SH: u32 = 1;
pub const LOCK_EX: u32 = 2;
pub const LOCK_NB: u32 = 4;
pub const LOCK_UN: u32 = 8;
pub const LOCK_MAND: u32 = 32;

/// The status flags `F_SETFL` changes.
pub const SETFL_MASK: u32 = O_APPEND | O_NONBLOCK | O_DIRECT | O_ASYNC | O_NOATIME;
/// The status flags the real descriptor keeps: `O_NONBLOCK` and `O_ASYNC` stay the sentry's.
const GUEST_KEPT: u32 = O_APPEND | O_DIRECT | O_NOATIME;
/// A blocking `flock` retries every 10 ms.
pub const FLOCK_RETRY_NS: u64 = 10_000_000;

/// Registers `fcntl`, `flock` and the file calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::FCNTL, sys_fcntl);
    table.handle(nr::FLOCK, sys_flock);
    table.handle(nr::FSYNC, sys_fsync);
    table.handle(nr::FDATASYNC, sys_fdatasync);
    table.handle(nr::FTRUNCATE, sys_ftruncate);
    table.handle(nr::FALLOCATE, sys_fallocate);
    table.handle(nr::READAHEAD, sys_readahead);
    table.handle(nr::FADVISE64, sys_fadvise64);
    table.handle(nr::SYNC_FILE_RANGE, sys_sync_file_range);
}

/// The `O_ASYNC` owner and signal of an open file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owner {
    /// 0 none, else the kind (`F_OWNER_TID` 0, `F_OWNER_PID` 1, `F_OWNER_PGRP` 2) and the ID.
    pub kind: i32,
    pub id: i32,
    pub signal: u32,
    /// The setter's effective and real uid, which a delivery checks.
    pub euid: u32,
    pub ruid: u32,
}

/// The owners of the open files that have one, by the open file's address.
#[derive(Debug)]
pub struct Owners {
    map: Lock<FastMap<usize, (Weak<OpenFile>, Owner)>>,
}

impl Default for Owners {
    fn default() -> Owners {
        Owners {
            map: Lock::with_class(fast_map(), "io::fcntl owners"),
        }
    }
}

impl Owners {
    /// The owner of a file, none by default.
    #[track_caller]
    pub fn get(&self, file: &FileRef) -> Owner {
        let key = Arc::as_ptr(file) as usize;
        self.map
            .lock()
            .get(&key)
            .filter(|(w, _)| w.strong_count() > 0 && std::ptr::eq(w.as_ptr(), Arc::as_ptr(file)))
            .map(|(_, o)| *o)
            .unwrap_or_default()
    }

    /// The owner of an open file by its address (the watcher's dispatch holds the file).
    #[track_caller]
    pub fn get_by_addr(&self, file: &OpenFile) -> Owner {
        let key = std::ptr::from_ref(file) as usize;
        self.map
            .lock()
            .get(&key)
            .filter(|(w, _)| w.strong_count() > 0 && std::ptr::eq(w.as_ptr(), file))
            .map(|(_, o)| *o)
            .unwrap_or_default()
    }

    #[track_caller]
    fn set(&self, file: &FileRef, owner: Owner) {
        let key = Arc::as_ptr(file) as usize;
        let mut map = self.map.lock();
        map.retain(|_, (w, _)| w.strong_count() > 0);
        map.insert(key, (Arc::downgrade(file), owner));
    }
}

/// Whether an owner exists in the caller's namespace: a thread, a process or a group.
fn owner_exists(ctx: &ThreadContext, kind: i32, id: i32) -> bool {
    let Some(global) = ctx.process.pidns().global_id(id) else {
        return false;
    };
    let table = ctx.kernel.table.lock();
    match kind {
        0 => table.thread(global).is_some(),
        1 => table.process(global).is_some(),
        _ => table.processes().any(|p| p.state.lock().pgid == global),
    }
}

/// `F_GETOWN`: a group shows negative; an owner that is gone or that the caller's namespace does
/// not show reads 0.
pub fn get_owner(ctx: &ThreadContext, file: &FileRef) -> i64 {
    let o = ctx.kernel.io.owners.get(file);
    let Some(local) = (o.id != 0)
        .then(|| ctx.process.pidns().local_id(o.id))
        .flatten()
    else {
        return 0;
    };
    if !owner_exists(ctx, o.kind, local) {
        return 0;
    }
    match o.kind {
        2 => -i64::from(local),
        _ => i64::from(local),
    }
}

/// `F_SETOWN` (and `FIOSETOWN`, `SIOCSPGRP`): a negative ID names a group; `INT_MIN` `EINVAL`;
/// an owner the caller's namespace does not hold `ESRCH`.
pub fn set_owner(ctx: &ThreadContext, file: &FileRef, id: i32) -> SysResult<()> {
    if id == i32::MIN {
        return Err(Errno::EINVAL);
    }
    let (kind, id) = if id < 0 { (2, -id) } else { (1, id) };
    if id != 0 && !owner_exists(ctx, kind, id) {
        return Err(Errno::ESRCH);
    }
    set_owner_of(ctx, file, kind, id);
    Ok(())
}

/// Records an owner of the caller's namespace by its table ID, with the setter's uids.
fn set_owner_of(ctx: &ThreadContext, file: &FileRef, kind: i32, id: i32) {
    let id = if id == 0 {
        0
    } else {
        ctx.process.pidns().global_id(id).unwrap_or(0)
    };
    let signal = ctx.kernel.io.owners.get(file).signal;
    let creds = ctx.creds();
    ctx.kernel.io.owners.set(
        file,
        Owner {
            kind,
            id,
            signal,
            euid: creds.euid,
            ruid: creds.ruid,
        },
    );
}

fn sys_fcntl(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, cmd, arg) = (ctx.arg_i32(0), ctx.arg_u32(1), ctx.arg(2));
    let file = lookup(ctx, fd)?;
    if file.is_path() && !matches!(cmd, F_DUPFD | F_DUPFD_CLOEXEC | F_GETFD | F_SETFD | F_GETFL) {
        return Err(Errno::EBADF);
    }
    match cmd {
        F_DUPFD | F_DUPFD_CLOEXEC => {
            // An `int` compared as unsigned: a negative one, or one at or above the soft
            // `RLIMIT_NOFILE` (never above `fs.nr_open`), answers `EINVAL`.
            let min = arg as u32;
            let limit = ctx
                .process
                .nofile_limit()
                .min(crate::fs::fd::NR_OPEN_MAX as u64);
            if u64::from(min) >= limit {
                return Err(Errno::EINVAL);
            }
            let n = crate::fs::fd::install(ctx, file, min as i32, cmd == F_DUPFD_CLOEXEC)?;
            Ok(n as u64)
        }
        F_GETFD => Ok(u64::from(crate::fs::fd::table_ref(ctx).cloexec(fd)?)),
        F_SETFD => {
            crate::fs::fd::table_ref(ctx).set_cloexec(fd, arg & FD_CLOEXEC != 0)?;
            Ok(0)
        }
        F_GETFL => Ok(u64::from(getfl(ctx, &file))),
        F_SETFL => setfl(ctx, fd, &file, arg as u32),
        F_GETOWN => Ok(get_owner(ctx, &file) as u64),
        F_SETOWN => set_owner(ctx, &file, arg as i32).map(|()| 0),
        F_GETOWN_EX => {
            let o = ctx.kernel.io.owners.get(&file);
            let local = ctx.process.pidns().local_id(o.id).unwrap_or(0);
            let mut b = [0u8; 8];
            b[..4].copy_from_slice(&o.kind.to_ne_bytes());
            b[4..].copy_from_slice(&local.to_ne_bytes());
            land(ctx, arg, &b)?;
            Ok(0)
        }
        F_SETOWN_EX => {
            let mut b = [0u8; 8];
            read(ctx, arg, &mut b)?;
            let kind = i32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
            let id = i32::from_ne_bytes([b[4], b[5], b[6], b[7]]);
            if !(0..=2).contains(&kind) {
                return Err(Errno::EINVAL);
            }
            if id != 0 && !owner_exists(ctx, kind, id) {
                return Err(Errno::ESRCH);
            }
            set_owner_of(ctx, &file, kind, id);
            Ok(0)
        }
        F_GETSIG => Ok(u64::from(ctx.kernel.io.owners.get(&file).signal)),
        F_SETSIG => {
            if arg > 64 {
                return Err(Errno::EINVAL);
            }
            let mut o = ctx.kernel.io.owners.get(&file);
            o.signal = arg as u32;
            ctx.kernel.io.owners.set(&file, o);
            Ok(0)
        }
        F_GETLK | F_SETLK | F_SETLKW | F_OFD_GETLK | F_OFD_SETLK | F_OFD_SETLKW => {
            record_lock(ctx, fd, &file, cmd, arg)
        }
        F_SETPIPE_SZ | F_GETPIPE_SZ => match file.raw() {
            Some(raw) => ctx.kernel.host().io_fcntl(raw, cmd, arg).map(|v| v as u64),
            None => Err(Errno::EBADF),
        },
        F_GET_SEALS => match file.raw() {
            Some(raw) => ctx.kernel.host().io_fcntl(raw, cmd, 0).map(|v| v as u64),
            None => Err(Errno::EINVAL),
        },
        F_ADD_SEALS => {
            if !file.writable() {
                return Err(Errno::EPERM);
            }
            match file.raw() {
                Some(raw) => ctx.kernel.host().io_fcntl(raw, cmd, arg).map(|v| v as u64),
                None => Err(Errno::EINVAL),
            }
        }
        _ => Err(Errno::EINVAL),
    }
}

/// `F_GETFL`: the file's status. A description shared with a process outside the sentry answers
/// the flags the real descriptor keeps as the guest has them now, since that process may have
/// changed them; the file's own copy stays as it is, and a failed look answers it.
fn getfl(ctx: &ThreadContext, file: &FileRef) -> u32 {
    let status = file.getfl();
    if !file.shared_out() {
        return status;
    }
    let Some(raw) = file.raw() else {
        return status;
    };
    match ctx.kernel.host().io_fcntl(raw, F_GETFL, 0) {
        Ok(real) => (status & !GUEST_KEPT) | (real as u32 & GUEST_KEPT),
        Err(_) => status,
    }
}

/// `F_SETFL`: the real descriptor's flags first, then the arm of `O_ASYNC`, then the file's
/// flags last, so a failed change leaves the file as it was: a failed arm puts the real
/// descriptor's flags back. The real descriptor is asked only when the flags it keeps change,
/// unless a process outside the sentry shares the description: the file's copy may then be stale,
/// and the request always goes.
fn setfl(ctx: &mut ThreadContext, fd: i32, file: &FileRef, flags: u32) -> SysResult<u64> {
    let old = file.status();
    let new = (old & !SETFL_MASK) | (flags & SETFL_MASK);
    match file.raw() {
        Some(raw) => {
            let guest = new & GUEST_KEPT;
            if guest != old & GUEST_KEPT || file.shared_out() {
                ctx.kernel
                    .host()
                    .io_fcntl(raw, F_SETFL, u64::from(guest | O_NONBLOCK))?;
            }
        }
        None => {
            if new & O_DIRECT != 0 {
                return Err(Errno::EINVAL);
            }
            if new & O_NOATIME != 0 && old & O_NOATIME == 0 && !ctx.creds().has(CAP_FOWNER) {
                return Err(Errno::EPERM);
            }
        }
    }
    if (new ^ old) & O_ASYNC != 0
        && let Err(e) = crate::io::asyncio::arm(ctx, fd, file, new & O_ASYNC != 0)
    {
        if let Some(raw) = file.raw() {
            let guest = old & GUEST_KEPT;
            let _ = ctx
                .kernel
                .host()
                .io_fcntl(raw, F_SETFL, u64::from(guest | O_NONBLOCK));
        }
        return Err(e);
    }
    file.set_status(new);
    Ok(0)
}

/// The region of a `struct flock`: base by `whence` (0; the position; the size, 0 for a pseudo
/// file), else `EINVAL`; a start past `OFFSET_MAX` from the base `EOVERFLOW`; a negative start
/// `EINVAL`; a positive length ends at `start + len - 1` (overflow `EOVERFLOW`), a negative one
/// covers `[start + len, start - 1]` (underflow `EINVAL`), 0 runs to `OFFSET_MAX`.
fn region(
    ctx: &mut ThreadContext,
    file: &FileRef,
    whence: i16,
    start: i64,
    len: i64,
) -> SysResult<(u64, u64)> {
    let base: i64 = match whence {
        0 => 0,
        1 => match (file.raw(), sentry_of(file)) {
            // A file with no position (a pipe, a socket) is at 0, as the kernel's `f_pos`.
            (Some(raw), _) => match ctx.kernel.host().io_lseek(raw, 0, 1) {
                Ok(pos) => pos as i64,
                Err(e) if e == Errno::ESPIPE => 0,
                Err(e) => return Err(e),
            },
            (None, Some(o)) => o.seek(0, 1).unwrap_or(0) as i64,
            (None, None) => 0,
        },
        2 => match file.raw() {
            Some(raw) => ctx.kernel.host().io_size(raw)? as i64,
            None => 0,
        },
        _ => return Err(Errno::EINVAL),
    };
    let first = base.checked_add(start).ok_or(Errno::EOVERFLOW)?;
    if first < 0 {
        return Err(Errno::EINVAL);
    }
    let (a, b) = match len {
        0 => (first, i64::MAX),
        l if l > 0 => (first, first.checked_add(l - 1).ok_or(Errno::EOVERFLOW)?),
        l => {
            let from = first
                .checked_add(l)
                .filter(|f| *f >= 0)
                .ok_or(Errno::EINVAL)?;
            (from, first - 1)
        }
    };
    Ok((a as u64, b as u64))
}

/// Writes the conflict `F_GETLK` found, or `F_UNLCK`, back into the caller's `struct flock`, as
/// an answer that lands at the thread's return: the call just read the same bytes, so only a
/// page that cannot be written fails, and that failure answers `EFAULT` at the return as well.
fn write_conflict(
    ctx: &mut ThreadContext,
    arg: u64,
    mut b: [u8; 32],
    found: Option<Range>,
) -> SysResult<u64> {
    match found {
        None => b[0..2].copy_from_slice(&F_UNLCK.to_ne_bytes()),
        Some(r) => {
            let kind = if r.write { F_WRLCK } else { F_RDLCK };
            b[0..2].copy_from_slice(&kind.to_ne_bytes());
            b[2..4].copy_from_slice(&0i16.to_ne_bytes());
            b[8..16].copy_from_slice(&(r.start as i64).to_ne_bytes());
            let len = if r.end >= OFFSET_MAX {
                0
            } else {
                (r.end - r.start + 1) as i64
            };
            b[16..24].copy_from_slice(&len.to_ne_bytes());
            let pid = if r.owner == 0 {
                // A holder outside the sentry, whose guest process means nothing here.
                0
            } else if r.owner & OFD_OWNER != 0 {
                -1
            } else {
                ctx.process.pidns().local_id(r.pid).unwrap_or(0)
            };
            b[24..28].copy_from_slice(&pid.to_ne_bytes());
        }
    }
    land(ctx, arg, &b)?;
    Ok(0)
}

/// Record locks: the 32-byte `struct flock` is read first, its region and type checked as the
/// kernel checks them; the lock table makes tenant processes exclude each other. A POSIX lock's
/// owner is the descriptor table, an OFD lock's the open file (its last drop ends it).
fn record_lock(
    ctx: &mut ThreadContext,
    fd: i32,
    file: &FileRef,
    cmd: u32,
    arg: u64,
) -> SysResult<u64> {
    let mut b = [0u8; 32];
    read(ctx, arg, &mut b)?;
    let kind = i16::from_ne_bytes([b[0], b[1]]);
    let whence = i16::from_ne_bytes([b[2], b[3]]);
    let start = i64::from_ne_bytes(b[8..16].try_into().unwrap_or([0; 8]));
    let len = i64::from_ne_bytes(b[16..24].try_into().unwrap_or([0; 8]));
    let pid = i32::from_ne_bytes([b[24], b[25], b[26], b[27]]);
    let (first, last) = region(ctx, file, whence, start, len)?;
    if !matches!(kind, F_RDLCK | F_WRLCK | F_UNLCK) {
        return Err(Errno::EINVAL);
    }
    let ofd = matches!(cmd, F_OFD_GETLK | F_OFD_SETLK | F_OFD_SETLKW);
    let table_owner = crate::fs::fd::table_ref(ctx).owner();
    let owner = if ofd { file_owner(file) } else { table_owner };
    let key = LockKey::of(file);
    let locks = Arc::clone(&ctx.kernel.io.locks);
    if matches!(cmd, F_GETLK | F_OFD_GETLK) {
        if (cmd == F_GETLK && kind == F_UNLCK) || (cmd == F_OFD_GETLK && pid != 0) {
            return Err(Errno::EINVAL);
        }
        let write = kind == F_WRLCK;
        let found = locks
            .test(&key, owner, first, last, write)
            .or_else(|| locks.outside(&**ctx.kernel.host(), file.raw(), first, last, write));
        return write_conflict(ctx, arg, b, found);
    }
    if ofd && pid != 0 {
        return Err(Errno::EINVAL);
    }
    let allowed = match kind {
        F_RDLCK => file.readable(),
        F_WRLCK => file.writable(),
        _ => true,
    };
    if !allowed || file.status() & O_ACCMODE == 3 {
        return Err(Errno::EBADF);
    }
    let req = Request {
        key: key.clone(),
        owner,
        start: first,
        end: last,
        write: match kind {
            F_RDLCK => Some(false),
            F_WRLCK => Some(true),
            _ => None,
        },
        pid: ctx.process.id(),
        real: file.raw(),
    };
    if req.write.is_some() {
        if ofd {
            let host = ctx.kernel.host();
            file.lock_end
                .get_or_init(|| FileLockEnd::new(&locks, host, owner))
                .add(&key);
        } else {
            file.posix_locked
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }
    let blocking = matches!(cmd, F_SETLKW | F_OFD_SETLKW);
    take_lock(ctx, &locks, &req, blocking, !ofd)?;
    // A POSIX lock whose descriptor another thread closed meanwhile is undone.
    if !ofd
        && req.write.is_some()
        && !crate::fs::fd::table_ref(ctx)
            .get(fd)
            .is_some_and(|f| Arc::ptr_eq(&f, file))
    {
        let undo = Request { write: None, ..req };
        let _ = locks.set(&**ctx.kernel.host(), &undo);
        return Err(Errno::EBADF);
    }
    Ok(0)
}

/// Takes a lock of the table: busy answers `EAGAIN`, or with `blocking` sleeps until a wake of
/// the file (a POSIX request first walks the wait graph: `EDEADLK`); a range a holder outside the
/// sentry holds is asked again every [`FLOCK_RETRY_NS`], since no sentry owner wakes it; an
/// interrupt answers `ERESTARTSYS`.
fn take_lock(
    ctx: &ThreadContext,
    locks: &Arc<LockTable>,
    req: &Request,
    blocking: bool,
    posix: bool,
) -> SysResult<()> {
    let host = Arc::clone(ctx.kernel.host());
    loop {
        let blocker = match locks.set(&*host, req) {
            Ok(()) => return Ok(()),
            Err(Refused::Errno(e)) => return Err(e),
            Err(Refused::Busy(_) | Refused::Outside) if !blocking => return Err(Errno::EAGAIN),
            Err(Refused::Outside) => {
                retry_pause(ctx, &host)?;
                continue;
            }
            Err(Refused::Busy(owner)) => owner,
        };
        if posix {
            locks.wait_for(req.owner, blocker)?;
        }
        // Each look registers the waiter under the shard's lock when it finds a conflict, so a
        // change after the look wakes the sleep that follows it.
        let got = ctx.thread.block_until(&host, None, Watch::Park, |_| {
            match locks.set_or_wait(&*host, req, Some(&ctx.thread)) {
                Ok(()) => Some(Ok(())),
                Err(Refused::Busy(_)) => None,
                Err(refused) => Some(Err(refused)),
            }
        });
        locks.remove_waiter(&req.key, &ctx.thread);
        if posix {
            locks.done_waiting(req.owner);
        }
        match got {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(Refused::Errno(e))) => return Err(e),
            // The sentry's owners left the range and the guest's holder has it: ask again.
            Ok(Err(Refused::Outside)) => retry_pause(ctx, &host)?,
            Ok(Err(Refused::Busy(_))) => {}
            Err(WaitEnd::Interrupted) => return Err(Errno::ERESTARTSYS),
            Err(WaitEnd::Timeout) => return Err(Errno::EAGAIN),
            Err(WaitEnd::Error(e)) => return Err(e),
        }
    }
}

/// The pause of a request that asks again: [`FLOCK_RETRY_NS`], or `ERESTARTSYS` where a signal
/// ends it. Any other end of the pause asks again, as a blocking lock of the kernel ends only
/// with the lock or a signal.
fn retry_pause(ctx: &ThreadContext, host: &Arc<dyn crate::platform::Host>) -> SysResult<()> {
    let deadline = Deadline {
        at_ns: crate::platform::monotonic_ns(&**host) + FLOCK_RETRY_NS,
        slack: false,
    };
    match ctx
        .thread
        .block_until(host, Some(deadline), Watch::Park, |_| None::<()>)
    {
        Err(WaitEnd::Interrupted) => Err(Errno::ERESTARTSYS),
        _ => Ok(()),
    }
}

/// The release of a descriptor table's POSIX locks on a file whose number went.
pub fn release_posix(kernel: &Kernel, owner: u64, file: &OpenFile) {
    // While no lock was ever set, no key is built.
    if !kernel.io.locks.made() {
        return;
    }
    kernel
        .io
        .locks
        .release_on(&**kernel.host(), &LockKey::of(file), owner);
}

/// `flock` of a sentry tree file: a lock of the whole file, owned by the open file.
fn sentry_flock(ctx: &mut ThreadContext, file: &FileRef, op: u32) -> SysResult<u64> {
    let locks = Arc::clone(&ctx.kernel.io.locks);
    let owner = file_owner(file);
    let key = LockKey::flock_of(file);
    let write = match op & !LOCK_NB {
        LOCK_SH => Some(false),
        LOCK_EX => Some(true),
        _ => None,
    };
    if write.is_some() {
        let host = ctx.kernel.host();
        file.lock_end
            .get_or_init(|| FileLockEnd::new(&locks, host, owner))
            .add(&key);
    }
    let req = Request {
        key,
        owner,
        start: 0,
        end: OFFSET_MAX,
        write,
        pid: 0,
        // A file of the sentry's own trees: the guest kernel knows no descriptor of it.
        real: None,
    };
    match take_lock(ctx, &locks, &req, op & LOCK_NB == 0, false) {
        Err(e) if e == Errno::EAGAIN => Err(Errno::EWOULDBLOCK),
        other => other.map(|()| 0),
    }
}

fn sys_flock(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, op) = (ctx.arg_i32(0), ctx.arg_u32(1));
    if op & LOCK_MAND != 0 {
        return Ok(0);
    }
    let base = op & !LOCK_NB;
    if !matches!(base, LOCK_SH | LOCK_EX | LOCK_UN) {
        return Err(Errno::EINVAL);
    }
    let file = lookup(ctx, fd)?;
    if file.is_path() || file.status() & O_ACCMODE == 3 {
        return Err(Errno::EBADF);
    }
    let Some(raw) = file.raw() else {
        return sentry_flock(ctx, &file, op);
    };
    let host = Arc::clone(ctx.kernel.host());
    loop {
        match host.io_flock(raw, base | LOCK_NB) {
            Err(e) if e == Errno::EAGAIN && op & LOCK_NB == 0 => {
                retry_pause(ctx, &host)?;
            }
            Err(e) if e == Errno::EAGAIN => return Err(Errno::EWOULDBLOCK),
            other => return other.map(|()| 0),
        }
    }
}

/// `fsync` and `fdatasync`: the guest's on a real descriptor; a sentry file answers 0 where the
/// kernel's file has an `fsync`, else `EINVAL`.
fn sync(ctx: &mut ThreadContext, data_only: bool) -> SysResult<u64> {
    let fd = ctx.arg_i32(0);
    let file = lookup(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    if let Some(raw) = file.raw() {
        ctx.kernel.host().io_fsync(raw, data_only)?;
        return Ok(0);
    }
    match sentry_of(&file) {
        Some(o) => o.fsync().map(|()| 0),
        None => Err(Errno::EINVAL),
    }
}

fn sys_fsync(ctx: &mut ThreadContext) -> SysResult<u64> {
    sync(ctx, false)
}

fn sys_fdatasync(ctx: &mut ThreadContext) -> SysResult<u64> {
    sync(ctx, true)
}

/// A regular file or a memfd with a real descriptor.
fn regular_raw(file: &OpenFile) -> Option<i32> {
    match file.kind {
        FileKind::Regular | FileKind::MemFd => file.raw(),
        _ => None,
    }
}

fn sys_ftruncate(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, len) = (ctx.arg_i32(0), ctx.arg(1) as i64);
    if len < 0 {
        return Err(Errno::EINVAL);
    }
    let file = lookup(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    let (Some(raw), true) = (regular_raw(&file), file.writable()) else {
        return Err(Errno::EINVAL);
    };
    let limit = ctx.process.fsize_limit();
    if limit != RLIM_INFINITY && len as u64 > limit {
        raise_thread(ctx, SIGXFSZ);
        return Err(Errno::EFBIG);
    }
    ctx.kernel.host().io_ftruncate(raw, len)?;
    Ok(0)
}

fn sys_fallocate(ctx: &mut ThreadContext) -> SysResult<u64> {
    const KEEP_SIZE: u32 = 1;
    const PUNCH_HOLE: u32 = 2;
    const ZERO_RANGE: u32 = 0x10;
    let (fd, mode, offset, len) = (
        ctx.arg_i32(0),
        ctx.arg_u32(1),
        ctx.arg(2) as i64,
        ctx.arg(3) as i64,
    );
    let file = lookup(ctx, fd)?;
    if offset < 0 || len <= 0 {
        return Err(Errno::EINVAL);
    }
    if mode & !(KEEP_SIZE | PUNCH_HOLE | ZERO_RANGE) != 0
        || (mode & PUNCH_HOLE != 0 && mode & ZERO_RANGE != 0)
        || (mode & PUNCH_HOLE != 0 && mode & KEEP_SIZE == 0)
    {
        return Err(Errno::EOPNOTSUPP);
    }
    if !file.writable() {
        return Err(Errno::EBADF);
    }
    match file.kind {
        FileKind::Pipe | FileKind::Fifo => return Err(Errno::ESPIPE),
        FileKind::Directory => return Err(Errno::EISDIR),
        _ => {}
    }
    let Some(raw) = regular_raw(&file) else {
        return Err(Errno::ENODEV);
    };
    let end = offset.checked_add(len).ok_or(Errno::EFBIG)?;
    if mode & KEEP_SIZE == 0 {
        let allowed = fsize_allowed(ctx, &file, Some(offset as u64), len as u64)?;
        if allowed < len as u64 {
            raise_thread(ctx, SIGXFSZ);
            return Err(Errno::EFBIG);
        }
    }
    let _ = end;
    ctx.kernel.host().io_fallocate(raw, mode, offset, len)?;
    Ok(0)
}

fn sys_readahead(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, offset, count) = (ctx.arg_i32(0), ctx.arg(1) as i64, ctx.arg(2) as i64);
    let file = lookup(ctx, fd)?;
    if !file.readable() {
        return Err(Errno::EBADF);
    }
    let Some(raw) = regular_raw(&file) else {
        return Err(Errno::EINVAL);
    };
    // As `POSIX_FADV_WILLNEED`.
    ctx.kernel.host().io_fadvise(raw, offset, count, 3)?;
    Ok(0)
}

fn sys_fadvise64(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, offset, len, advice) = (
        ctx.arg_i32(0),
        ctx.arg(1) as i64,
        ctx.arg(2) as i64,
        ctx.arg_u32(3),
    );
    let file = lookup(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    match file.raw() {
        Some(raw) => {
            ctx.kernel.host().io_fadvise(raw, offset, len, advice)?;
            Ok(0)
        }
        None if len < 0 || advice > 5 => Err(Errno::EINVAL),
        None => Ok(0),
    }
}

fn sys_sync_file_range(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (fd, offset, nbytes, flags) = (
        ctx.arg_i32(0),
        ctx.arg(1) as i64,
        ctx.arg(2) as i64,
        ctx.arg_u32(3),
    );
    let file = lookup(ctx, fd)?;
    if file.is_path() {
        return Err(Errno::EBADF);
    }
    if let Some(raw) = file.raw() {
        ctx.kernel
            .host()
            .io_sync_file_range(raw, offset, nbytes, flags)?;
        return Ok(0);
    }
    let end = offset.checked_add(nbytes);
    if flags & !7 != 0 || offset < 0 || end.is_none_or(|e| e < 0 || (nbytes != 0 && e < offset)) {
        return Err(Errno::EINVAL);
    }
    if !positioned(&file) {
        return Err(Errno::ESPIPE);
    }
    Ok(0)
}

#[cfg(test)]
#[path = "fcntl.test.rs"]
mod tests;
