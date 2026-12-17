//! The Linux host: the switcher device, the spare space, the sentry's executable ranges, its own
//! identity, the launcher's binds and limits, its process ID (read once, before the filter
//! refuses `getpid`), the watcher's signalfd, the maker, and the placeholder descriptor. Every
//! method answers the guest kernel's own errno.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use agentrun_aspace_sys::abi::ThreadState;
use agentrun_aspace_sys::device::{self, Device, Via};
use agentrun_sentry_kernel::exec::ExecFile;
use agentrun_sentry_kernel::fs::handle::FileHandle;
use agentrun_sentry_kernel::fs::slots::{FsAnswers, fs_answers};
use agentrun_sentry_kernel::fs::types::make_dev;
use agentrun_sentry_kernel::fs::{FileId, HostFs, LauncherBind, MadeMount, Stat, StatFs};
use agentrun_sentry_kernel::mm::HostMm;
use agentrun_sentry_kernel::platform::{
    Errno, FileIdentity, HostCore, PollEntry, Space, SysResult, TaskSleep, Usage,
};
use agentrun_sentry_kernel::signals::{AsyncEvent, HostEvents, HostSignals};
use parking_lot::Mutex;

use super::channel::Maker;
use super::pool::Pool;
use super::scratch::{OwnIdentity, Scratch};
use super::space::{LinuxSpace, Shared};
use super::sys::{self, args, call, cpath, errno, plain};

/// A plain thread's stack.
pub const THREAD_STACK: usize = 512 * 1024;
/// The watcher's signals.
pub const SIG_TIMER: i32 = 61;
pub const SIG_IO: i32 = 62;
/// NFS's and FUSE's magics: a close of their files flushes explicitly.
pub const NFS_MAGIC: i64 = 0x6969;
pub const FUSE_MAGIC: i64 = 0x6573_5546;
/// The timer slack every sentry thread inherits.
pub const DEFAULT_SLACK: u64 = 50_000;
/// `fcntl`'s `F_SETOWN_EX` and `F_SETSIG`, and the owner kind of a whole process.
const F_SETOWN_EX: u64 = 15;
const F_SETSIG: i32 = 10;
const F_OWNER_PID: i32 = 1;

/// The sentry's own identity and the tenant's one user.
#[derive(Clone, Debug, Default)]
pub struct Identity {
    /// The file identity the sentry wears for its own work.
    pub own: FileIdentity,
    /// The capabilities the sentry holds, which bound any it wears.
    pub caps: u64,
    /// The one user, where the sentry holds no capability.
    pub one_user: Option<FileIdentity>,
}

/// The Linux host.
pub struct LinuxHost {
    device: Device,
    shared: Arc<Shared>,
    placeholder: OwnedFd,
    ranges: Vec<(u64, u64)>,
    rlimits: [(u64, u64); 16],
    identity: Identity,
    pid: i32,
    binds: Mutex<Vec<LauncherBind>>,
    fpu: OnceLock<usize>,
    xfeatures: u64,
    signalfd: AtomicI32,
    /// Filesystem magics by device: a short list searched by device, read at most closes,
    /// written once a device.
    magics: RwLock<Vec<(u64, i64)>>,
    pool: Pool,
    reuse: AtomicBool,
    /// The maker: network namespaces and tenant tmpfs mounts.
    pub maker: Maker,
    /// The names the view's requests made in the scratch tmpfs, and the trash.
    scratch: Scratch,
    /// The guest's sysfs trees the sentry's `/sys` shows.
    pub sys_trees: super::sysfs::SysTrees,
}

impl std::fmt::Debug for LinuxHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinuxHost")
            .field("pid", &self.pid)
            .finish_non_exhaustive()
    }
}

thread_local! {
    static TID: Cell<i32> = const { Cell::new(0) };
    static WORN: RefCell<Option<FileIdentity>> = const { RefCell::new(None) };
    static LAST_CLOSE: Cell<(i32, i32)> = const { Cell::new((-1, 0)) };
    static USAGE_BASE: Cell<Usage> = Cell::new(Usage::default());
    /// The calling thread's scheduling clock when it took its current tenant thread: its own run
    /// time is one read of its clock less this, with no lock and no lookup by ID.
    static OWN_CLOCK_BASE: Cell<u64> = const { Cell::new(0) };
}

/// The CPU clock base of each pooled sentry thread, by host thread ID: its scheduling,
/// profiling and virtual clocks when it took its current tenant thread. A read of a sentry
/// thread's clocks counts from its base, so a reused thread gives its new tenant thread none of
/// the time of the one before.
static CLOCK_BASES: Mutex<Option<HashMap<i32, [u64; 3]>>> = Mutex::new(None);

/// The POSIX timers on a sentry thread's CPU clock, by guest timer ID: the base of the clock they
/// count on, which an absolute time of the tenant's is shifted by.
static THREAD_TIMERS: Mutex<Option<HashMap<i32, u64>>> = Mutex::new(None);

/// The voluntary and involuntary switches of each pooled sentry thread when it took its current
/// tenant thread, by host thread ID, which a tenant's `status` shows its counts past.
static SWITCH_BASES: Mutex<Option<HashMap<i32, [u64; 2]>>> = Mutex::new(None);

/// The switch base of sentry thread `tid`.
pub fn switch_base(tid: i32) -> [u64; 2] {
    SWITCH_BASES
        .lock()
        .as_ref()
        .and_then(|m| m.get(&tid).copied())
        .unwrap_or_default()
}

/// The base of the CPU clock `clock_id` (a thread's clock: negative, bit 2 set) of a sentry
/// thread: its scheduling, profiling or virtual base by the clock's kind; none for another clock.
fn thread_clock_base(clock_id: i32) -> Option<u64> {
    if clock_id >= 0 || clock_id & 4 == 0 {
        return None;
    }
    let tid = !(clock_id >> 3);
    let at = match clock_id & 3 {
        2 => 0,
        0 => 1,
        1 => 2,
        _ => return None,
    };
    let base = CLOCK_BASES
        .lock()
        .as_ref()
        .and_then(|m| m.get(&tid).copied())
        .unwrap_or_default();
    Some(base[at])
}

/// An absolute `itimerspec` value of a timer on a thread's CPU clock, moved by the clock's base.
pub fn shift_value(new: [i64; 4], base: u64) -> [i64; 4] {
    if base == 0 || (new[2] == 0 && new[3] == 0) {
        return new;
    }
    let ns = (new[2].max(0) as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(new[3].max(0) as u64)
        .saturating_add(base);
    [
        new[0],
        new[1],
        (ns / 1_000_000_000).min(i64::MAX as u64) as i64,
        (ns % 1_000_000_000) as i64,
    ]
}

/// What the start hands the host.
#[derive(Debug)]
pub struct HostParts {
    pub device: Device,
    pub spare: OwnedFd,
    pub text: Option<(u64, u64)>,
    pub ranges: Vec<(u64, u64)>,
    pub rlimits: [(u64, u64); 16],
    pub identity: Identity,
    pub pid: i32,
    pub binds: Vec<LauncherBind>,
    pub maker: Option<OwnedFd>,
    /// The sentry's mount namespace, for the maker's tmpfs and mount requests.
    pub mount_ns: Option<OwnedFd>,
    /// The guest's sysfs trees the sentry's `/sys` shows.
    pub sys_trees: super::sysfs::SysTrees,
}

impl LinuxHost {
    /// Forgets every kept filesystem type: a mount that can bring a new superblock into a view
    /// (a tenant `tmpfs`, an added bind) may reuse a freed device number.
    pub fn forget_magics(&self) {
        self.magics
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// The magic of the filesystem of `fd`, kept by device: an `fstat` only where the caller
    /// does not know the device, and one `fstatfs` a device. `None` where either fails.
    fn magic_of(&self, fd: i32, dev: Option<u64>) -> Option<i64> {
        let dev = match dev {
            Some(dev) => dev,
            None => sys::fstat(fd).ok()?.st_dev,
        };
        let kept = self
            .magics
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(d, _)| *d == dev)
            .map(|&(_, m)| m);
        if kept.is_some() {
            return kept;
        }
        let magic = sys::fstatfs(fd).ok()?.f_type;
        let mut magics = self.magics.write().unwrap_or_else(|e| e.into_inner());
        if !magics.iter().any(|(d, _)| *d == dev) {
            magics.push((dev, magic));
        }
        Some(magic)
    }

    /// The host: takes the placeholder from the device and keeps the spare space.
    pub fn new(parts: HostParts) -> SysResult<Arc<LinuxHost>> {
        let placeholder = parts.device.placeholder()?;
        let file_dirs = parts
            .binds
            .iter()
            .filter(|b| b.file.is_some())
            .map(|b| b.root)
            .collect();
        let shared = Arc::new(Shared {
            spare: parts.spare,
            text: parts.text,
            pages: Mutex::new(Vec::new()),
            file_dirs,
        });
        Ok(Arc::new(LinuxHost {
            device: parts.device,
            pool: Pool::new(Arc::clone(&shared)),
            shared,
            placeholder,
            ranges: parts.ranges,
            rlimits: parts.rlimits,
            identity: parts.identity,
            pid: parts.pid,
            binds: Mutex::new(parts.binds),
            fpu: OnceLock::new(),
            xfeatures: super::cpu::xcr0(),
            signalfd: AtomicI32::new(-1),
            magics: RwLock::new(Vec::new()),
            reuse: AtomicBool::new(true),
            maker: Maker::new(parts.maker, parts.mount_ns),
            sys_trees: parts.sys_trees,
            scratch: Scratch::default(),
        }))
    }

    /// A throwaway space for the start's probe.
    pub fn create_probe(&self) -> SysResult<OwnedFd> {
        self.device.create(None).map(|(fd, _)| fd)
    }

    /// The sentry's process ID, read before the filter.
    pub fn pid(&self) -> i32 {
        self.pid
    }

    /// The shared state of every space.
    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// The call a tenant thread serves and its first three arguments, from its page.
    pub fn page_call(&self, host_tid: i32) -> Option<(u64, [u64; 3])> {
        let pages = self.shared.pages.lock();
        let &(_, addr) = pages.iter().find(|(t, _)| *t == host_tid)?;
        page_words(addr)
    }

    /// The vDSO place of a new space, from 8 random bytes.
    fn vdso_place(&self) -> SysResult<u64> {
        let mut r = [0u8; 8];
        sys::getrandom(&mut r)?;
        Ok(crate::plan::vdso_place(u64::from_ne_bytes(r), &self.ranges))
    }

    /// The resolve flags of a lookup from `dir`: a directory of a bind of one file drops
    /// `RESOLVE_NO_XDEV`.
    fn scope(&self, dir: i32, resolve: u64) -> u64 {
        self.shared.scope(dir, resolve)
    }
}

/// `faccessat2(fd, "", mode, AT_EACCESS | AT_EMPTY_PATH)`: the right of the worn identity over
/// the object a descriptor names, an `O_PATH` one too.
#[allow(unsafe_code)]
fn access_fd(fd: i32, mode: u32) -> SysResult<()> {
    let empty = c"";
    // SAFETY: the empty path is a NUL-terminated string borrowed for the call.
    unsafe {
        call(
            libc::SYS_faccessat2,
            args(&[
                fd as u64,
                empty.as_ptr() as u64,
                u64::from(mode),
                (libc::AT_EACCESS | libc::AT_EMPTY_PATH) as u64,
            ]),
        )
    }
    .map(drop)
}

/// What an exec reads of the program `fd` names: every attribute and the guest mount's
/// `noexec`; with `execute`, a regular file's execute right in the worn identity (its error);
/// with `read`, whether the worn identity may read it.
pub fn exec_file(fd: i32, execute: bool, read: bool) -> SysResult<ExecFile> {
    let st = sys::fstat(fd)?;
    let regular = st.st_mode & libc::S_IFMT == libc::S_IFREG;
    if execute && regular {
        access_fd(fd, 1)?;
    }
    let unreadable = read && access_fd(fd, 4).is_err();
    let fs = sys::fstatfs(fd)?;
    let flags = fs.f_flags as u64;
    Ok(ExecFile {
        fd,
        mode: st.st_mode,
        uid: st.st_uid,
        gid: st.st_gid,
        dev: st.st_dev,
        ino: st.st_ino,
        size: st.st_size.max(0) as u64,
        noexec: flags & crate::plan::flags::ST_NOEXEC != 0,
        nosuid: false,
        unreadable,
    })
}

/// Opens the object of `fd` again through the sentry's own `/proc/self/fd/<fd>`, read-only and
/// non-blocking, in the identity the thread wears; no right is checked past the guest's own open.
pub fn exec_reopen(fd: i32) -> SysResult<ExecFile> {
    // `openat2`, the one open the sentry's own filter allows.
    let new = sys::openat2(
        libc::AT_FDCWD,
        format!("/proc/self/fd/{fd}").as_bytes(),
        (libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) as u64,
        0,
        0,
    )?;
    let file = exec_file(new, false, false);
    if file.is_err() {
        let _ = sys::close(new);
    }
    file
}

/// One aligned word of a registered page, read as the atomic word the switcher writes.
///
/// The caller passes the start of a live 8 KiB page mapping registered by its thread, which
/// removes it from the registry under the lock the caller holds before it unmaps, and an aligned
/// offset of a 64-bit field inside it.
#[allow(unsafe_code)]
fn page_word(addr: usize, off: usize) -> u64 {
    // SAFETY: the caller's contract: the word is inside a live mapping and aligned; another
    // thread or the kernel writes it only as a whole word, and a stale word is a value of a
    // moment before.
    let word = unsafe { std::sync::atomic::AtomicU64::from_ptr((addr + off) as *mut u64) };
    word.load(Ordering::Relaxed)
}

/// Reads the call slot of a page: the exit's number and the first three arguments, when the
/// page holds a system call exit.
fn page_words(addr: usize) -> Option<(u64, [u64; 3])> {
    use agentrun_aspace_sys::page::offsets;
    let word = |off: usize| page_word(addr, off);
    let exit = word(offsets::EXIT_REASON);
    if exit as u32 != 1 {
        return None;
    }
    let code = exit >> 32;
    let regs = offsets::REGS;
    Some((
        code,
        [
            word(regs + 14 * 8),
            word(regs + 13 * 8),
            word(regs + 12 * 8),
        ],
    ))
}

/// Reads the four answer counts of a page: answered reads, their bytes, answered writes, their
/// bytes. Only the switcher writes them, the thread itself.
fn page_counts(addr: usize) -> [u64; 4] {
    use agentrun_aspace_sys::page::offsets;
    [
        offsets::ANSWERED_READS,
        offsets::ANSWERED_READ_BYTES,
        offsets::ANSWERED_WRITES,
        offsets::ANSWERED_WRITE_BYTES,
    ]
    .map(|off| page_word(addr, off))
}

/// Arms or disarms `O_ASYNC` of a real descriptor for the watcher: `F_SETOWN_EX` naming process
/// `pid` and `F_SETSIG` 62, then `O_ASYNC` in the status; a disarm clears `O_ASYNC` alone.
#[allow(unsafe_code)]
pub fn arm_async(fd: i32, pid: i32, on: bool) -> SysResult<()> {
    if on {
        // `struct f_owner_ex`: `F_OWNER_PID`, then the process ID.
        let owner = [F_OWNER_PID, pid];
        // SAFETY: the owner is two `int`s on this stack, borrowed for the call.
        unsafe {
            call(
                libc::SYS_fcntl,
                args(&[fd as u64, F_SETOWN_EX, owner.as_ptr() as u64]),
            )
        }?;
        sys::fcntl(fd, F_SETSIG, SIG_IO as u64)?;
    }
    let fl = sys::fcntl(fd, libc::F_GETFL, 0)?;
    let async_flag = libc::O_ASYNC as u64;
    let want = if on {
        fl | async_flag
    } else {
        fl & !async_flag
    };
    if want != fl {
        sys::fcntl(fd, libc::F_SETFL, want)?;
    }
    Ok(())
}

/// Reads every record waiting on the watcher's signalfd: a timer's key and overrun, a
/// descriptor's I/O with its band, or the queue's overflow.
pub fn read_async(signalfd: i32, out: &mut HostEvents) -> SysResult<()> {
    let mut buf = [0u8; 128 * 16];
    loop {
        let n = match sys::read(signalfd, &mut buf) {
            Ok(n) => n,
            Err(e) if e == Errno::EAGAIN => return Ok(()),
            Err(e) if e == Errno::EINTR => continue,
            Err(e) => return Err(e),
        };
        if n == 0 {
            return Ok(());
        }
        for rec in buf[..n].chunks_exact(128) {
            let i32_at =
                |o: usize| i32::from_ne_bytes([rec[o], rec[o + 1], rec[o + 2], rec[o + 3]]);
            let u64_at = |o: usize| {
                u64::from_ne_bytes([
                    rec[o],
                    rec[o + 1],
                    rec[o + 2],
                    rec[o + 3],
                    rec[o + 4],
                    rec[o + 5],
                    rec[o + 6],
                    rec[o + 7],
                ])
            };
            let signo = i32_at(0);
            out.push(if signo == SIG_TIMER {
                AsyncEvent::Timer {
                    key: u64_at(48),
                    overrun: i32_at(32),
                }
            } else if signo == SIG_IO {
                AsyncEvent::Io {
                    fd: i32_at(20),
                    band: i64::from(i32_at(28)),
                }
            } else {
                AsyncEvent::Overflow
            });
        }
    }
}

fn ts_ns(ts: &libc::timespec) -> u64 {
    (ts.tv_sec.max(0) as u64).saturating_mul(1_000_000_000) + ts.tv_nsec.max(0) as u64
}

fn clock(id: i32) -> SysResult<libc::timespec> {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // A CPU clock goes straight to the kernel: the vDSO's fallback would make the call from
    // outside the sentry's text, which its filter refuses.
    if id < 0 || id == libc::CLOCK_PROCESS_CPUTIME_ID || id == libc::CLOCK_THREAD_CPUTIME_ID {
        #[allow(unsafe_code)]
        // SAFETY: the call writes one `timespec` at `ts`, borrowed mutably for the call.
        unsafe {
            sys::call(
                libc::SYS_clock_gettime,
                sys::args(&[id as u32 as u64, std::ptr::from_mut(&mut ts) as u64]),
            )
        }?;
        return Ok(ts);
    }
    #[allow(unsafe_code)]
    // SAFETY: the call writes one `timespec` at `ts`, borrowed mutably for the call.
    let r = unsafe { libc::clock_gettime(id, &mut ts) };
    if r < 0 { Err(errno()) } else { Ok(ts) }
}

/// The CPU clock of a sentry thread (`MAKE_THREAD_CPUCLOCK`).
fn thread_clock(tid: i32, which: i32) -> i32 {
    ((!tid) << 3) | which | 4
}

fn rusage_thread() -> SysResult<Usage> {
    #[allow(unsafe_code)]
    // SAFETY: an all-zero `rusage` is a valid value of the plain C structure.
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    #[allow(unsafe_code)]
    // SAFETY: the call writes one `rusage` at `ru`, borrowed mutably for the call.
    let r = unsafe { libc::getrusage(libc::RUSAGE_THREAD, &mut ru) };
    if r < 0 {
        return Err(errno());
    }
    let tv = |t: libc::timeval| {
        (t.tv_sec.max(0) as u64) * 1_000_000_000 + (t.tv_usec.max(0) as u64) * 1000
    };
    Ok(Usage {
        user_ns: tv(ru.ru_utime),
        sys_ns: tv(ru.ru_stime),
        maxrss_kb: ru.ru_maxrss.max(0) as u64,
        voluntary_switches: ru.ru_nvcsw.max(0) as u64,
        involuntary_switches: ru.ru_nivcsw.max(0) as u64,
    })
}

/// The scheduling, profiling and virtual clocks of a sentry thread.
fn thread_clocks(tid: i32) -> SysResult<[u64; 3]> {
    Ok([
        ts_ns(&clock(thread_clock(tid, 2))?),
        ts_ns(&clock(thread_clock(tid, 0))?),
        ts_ns(&clock(thread_clock(tid, 1))?),
    ])
}

/// Takes the usage base and the CPU clock base of the calling thread: a tenant thread's usage
/// and CPU time count from here.
pub fn take_usage_base() {
    let tid = sys::gettid();
    if let Ok(u) = rusage_thread() {
        USAGE_BASE.with(|b| b.set(u));
        SWITCH_BASES
            .lock()
            .get_or_insert_with(HashMap::new)
            .insert(tid, [u.voluntary_switches, u.involuntary_switches]);
    }
    if let Ok(base) = thread_clocks(tid) {
        OWN_CLOCK_BASE.with(|b| b.set(base[0]));
        CLOCK_BASES
            .lock()
            .get_or_insert_with(HashMap::new)
            .insert(tid, base);
    }
}

/// Forgets the CPU clock base of the calling thread, at its end.
pub fn drop_clock_base() {
    let tid = sys::gettid();
    OWN_CLOCK_BASE.with(|b| b.set(0));
    if let Some(m) = CLOCK_BASES.lock().as_mut() {
        m.remove(&tid);
    }
    if let Some(m) = SWITCH_BASES.lock().as_mut() {
        m.remove(&tid);
    }
}

/// The user and system time of clocks read past their base: the scheduling time divided as the
/// virtual (user) and profiling (user and system) clocks divide it.
pub fn split_cpu(now: [u64; 3], base: [u64; 3]) -> (u64, u64) {
    let sched = now[0].saturating_sub(base[0]);
    let prof = now[1].saturating_sub(base[1]);
    let virt = now[2].saturating_sub(base[2]);
    let user = if prof == 0 {
        0
    } else {
        ((u128::from(sched) * u128::from(virt.min(prof))) / u128::from(prof)) as u64
    };
    (user.min(sched), sched - user.min(sched))
}

/// `capset` of the calling thread: effective, permitted and inheritable sets.
#[allow(unsafe_code)]
pub fn capset(effective: u64, permitted: u64, inheritable: u64) -> SysResult<()> {
    let header = [0x2008_0522u32, 0];
    let data = [
        effective as u32,
        permitted as u32,
        inheritable as u32,
        (effective >> 32) as u32,
        (permitted >> 32) as u32,
        (inheritable >> 32) as u32,
    ];
    // SAFETY: the header and the two data entries of version 3 are borrowed for the call.
    unsafe {
        call(
            libc::SYS_capset,
            args(&[header.as_ptr() as u64, data.as_ptr() as u64]),
        )
    }
    .map(drop)
}

/// `capget` of the calling thread: (effective, permitted, inheritable).
#[allow(unsafe_code)]
pub fn capget() -> SysResult<(u64, u64, u64)> {
    let header = [0x2008_0522u32, 0];
    let mut data = [0u32; 6];
    // SAFETY: the header is borrowed and the two data entries of version 3 are written into
    // `data`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_capget,
            args(&[header.as_ptr() as u64, data.as_mut_ptr() as u64]),
        )
    }?;
    let join = |lo: u32, hi: u32| u64::from(lo) | (u64::from(hi) << 32);
    Ok((
        join(data[0], data[3]),
        join(data[1], data[4]),
        join(data[2], data[5]),
    ))
}

/// `setgroups` of the calling thread alone, by the raw call.
#[allow(unsafe_code)]
pub fn setgroups(groups: &[u32]) -> SysResult<()> {
    // SAFETY: the call reads `groups.len()` IDs at `groups`, borrowed for the call.
    unsafe {
        call(
            libc::SYS_setgroups,
            args(&[groups.len() as u64, groups.as_ptr() as u64]),
        )
    }
    .map(drop)
}

/// The fields of `statx` the identity of an open needs: the type and the inode.
const STATX_TYPE: u32 = 0x1;
const STATX_INO: u32 = 0x100;

/// The mode an open passes: only a create's (`O_CREAT`, or the bit of `O_TMPFILE`), else 0,
/// which `openat2` requires where `openat` would ignore it.
fn open_mode(flags: u32, mode: u32) -> u32 {
    // The bit of `O_TMPFILE` without `O_DIRECTORY`, which the kernel's own test names.
    const TMPFILE_BIT: u32 = 0o20_000_000;
    if flags & (libc::O_CREAT as u32 | TMPFILE_BIT) != 0 {
        mode
    } else {
        0
    }
}

/// The identity of a file from its statx record: type, device and inode.
pub fn file_id_of_statx(b: &[u8; 256]) -> FileId {
    let u32_at = |o: usize| u32::from_ne_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let mode = u32::from(u16::from_ne_bytes([b[28], b[29]]));
    FileId {
        kind: mode & libc::S_IFMT,
        dev: make_dev(u32_at(136), u32_at(140)),
        ino: u64::from(u32_at(32)) | (u64::from(u32_at(36)) << 32),
    }
}

/// The statx record of a stat answer.
pub fn stat_of_statx(b: &[u8; 256]) -> Stat {
    let u32_at = |o: usize| u32::from_ne_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let u64_at = |o: usize| u64::from(u32_at(o)) | (u64::from(u32_at(o + 4)) << 32);
    let time = |o: usize| (u64_at(o) as i64, i64::from(u32_at(o + 8)));
    Stat {
        dev: make_dev(u32_at(136), u32_at(140)),
        ino: u64_at(32),
        nlink: u64::from(u32_at(16)),
        mode: u32::from(u16::from_ne_bytes([b[28], b[29]])),
        uid: u32_at(20),
        gid: u32_at(24),
        rdev: make_dev(u32_at(128), u32_at(132)),
        size: u64_at(40) as i64,
        blksize: i64::from(u32_at(4)),
        blocks: u64_at(48) as i64,
        atime: time(64),
        mtime: time(112),
        ctime: time(96),
    }
}

fn stat_of(st: &libc::stat) -> Stat {
    Stat {
        dev: st.st_dev,
        ino: st.st_ino,
        nlink: st.st_nlink,
        mode: st.st_mode,
        uid: st.st_uid,
        gid: st.st_gid,
        rdev: st.st_rdev,
        size: st.st_size,
        blksize: st.st_blksize,
        blocks: st.st_blocks,
        atime: (st.st_atime, st.st_atime_nsec),
        mtime: (st.st_mtime, st.st_mtime_nsec),
        ctime: (st.st_ctime, st.st_ctime_nsec),
    }
}

impl HostCore for LinuxHost {
    fn create_space(&self) -> SysResult<Arc<dyn Space>> {
        let mut tries = 0;
        loop {
            let place = self.vdso_place()?;
            match self.device.create(Some(place)) {
                Ok((fd, vdso)) => {
                    return Ok(Arc::new(LinuxSpace::new(
                        fd,
                        vdso,
                        Arc::clone(&self.shared),
                    )));
                }
                Err(e) if e == Errno::EPERM && tries < 8 => tries += 1,
                Err(e) => return Err(e),
            }
        }
    }

    fn spawn(&self, f: Box<dyn FnOnce() + Send>) -> SysResult<()> {
        crate::spawn::spawn(THREAD_STACK, f)
            .map(drop)
            .map_err(|_| Errno::EAGAIN)
    }

    fn spawn_tenant(&self, f: Box<dyn FnOnce(bool) + Send>) -> SysResult<()> {
        self.pool.give(f, self.reuse.load(Ordering::Relaxed))
    }

    fn answered_io(&self, tid: i32) -> [u64; 4] {
        let pages = self.shared.pages.lock();
        match pages.iter().find(|(t, _)| *t == tid) {
            Some(&(_, addr)) => page_counts(addr),
            None => [0; 4],
        }
    }

    fn gettid(&self) -> i32 {
        TID.with(|t| {
            if t.get() == 0 {
                t.set(sys::gettid());
            }
            t.get()
        })
    }

    #[allow(unsafe_code)]
    fn park(&self, word: &AtomicU32, expected: u32, timeout_ns: Option<u64>) {
        let ts = timeout_ns.map(sys::timespec);
        let tsp = ts.as_ref().map_or(0, |t| t as *const libc::timespec as u64);
        // SAFETY: the word is a live `AtomicU32` borrowed for the call, and the timeout, when
        // given, a `timespec` on this stack; `FUTEX_WAIT_PRIVATE` only compares and sleeps.
        let _ = unsafe {
            call(
                libc::SYS_futex,
                args(&[word.as_ptr() as u64, 128, u64::from(expected), tsp]),
            )
        };
    }

    #[allow(unsafe_code)]
    fn unpark(&self, word: &AtomicU32) {
        // SAFETY: the word is a live `AtomicU32` borrowed for the call; a wake reads no memory.
        let _ = unsafe { call(libc::SYS_futex, args(&[word.as_ptr() as u64, 129, 1])) };
    }

    #[allow(unsafe_code)]
    fn poll(&self, fds: &mut [PollEntry], timeout_ns: Option<u64>) -> SysResult<usize> {
        let ts = timeout_ns.map(sys::timespec);
        let tsp = ts.as_ref().map_or(0, |t| t as *const libc::timespec as u64);
        // SAFETY: `PollEntry` is laid out as `struct pollfd`; the call reads and writes
        // `fds.len()` entries at `fds`, borrowed mutably, and reads the timeout on this stack;
        // no signal mask is passed.
        unsafe {
            call(
                libc::SYS_ppoll,
                args(&[fds.as_mut_ptr() as u64, fds.len() as u64, tsp, 0, 8]),
            )
        }
        .map(|n| n as usize)
    }

    fn eventfd(&self, initial: u32, semaphore: bool) -> SysResult<i32> {
        let flags = libc::EFD_CLOEXEC
            | libc::EFD_NONBLOCK
            | if semaphore { libc::EFD_SEMAPHORE } else { 0 };
        plain(
            libc::SYS_eventfd2,
            args(&[u64::from(initial), flags as u64]),
        )
        .map(|f| f as i32)
    }

    #[allow(unsafe_code)]
    fn pipe2(&self, packet: bool) -> SysResult<(i32, i32)> {
        let mut fds = [-1i32; 2];
        let flags = libc::O_CLOEXEC | libc::O_NONBLOCK | if packet { libc::O_DIRECT } else { 0 };
        // SAFETY: the call writes two descriptors into `fds`, borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_pipe2,
                args(&[fds.as_mut_ptr() as u64, flags as u64]),
            )
        }?;
        Ok((fds[0], fds[1]))
    }

    fn read(&self, fd: i32, buf: &mut [u8]) -> SysResult<usize> {
        sys::read(fd, buf)
    }

    fn write(&self, fd: i32, buf: &[u8]) -> SysResult<usize> {
        sys::write(fd, buf)
    }

    fn close(&self, fd: i32) {
        let r = sys::close(fd);
        LAST_CLOSE.with(|c| c.set((fd, r.err().map_or(0, |e| e.0))));
    }

    fn timerfd_create(&self, clock: u32) -> SysResult<i32> {
        let flags = libc::TFD_CLOEXEC | libc::TFD_NONBLOCK;
        plain(
            libc::SYS_timerfd_create,
            args(&[u64::from(clock), flags as u64]),
        )
        .map(|f| f as i32)
    }

    #[allow(unsafe_code)]
    fn timerfd_settime(&self, fd: i32, flags: u32, new: [i64; 4]) -> SysResult<[i64; 4]> {
        let mut old = [0i64; 4];
        // SAFETY: each array is a `struct itimerspec` of four 64-bit words, borrowed for the
        // call; the old setting is written into `old`.
        unsafe {
            call(
                libc::SYS_timerfd_settime,
                args(&[
                    fd as u64,
                    u64::from(flags),
                    new.as_ptr() as u64,
                    old.as_mut_ptr() as u64,
                ]),
            )
        }?;
        Ok(old)
    }

    fn clock_gettime(&self, clock_id: u32) -> SysResult<(i64, i64)> {
        let ts = clock(clock_id as i32)?;
        Ok((ts.tv_sec, ts.tv_nsec))
    }

    fn set_timer_slack(&self, ns: u64) -> SysResult<()> {
        if ns == 0 {
            return Err(Errno::EINVAL);
        }
        sys::prctl(libc::PR_SET_TIMERSLACK, ns, 0)?;
        if ns != DEFAULT_SLACK {
            self.reuse.store(false, Ordering::Relaxed);
        }
        Ok(())
    }

    fn cycles(&self) -> u64 {
        #[cfg(target_arch = "x86_64")]
        {
            #[allow(unsafe_code)]
            // SAFETY: `RDTSC` reads the time stamp counter and touches no memory.
            unsafe {
                core::arch::x86_64::_rdtsc()
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            0
        }
    }

    fn wear(&self, id: Option<&FileIdentity>) -> SysResult<()> {
        let want = id.unwrap_or(&self.identity.own);
        let same = WORN.with(|w| w.borrow().as_ref() == Some(want));
        if same {
            return Ok(());
        }
        if let Some(one) = &self.identity.one_user {
            let mut a = want.groups.clone();
            let mut b = one.groups.clone();
            a.sort_unstable();
            a.dedup();
            b.sort_unstable();
            b.dedup();
            if want.fsuid != one.fsuid || want.fsgid != one.fsgid || a != b || want.caps != 0 {
                return Err(Errno::EPERM);
            }
            WORN.with(|w| *w.borrow_mut() = Some(want.clone()));
            return Ok(());
        }
        WORN.with(|w| *w.borrow_mut() = None);
        let set_id = crate::plan::SET_ID_CAPS;
        capset(set_id, self.identity.caps | set_id, 0)?;
        setgroups(&want.groups)?;
        plain(libc::SYS_setfsgid, args(&[u64::from(want.fsgid)]))?;
        plain(libc::SYS_setfsuid, args(&[u64::from(want.fsuid)]))?;
        let gid = plain(libc::SYS_setfsgid, args(&[u64::from(u32::MAX)]))? as u32;
        let uid = plain(libc::SYS_setfsuid, args(&[u64::from(u32::MAX)]))? as u32;
        if gid != want.fsgid || uid != want.fsuid {
            return Err(Errno::EPERM);
        }
        capset(
            want.caps & self.identity.caps,
            self.identity.caps | set_id,
            0,
        )?;
        WORN.with(|w| *w.borrow_mut() = Some(want.clone()));
        Ok(())
    }

    fn one_user(&self) -> Option<&FileIdentity> {
        self.identity.one_user.as_ref()
    }

    fn fpu_size(&self) -> SysResult<usize> {
        if let Some(&n) = self.fpu.get() {
            return Ok(n);
        }
        let mut one = [0u8; 1];
        match device::fpu_get(self.shared.spare.as_fd(), &mut one) {
            Err((e, needed)) if e == Errno::EINVAL && needed > 1 => {
                let n = needed as usize;
                let _ = self.fpu.set(n);
                Ok(n)
            }
            Err((e, _)) => Err(e),
            Ok(()) => Ok(1),
        }
    }

    fn fpu_get(&self, buf: &mut [u8]) -> SysResult<()> {
        device::fpu_get(self.shared.spare.as_fd(), buf).map_err(|(e, _)| e)
    }

    fn fpu_set(&self, buf: Option<&[u8]>) -> SysResult<()> {
        device::fpu_set(self.shared.spare.as_fd(), buf)
    }

    fn xfeatures(&self) -> u64 {
        self.xfeatures
    }

    fn thread_cpu(&self, tid: i32) -> SysResult<(u64, u64)> {
        let tid = if tid == 0 { self.gettid() } else { tid };
        let now = thread_clocks(tid)?;
        let base = CLOCK_BASES
            .lock()
            .as_ref()
            .and_then(|m| m.get(&tid).copied())
            .unwrap_or_default();
        Ok(split_cpu(now, base))
    }

    /// The own thread's run time is one read of its own clock less its kept base; another's, its
    /// scheduling clock less its base.
    fn thread_runtime(&self, tid: i32) -> SysResult<u64> {
        if tid == 0 || tid == self.gettid() {
            let now = ts_ns(&clock(libc::CLOCK_THREAD_CPUTIME_ID)?);
            return Ok(now.saturating_sub(OWN_CLOCK_BASE.with(Cell::get)));
        }
        let now = ts_ns(&clock(thread_clock(tid, 2))?);
        let base = CLOCK_BASES
            .lock()
            .as_ref()
            .and_then(|m| m.get(&tid).map(|b| b[0]))
            .unwrap_or_default();
        Ok(now.saturating_sub(base))
    }

    fn own_usage(&self) -> SysResult<Usage> {
        let now = rusage_thread()?;
        let base = USAGE_BASE.with(Cell::get);
        Ok(Usage {
            user_ns: now.user_ns.saturating_sub(base.user_ns),
            sys_ns: now.sys_ns.saturating_sub(base.sys_ns),
            maxrss_kb: now.maxrss_kb,
            voluntary_switches: now
                .voluntary_switches
                .saturating_sub(base.voluntary_switches),
            involuntary_switches: now
                .involuntary_switches
                .saturating_sub(base.involuntary_switches),
        })
    }

    fn task_sleep(&self, tid: i32) -> TaskSleep {
        match self.device.task_state(tid) {
            Ok(ThreadState::Running) => TaskSleep::Running,
            Ok(ThreadState::Interruptible) => TaskSleep::Interruptible,
            Ok(ThreadState::Killable) => TaskSleep::Killable,
            Ok(ThreadState::Uninterruptible) => TaskSleep::Uninterruptible,
            _ => TaskSleep::Other,
        }
    }

    fn launcher_rlimits(&self) -> [(u64, u64); 16] {
        self.rlimits
    }

    fn reserved_ranges(&self) -> Vec<(u64, u64)> {
        self.ranges.clone()
    }
}

impl HostMm for LinuxHost {
    fn exec_random(&self, buf: &mut [u8]) -> SysResult<()> {
        let mut done = 0;
        while done < buf.len() {
            done += sys::getrandom(&mut buf[done..])?;
        }
        Ok(())
    }

    fn exec_minsigstksz(&self) -> u64 {
        #[allow(unsafe_code)]
        // SAFETY: `getauxval` reads the process's own auxiliary vector and makes no call.
        let v = unsafe { libc::getauxval(51) };
        v
    }

    /// The kernel opens every program below a directory of the view ([`HostMm::exec_open_at`]).
    fn exec_open(&self, _path: &[u8]) -> SysResult<ExecFile> {
        Err(Errno::ENOSYS)
    }

    fn exec_opens_at(&self) -> bool {
        true
    }

    /// Opens the name below the view's directory read-only and non-blocking in the worn identity,
    /// checks a regular file's execute right, and reads every attribute and the guest mount's
    /// `noexec`; the view decides `nosuid`, since every copy is `nosuid` for the sentry's own sake.
    fn exec_open_at(&self, dir: i32, name: &[u8], resolve: u64) -> SysResult<ExecFile> {
        let fd = sys::openat2(
            dir,
            name,
            (libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) as u64,
            0,
            self.scope(dir, resolve),
        )?;
        let file = exec_file(fd, true, false);
        if file.is_err() {
            let _ = sys::close(fd);
        }
        file
    }

    /// The descriptor's attributes, a regular file's execute right and the read right in the
    /// worn identity, and the guest mount's `noexec`.
    fn exec_check(&self, fd: i32) -> SysResult<ExecFile> {
        exec_file(fd, true, true)
    }

    fn exec_reopen(&self, fd: i32) -> SysResult<ExecFile> {
        exec_reopen(fd)
    }

    fn exec_read(&self, fd: i32, offset: u64, buf: &mut [u8]) -> SysResult<usize> {
        sys::pread(fd, buf, offset)
    }

    fn sync_data(&self, fd: i32) -> SysResult<()> {
        plain(libc::SYS_fdatasync, args(&[fd as u64])).map(drop)
    }

    fn membarrier_global(&self) -> SysResult<()> {
        plain(libc::SYS_membarrier, args(&[1, 0, 0])).map(drop)
    }

    /// Every sentry thread inherits nice 0: another value stops thread reuse.
    fn set_nice(&self, tid: i32, nice: i32) -> SysResult<()> {
        super::sched::set_nice(tid, nice)?;
        if nice != 0 {
            self.reuse.store(false, Ordering::Relaxed);
        }
        Ok(())
    }

    fn rr_interval(&self) -> SysResult<(i64, i64)> {
        super::sched::rr_interval()
    }

    fn cpu_mask_size(&self) -> usize {
        super::sched::mask_size()
    }

    fn sched_getaffinity(&self, tid: i32, buf: &mut [u8]) -> SysResult<usize> {
        // The calling thread asks for thread 0: no lookup of its ID in the kernel.
        let tid = if tid == self.gettid() { 0 } else { tid };
        super::sched::get_affinity(tid, buf)
    }

    /// A mask other than the one every sentry thread inherited stops thread reuse.
    fn sched_setaffinity(&self, tid: i32, mask: &[u8]) -> SysResult<()> {
        let changes = super::sched::affinity_changes(tid, mask);
        super::sched::set_affinity(tid, mask)?;
        if changes {
            self.reuse.store(false, Ordering::Relaxed);
        }
        Ok(())
    }

    fn sysinfo(&self, out: &mut [u8; 112]) -> SysResult<()> {
        super::sched::sysinfo(out)
    }

    fn getrandom(&self, buf: &mut [u8], flags: u32) -> SysResult<usize> {
        super::sched::getrandom(buf, flags)
    }
}

impl HostFs for LinuxHost {
    fn retire(&self, fd: i32) {
        let r = plain(
            libc::SYS_dup3,
            args(&[
                self.placeholder.as_raw_fd() as u64,
                fd as u64,
                libc::O_CLOEXEC as u64,
            ]),
        );
        if let Err(e) = r {
            // A number that cannot be retired could reach another file: the sentry stops.
            std::panic::panic_any(format!("a descriptor number could not be retired: {e}"));
        }
    }

    fn close_answer(&self, fd: i32) -> SysResult<()> {
        LAST_CLOSE.with(|c| {
            let (last, err) = c.get();
            if last == fd {
                c.set((-1, 0));
                if err != 0 {
                    return Err(Errno(err));
                }
            }
            Ok(())
        })
    }

    fn flush(&self, fd: i32) -> SysResult<()> {
        let copy = sys::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0).map_err(|_| Errno::EIO)?;
        sys::close(copy as i32)
    }

    fn flushes_at_close(&self, fd: i32, dev: Option<u64>) -> bool {
        self.magic_of(fd, dev)
            .is_none_or(|m| m == NFS_MAGIC || m == FUSE_MAGIC)
    }

    fn runs_direct(&self, fd: i32, dev: Option<u64>) -> bool {
        match self.magic_of(fd, dev).map(fs_answers) {
            Some(FsAnswers::Every) => true,
            // A FUSE daemon may open a file as a stream, which the answer would read at a position.
            Some(FsAnswers::IfSeeks) => plain(
                libc::SYS_lseek,
                args(&[fd as u64, 0, libc::SEEK_CUR as u64]),
            )
            .is_ok(),
            Some(FsAnswers::None) | None => false,
        }
    }

    fn dup_min(&self, fd: i32, min: i32) -> SysResult<i32> {
        sys::fcntl(fd, libc::F_DUPFD_CLOEXEC, min as u64).map(|f| f as i32)
    }

    fn launcher_binds(&self) -> Vec<LauncherBind> {
        std::mem::take(&mut *self.binds.lock())
    }

    fn mount_copy(&self, source: i32, ro: bool, noexec: bool) -> SysResult<MadeMount> {
        self.scratch.copy(&self.maker, self, source, ro, noexec)
    }

    fn mount_release(&self, token: u64) {
        self.scratch.release(token);
    }

    fn empty_trash(&self) {
        self.scratch.empty(&self.maker, self);
    }

    fn mount_change(&self, root: i32, set: u32, clear: u32) -> SysResult<()> {
        if !self.maker.confined() {
            return Err(Errno::ENODEV);
        }
        #[allow(unsafe_code)]
        // SAFETY: the view holds the root's descriptor for the length of this request.
        let root = unsafe { std::os::fd::BorrowedFd::borrow_raw(root) };
        let r = crate::maker::MountRequest {
            copy: false,
            set,
            clear,
        };
        self.maker.mount(&r, &[root]).map(drop)
    }

    fn mount_tmpfs(&self, attrs: u32, options: &[u8]) -> SysResult<MadeMount> {
        let made = self.scratch.tmpfs(&self.maker, self, attrs, options)?;
        self.forget_magics();
        Ok(made)
    }

    fn tmpfs_reconfigure(&self, token: u64, options: &[u8]) -> SysResult<()> {
        self.scratch.reconfigure(&self.maker, token, options)
    }

    fn mount_ramfs(&self, mode: u32, owner: Option<(u32, u32)>) -> SysResult<MadeMount> {
        self.scratch.ramfs(&self.maker, self, mode, owner)
    }

    fn open_at(
        &self,
        dir: i32,
        path: &[u8],
        flags: u32,
        mode: u32,
        resolve: u64,
    ) -> SysResult<(i32, FileId)> {
        let mode = open_mode(flags, mode);
        let flags = u64::from(flags) | libc::O_CLOEXEC as u64;
        let scope = self.scope(dir, resolve);
        // A bound thread opens and learns the identity in one request by its page.
        if !path.is_empty() && super::space::by_page() {
            return sys::with_cpath(path, |c| {
                let mut statx = [0u8; 256];
                let how = device::OpenHow {
                    flags,
                    mode: u64::from(mode),
                    resolve: scope,
                };
                let fd =
                    device::open_statx(Via::Page, dir, c, how, STATX_TYPE | STATX_INO, &mut statx)?;
                Ok((
                    std::os::fd::IntoRawFd::into_raw_fd(fd),
                    file_id_of_statx(&statx),
                ))
            });
        }
        let fd = sys::openat2(dir, path, flags, u64::from(mode), scope)?;
        match sys::fstat(fd) {
            Ok(st) => Ok((
                fd,
                FileId {
                    kind: st.st_mode & libc::S_IFMT,
                    dev: st.st_dev,
                    ino: st.st_ino,
                },
            )),
            Err(e) => {
                let _ = sys::close(fd);
                Err(e)
            }
        }
    }

    fn stat_at(&self, dir: i32, path: &[u8], resolve: u64, follow: bool) -> SysResult<Stat> {
        if path.is_empty() {
            return sys::fstat(dir).map(|s| stat_of(&s));
        }
        let c = cpath(path)?;
        let mut statx = [0u8; 256];
        let flags = if follow {
            0
        } else {
            libc::AT_SYMLINK_NOFOLLOW as u32
        };
        device::path_statx(
            Via::Ioctl(self.shared.spare.as_fd()),
            dir,
            &c,
            flags,
            self.scope(dir, resolve),
            0x7ff,
            &mut statx,
        )?;
        Ok(stat_of_statx(&statx))
    }

    fn fstat(&self, fd: i32) -> SysResult<Stat> {
        sys::fstat(fd).map(|s| stat_of(&s))
    }

    #[allow(unsafe_code)]
    fn readlink_at(&self, dir: i32, path: &[u8], resolve: u64, buf: &mut [u8]) -> SysResult<usize> {
        let (fd, owned) = if path.is_empty() {
            (dir, false)
        } else {
            let flags = (libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC) as u64;
            (
                sys::openat2(dir, path, flags, 0, self.scope(dir, resolve))?,
                true,
            )
        };
        let empty = c"";
        // SAFETY: the empty path is a NUL-terminated string and the call writes at most
        // `buf.len()` bytes at `buf`, both borrowed for the call.
        let r = unsafe {
            call(
                libc::SYS_readlinkat,
                args(&[
                    fd as u64,
                    empty.as_ptr() as u64,
                    buf.as_mut_ptr() as u64,
                    buf.len() as u64,
                ]),
            )
        };
        if owned {
            let _ = sys::close(fd);
        }
        r.map(|n| n as usize)
    }

    #[allow(unsafe_code)]
    fn access_at(&self, dir: i32, path: &[u8], mode: u32, resolve: u64) -> SysResult<()> {
        let (fd, owned) = if path.is_empty() {
            (dir, false)
        } else {
            let flags = (libc::O_PATH | libc::O_CLOEXEC) as u64;
            (
                sys::openat2(dir, path, flags, 0, self.scope(dir, resolve))?,
                true,
            )
        };
        let empty = c"";
        // SAFETY: the empty path is a NUL-terminated string borrowed for the call.
        let r = unsafe {
            call(
                libc::SYS_faccessat2,
                args(&[
                    fd as u64,
                    empty.as_ptr() as u64,
                    u64::from(mode),
                    (libc::AT_EACCESS | libc::AT_EMPTY_PATH) as u64,
                ]),
            )
        };
        if owned {
            let _ = sys::close(fd);
        }
        r.map(drop)
    }

    #[allow(unsafe_code)]
    fn mkdir_at(&self, dir: i32, name: &[u8], mode: u32) -> SysResult<()> {
        let c = cpath(name)?;
        // SAFETY: the name is a NUL-terminated string borrowed for the call.
        unsafe {
            call(
                libc::SYS_mkdirat,
                args(&[dir as u64, c.as_ptr() as u64, u64::from(mode)]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn mknod_at(&self, dir: i32, name: &[u8], mode: u32, dev: u64) -> SysResult<()> {
        let c = cpath(name)?;
        // SAFETY: the name is a NUL-terminated string borrowed for the call.
        unsafe {
            call(
                libc::SYS_mknodat,
                args(&[dir as u64, c.as_ptr() as u64, u64::from(mode), dev]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn unlink_at(&self, dir: i32, name: &[u8], flags: u32) -> SysResult<()> {
        let c = cpath(name)?;
        // SAFETY: the name is a NUL-terminated string borrowed for the call.
        unsafe {
            call(
                libc::SYS_unlinkat,
                args(&[dir as u64, c.as_ptr() as u64, u64::from(flags)]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn symlink_at(&self, target: &[u8], dir: i32, name: &[u8]) -> SysResult<()> {
        let t = cpath(target)?;
        let c = cpath(name)?;
        // SAFETY: both strings are NUL-terminated and borrowed for the call.
        unsafe {
            call(
                libc::SYS_symlinkat,
                args(&[t.as_ptr() as u64, dir as u64, c.as_ptr() as u64]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn link_at(&self, fd: i32, dir: i32, name: &[u8]) -> SysResult<()> {
        let c = cpath(name)?;
        let empty = c"";
        // SAFETY: both strings are NUL-terminated and borrowed for the call.
        unsafe {
            call(
                libc::SYS_linkat,
                args(&[
                    fd as u64,
                    empty.as_ptr() as u64,
                    dir as u64,
                    c.as_ptr() as u64,
                    libc::AT_EMPTY_PATH as u64,
                ]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn rename_at(
        &self,
        old_dir: i32,
        old: &[u8],
        new_dir: i32,
        new: &[u8],
        flags: u32,
    ) -> SysResult<()> {
        let a = cpath(old)?;
        let b = cpath(new)?;
        // SAFETY: both strings are NUL-terminated and borrowed for the call.
        unsafe {
            call(
                libc::SYS_renameat2,
                args(&[
                    old_dir as u64,
                    a.as_ptr() as u64,
                    new_dir as u64,
                    b.as_ptr() as u64,
                    u64::from(flags),
                ]),
            )
        }
        .map(drop)
    }

    fn chmod_open(&self, fd: i32, mode: u32) -> SysResult<()> {
        sys::plain(libc::SYS_fchmod, args(&[fd as u64, u64::from(mode)])).map(drop)
    }

    #[allow(unsafe_code)]
    fn chmod_fd(&self, fd: i32, mode: u32) -> SysResult<()> {
        let empty = c"";
        // SAFETY: the empty path is a NUL-terminated string borrowed for the call.
        unsafe {
            call(
                452,
                args(&[
                    fd as u64,
                    empty.as_ptr() as u64,
                    u64::from(mode),
                    libc::AT_EMPTY_PATH as u64,
                ]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn chown_fd(&self, fd: i32, uid: u32, gid: u32) -> SysResult<()> {
        let empty = c"";
        // SAFETY: the empty path is a NUL-terminated string borrowed for the call.
        unsafe {
            call(
                libc::SYS_fchownat,
                args(&[
                    fd as u64,
                    empty.as_ptr() as u64,
                    u64::from(uid),
                    u64::from(gid),
                    libc::AT_EMPTY_PATH as u64,
                ]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn utimens_fd(&self, fd: i32, times: Option<[(i64, i64); 2]>) -> SysResult<()> {
        let empty = c"";
        let ts = times.map(|t| [t[0].0, t[0].1, t[1].0, t[1].1]);
        let tp = ts.as_ref().map_or(0, |t| t.as_ptr() as u64);
        // SAFETY: the empty path is a NUL-terminated string and the times, when given, two
        // `timespec`s on this stack, both borrowed for the call.
        unsafe {
            call(
                libc::SYS_utimensat,
                args(&[
                    fd as u64,
                    empty.as_ptr() as u64,
                    tp,
                    libc::AT_EMPTY_PATH as u64,
                ]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn truncate_fd(&self, fd: i32, len: i64) -> SysResult<()> {
        let path = cpath(format!("/proc/self/fd/{fd}").as_bytes())?;
        // SAFETY: the path is a NUL-terminated string borrowed for the call.
        unsafe {
            call(
                libc::SYS_truncate,
                args(&[path.as_ptr() as u64, len as u64]),
            )
        }
        .map(drop)
    }

    fn fstatfs(&self, fd: i32) -> SysResult<StatFs> {
        let s = sys::fstatfs(fd)?;
        let fsid = s.f_fsid;
        Ok(StatFs {
            fs_type: s.f_type,
            bsize: s.f_bsize,
            blocks: s.f_blocks,
            bfree: s.f_bfree,
            bavail: s.f_bavail,
            files: s.f_files,
            ffree: s.f_ffree,
            fsid,
            namelen: s.f_namelen,
            frsize: s.f_frsize,
            flags: s.f_flags,
        })
    }

    #[allow(unsafe_code)]
    fn getdents64(&self, fd: i32, buf: &mut [u8]) -> SysResult<usize> {
        // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably.
        unsafe {
            call(
                libc::SYS_getdents64,
                args(&[fd as u64, buf.as_mut_ptr() as u64, buf.len() as u64]),
            )
        }
        .map(|n| n as usize)
    }

    /// An `O_PATH` descriptor goes through its own link (`getxattr` follows the magic link to
    /// the descriptor's object itself, a link among them); any other through `fgetxattr`.
    #[allow(unsafe_code)]
    fn xattr_get(&self, fd: i32, opath: bool, name: &[u8], buf: &mut [u8]) -> SysResult<usize> {
        let name = cpath(name)?;
        let (ptr, len) = room_of(buf);
        let r = if opath {
            let link = fd_link(fd)?;
            // SAFETY: the link and the name are NUL-terminated strings and the call writes at
            // most `len` bytes at `ptr` (none when it is 0), all borrowed for the call.
            unsafe {
                call(
                    libc::SYS_getxattr,
                    args(&[link.as_ptr() as u64, name.as_ptr() as u64, ptr, len]),
                )
            }
        } else {
            // SAFETY: as above, with the descriptor in place of the link.
            unsafe {
                call(
                    libc::SYS_fgetxattr,
                    args(&[fd as u64, name.as_ptr() as u64, ptr, len]),
                )
            }
        };
        r.map(|n| n as usize)
    }

    #[allow(unsafe_code)]
    fn xattr_set(
        &self,
        fd: i32,
        opath: bool,
        name: &[u8],
        value: &[u8],
        flags: u32,
    ) -> SysResult<()> {
        let name = cpath(name)?;
        let (ptr, len) = (value.as_ptr() as u64, value.len() as u64);
        let r = if opath {
            let link = fd_link(fd)?;
            // SAFETY: the link and the name are NUL-terminated strings and the call reads `len`
            // bytes at `ptr`, all borrowed for the call.
            unsafe {
                call(
                    libc::SYS_setxattr,
                    args(&[
                        link.as_ptr() as u64,
                        name.as_ptr() as u64,
                        ptr,
                        len,
                        u64::from(flags),
                    ]),
                )
            }
        } else {
            // SAFETY: as above, with the descriptor in place of the link.
            unsafe {
                call(
                    libc::SYS_fsetxattr,
                    args(&[fd as u64, name.as_ptr() as u64, ptr, len, u64::from(flags)]),
                )
            }
        };
        r.map(drop)
    }

    #[allow(unsafe_code)]
    fn xattr_list(&self, fd: i32, opath: bool, buf: &mut [u8]) -> SysResult<usize> {
        let (ptr, len) = room_of(buf);
        let r = if opath {
            let link = fd_link(fd)?;
            // SAFETY: the link is a NUL-terminated string and the call writes at most `len`
            // bytes at `ptr` (none when it is 0), both borrowed for the call.
            unsafe { call(libc::SYS_listxattr, args(&[link.as_ptr() as u64, ptr, len])) }
        } else {
            // SAFETY: as above, with the descriptor in place of the link.
            unsafe { call(libc::SYS_flistxattr, args(&[fd as u64, ptr, len])) }
        };
        r.map(|n| n as usize)
    }

    #[allow(unsafe_code)]
    fn xattr_remove(&self, fd: i32, opath: bool, name: &[u8]) -> SysResult<()> {
        let name = cpath(name)?;
        let r = if opath {
            let link = fd_link(fd)?;
            // SAFETY: the link and the name are NUL-terminated strings borrowed for the call.
            unsafe {
                call(
                    libc::SYS_removexattr,
                    args(&[link.as_ptr() as u64, name.as_ptr() as u64]),
                )
            }
        } else {
            // SAFETY: the name is a NUL-terminated string borrowed for the call.
            unsafe {
                call(
                    libc::SYS_fremovexattr,
                    args(&[fd as u64, name.as_ptr() as u64]),
                )
            }
        };
        r.map(drop)
    }

    fn syncfs(&self, fd: i32) -> SysResult<()> {
        plain(libc::SYS_syncfs, args(&[fd as u64])).map(drop)
    }

    #[allow(unsafe_code)]
    fn name_to_handle(&self, fd: i32, room: u32, fid: bool) -> SysResult<FileHandle> {
        const AT_HANDLE_FID: u64 = 0x200;
        let mut handle = [0u8; 8 + 128];
        handle[..4].copy_from_slice(&room.min(128).to_ne_bytes());
        let mut mount = [0u8; 8];
        let empty = c"";
        let flags = libc::AT_EMPTY_PATH as u64 | if fid { AT_HANDLE_FID } else { 0 };
        // SAFETY: the empty path is a NUL-terminated string, the handle a `file_handle` header
        // with room for the 128 bytes it names at most, and the mount ID room for 8 bytes, all
        // on this stack and borrowed for the call.
        let r = unsafe {
            call(
                libc::SYS_name_to_handle_at,
                args(&[
                    fd as u64,
                    empty.as_ptr() as u64,
                    handle.as_mut_ptr() as u64,
                    mount.as_mut_ptr() as u64,
                    flags,
                ]),
            )
        };
        let size = u32::from_ne_bytes([handle[0], handle[1], handle[2], handle[3]]);
        let kind = i32::from_ne_bytes([handle[4], handle[5], handle[6], handle[7]]);
        match r {
            Ok(_) => Ok(FileHandle {
                kind,
                size,
                bytes: handle[8..8 + (size as usize).min(128)].to_vec(),
                overflow: false,
            }),
            Err(e) if e == Errno::EOVERFLOW => Ok(FileHandle {
                kind,
                size,
                bytes: Vec::new(),
                overflow: true,
            }),
            Err(e) => Err(e),
        }
    }
}

/// The sentry's own link of its descriptor `fd`, through which a path call reaches the
/// descriptor's object.
fn fd_link(fd: i32) -> SysResult<std::ffi::CString> {
    cpath(format!("/proc/self/fd/{fd}").as_bytes())
}

/// The pointer and length of a buffer a call fills: none for an empty one, which asks a length.
fn room_of(buf: &mut [u8]) -> (u64, u64) {
    if buf.is_empty() {
        (0, 0)
    } else {
        (buf.as_mut_ptr() as u64, buf.len() as u64)
    }
}

impl OwnIdentity for LinuxHost {
    /// Wears the sentry's own identity for `f`, then the identity the thread wore. A thread that
    /// cannot take its tenant's identity back would serve the next call as the sentry: the
    /// sentry stops.
    fn as_own(&self, f: &mut dyn FnMut() -> SysResult<()>) -> SysResult<()> {
        let worn = WORN.with(|w| w.borrow().clone());
        self.wear(None)?;
        let answer = f();
        if let Some(id) = worn
            && self.wear(Some(&id)).is_err()
            && self.wear(Some(&id)).is_err()
        {
            std::panic::panic_any("a thread could not wear its tenant's identity again".to_owned());
        }
        answer
    }
}

impl HostSignals for LinuxHost {
    #[allow(unsafe_code)]
    fn async_prepare(&self) -> SysResult<()> {
        let mask: u64 = (1 << (SIG_TIMER - 1)) | (1 << (SIG_IO - 1)) | (1 << (libc::SIGIO - 1));
        // SAFETY: the mask is one 64-bit word on this stack, borrowed for both calls.
        unsafe {
            call(
                libc::SYS_rt_sigprocmask,
                args(&[libc::SIG_BLOCK as u64, &mask as *const u64 as u64, 0, 8]),
            )
        }?;
        // SAFETY: as above.
        let fd = unsafe {
            call(
                libc::SYS_signalfd4,
                args(&[
                    u64::MAX,
                    &mask as *const u64 as u64,
                    8,
                    (libc::SFD_CLOEXEC | libc::SFD_NONBLOCK) as u64,
                ]),
            )
        }?;
        self.signalfd.store(fd as i32, Ordering::SeqCst);
        Ok(())
    }

    fn async_poll(&self, timeout_ns: Option<u64>) -> SysResult<bool> {
        let fd = self.signalfd.load(Ordering::SeqCst);
        if fd < 0 {
            return Err(Errno::EBADF);
        }
        let mut set = [PollEntry {
            fd,
            events: agentrun_sentry_kernel::platform::POLLIN,
            revents: 0,
        }];
        Ok(self.poll(&mut set, timeout_ns)? > 0)
    }

    /// `F_SETOWN_EX` naming the sentry's process and `F_SETSIG` 62, then `O_ASYNC` in the
    /// status; a disarm clears `O_ASYNC` alone. Every thread blocks 62, so the guest kernel's
    /// signal waits on the process for the watcher's signalfd.
    fn async_arm(&self, fd: i32, on: bool) -> SysResult<()> {
        arm_async(fd, self.pid, on)
    }

    fn async_take(&self, out: &mut HostEvents) -> SysResult<()> {
        read_async(self.signalfd.load(Ordering::SeqCst), out)
    }

    #[allow(unsafe_code)]
    fn timer_create(&self, clock_id: i32, key: u64) -> SysResult<i32> {
        // `struct sigevent`: the value, the signal, the notification (`SIGEV_SIGNAL`: the
        // process; every thread blocks the signal and the watcher reads it from its signalfd).
        let mut ev = [0u64; 8];
        ev[0] = key;
        ev[1] = SIG_TIMER as u32 as u64;
        let mut id = 0i32;
        // SAFETY: the event is 64 bytes on this stack and the ID one `int`, both borrowed for the
        // call.
        unsafe {
            call(
                libc::SYS_timer_create,
                args(&[
                    clock_id as u64,
                    ev.as_mut_ptr() as u64,
                    &mut id as *mut i32 as u64,
                ]),
            )
        }?;
        // A timer on a thread's CPU clock stops thread reuse: a reused thread would carry it.
        if let Some(base) = thread_clock_base(clock_id) {
            self.reuse.store(false, Ordering::Relaxed);
            self.pool.stop_reuse();
            THREAD_TIMERS
                .lock()
                .get_or_insert_with(HashMap::new)
                .insert(id, base);
        }
        Ok(id)
    }

    #[allow(unsafe_code)]
    fn timer_settime(&self, id: i32, flags: u32, new: [i64; 4]) -> SysResult<[i64; 4]> {
        let base = THREAD_TIMERS
            .lock()
            .as_ref()
            .and_then(|m| m.get(&id).copied());
        let new = match base {
            Some(b) if flags & 1 != 0 => shift_value(new, b),
            _ => new,
        };
        let mut old = [0i64; 4];
        // SAFETY: both arrays are `struct itimerspec`s borrowed for the call.
        unsafe {
            call(
                libc::SYS_timer_settime,
                args(&[
                    id as u64,
                    u64::from(flags),
                    new.as_ptr() as u64,
                    old.as_mut_ptr() as u64,
                ]),
            )
        }?;
        Ok(old)
    }

    #[allow(unsafe_code)]
    fn timer_gettime(&self, id: i32) -> SysResult<[i64; 4]> {
        let mut cur = [0i64; 4];
        // SAFETY: the array is a `struct itimerspec` borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_timer_gettime,
                args(&[id as u64, cur.as_mut_ptr() as u64]),
            )
        }?;
        Ok(cur)
    }

    fn timer_delete(&self, id: i32) {
        let _ = plain(libc::SYS_timer_delete, args(&[id as u64]));
        if let Some(m) = THREAD_TIMERS.lock().as_mut() {
            m.remove(&id);
        }
    }

    #[allow(unsafe_code)]
    fn clock_getres(&self, clock_id: i32) -> SysResult<(i64, i64)> {
        let mut ts = [0i64; 2];
        // SAFETY: the array is a `timespec` borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_clock_getres,
                args(&[clock_id as u64, ts.as_mut_ptr() as u64]),
            )
        }?;
        Ok((ts[0], ts[1]))
    }

    #[allow(unsafe_code)]
    fn adjtimex(&self, record: &mut [u8; 208]) -> SysResult<i32> {
        // SAFETY: the record is the 208-byte `struct timex`, borrowed mutably for the call.
        unsafe { call(libc::SYS_adjtimex, args(&[record.as_mut_ptr() as u64])) }.map(|s| s as i32)
    }

    #[allow(unsafe_code)]
    fn timerfd_gettime(&self, fd: i32) -> SysResult<[i64; 4]> {
        let mut cur = [0i64; 4];
        // SAFETY: the array is a `struct itimerspec` borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_timerfd_gettime,
                args(&[fd as u64, cur.as_mut_ptr() as u64]),
            )
        }?;
        Ok(cur)
    }
}

#[cfg(test)]
#[path = "host.test.rs"]
mod tests;
