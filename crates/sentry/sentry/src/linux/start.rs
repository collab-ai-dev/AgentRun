//! The start, in its order: the panic hook and the clock source; the log and the signals; the
//! checks; the barrier; the close of unnamed descriptors; the console and the binds; the maker;
//! the cgroup and the sysfs trees; the limits; the confinement's first steps and the waiter's
//! fork; the device and the spare space; the executable ranges; the rest of the confinement; the
//! host and the view; the probe; the descriptor room; process 1 and the start record; the filter;
//! the watchdog and the sweep's timer; the control channel and the program.

use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agentrun_aspace_sys::device::{self, Device, Via};
use agentrun_aspace_sys::request::REVISION;
use agentrun_sentry_kernel::fs::LauncherBind;
use agentrun_sentry_kernel::log::{Level, Limit, LogSink, Value};
use agentrun_sentry_kernel::platform::{Errno, FileIdentity, Host};
use agentrun_sentry_kernel::{Kernel, KernelConfig, SpawnRequest};

use super::confine::{self, Copy, Rule};
use super::host::{HostParts, Identity, LinuxHost};
use super::platform::{FdOut, LinuxPlatform, MemoryFiles, Pause, StderrOut};
use super::sys::{self, args, plain};
use crate::backend::{Console, KernelBackend, check_period};
use crate::cli::{BindSource, Options, WatchdogAction};
use crate::control::Broadcast;
use crate::control::server::Server;
use crate::endwait::{EndWait, Events, Wake};
use crate::error::{Error, start, sys as sys_error};
use crate::filter;
use crate::log::{Log, wall_clock};
use crate::plan::{self, Beneath, CopyKind, Identity as Who, PROC_ENTRIES, SENTRY_ID};
use crate::watch::MemoryWatch;
use crate::watchdog::{DEFAULT_BOUND, Watchdog};

/// The log every thread and the panic hook write through.
static LOG: OnceLock<Arc<Log>> = OnceLock::new();
/// The sentry's own process ID, read once for the fault handler.
static PID: OnceLock<i32> = OnceLock::new();
/// The image's base (its first mapping), for a fault's offset; the start of the text where the
/// image's headers do not read.
static BASE: OnceLock<u64> = OnceLock::new();

/// The log, for the fault handler.
pub fn log() -> Option<&'static Arc<Log>> {
    LOG.get()
}

/// Keeps the log, and reads the image (its base and its unwind tables), for the panic hook and
/// the fault handler, which may read neither for the first time.
pub fn keep_log(log: &Arc<Log>) {
    let _ = LOG.set(Arc::clone(log));
    if let Some(image) = super::frames::image() {
        let _ = BASE.set(image.base);
    }
}

/// The image's base, for a fault's offset.
pub fn base() -> u64 {
    BASE.get().copied().unwrap_or(0)
}

/// The sentry's own process ID, once the start has read it (0 before).
pub fn pid() -> i32 {
    PID.get().copied().unwrap_or(0)
}

/// The sentry's threads now.
pub fn threads() -> usize {
    sys::read_file(-100, b"/proc/self/status", 1 << 16)
        .ok()
        .and_then(|t| {
            String::from_utf8_lossy(&t)
                .lines()
                .find_map(|l| l.strip_prefix("Threads:").map(|v| v.trim().parse().ok()))
                .flatten()
        })
        .unwrap_or(0)
}

fn fail(what: &str) -> impl FnOnce(Errno) -> Error + '_ {
    move |e| sys_error(what, e.0)
}

/// A bind as the start collects it.
#[derive(Debug)]
struct Collected {
    fd: i32,
    file: Option<Vec<u8>>,
    dest: Vec<u8>,
    flags: Option<crate::cli::BindFlags>,
}

/// Runs the sentry; answers its exit status. A start failure logs `start failed` and answers 1.
pub fn run(o: &Options) -> i32 {
    // 1. The clock source, before any clock read.
    let vdso = settle_clock();
    // 2. The log, the umask, the signals, the process ID.
    let log = Arc::new(make_log(o.log_fd));
    keep_log(&log);
    install_panic_hook();
    let started = start_sentry(o, &log, vdso);
    // A measurement build leaves its record of wake arrivals whether the start held or failed.
    report_wake_arrivals();
    match started {
        Ok(code) => code,
        Err(e) => {
            log.write(
                Level::Error,
                Limit::None,
                "start failed",
                &[("message", Value::Str(&e.message()))],
            );
            1
        }
    }
}

/// Opens the file `AGENTRUN_SENTRY_LOCK_ORDER_LOG` names (create, append) and makes it the sink
/// of the lock-order record's lines.
#[cfg(feature = "lock-order")]
fn open_lock_order_log() {
    use std::io::Write;
    let Some(path) = std::env::var_os("AGENTRUN_SENTRY_LOCK_ORDER_LOG") else {
        return;
    };
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        return;
    };
    let file = parking_lot::Mutex::new(file);
    agentrun_sentry_kernel::lockorder::set_log(Box::new(move |line| {
        let mut file = file.lock();
        let _ = writeln!(file, "{line}");
        let _ = file.flush();
    }));
}

#[cfg(not(feature = "lock-order"))]
fn open_lock_order_log() {}

/// The file of the record of wake arrivals, written once the application has gone.
#[cfg(feature = "futex-histogram")]
static WAKE_LOG: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();

/// Opens the file `AGENTRUN_SENTRY_FUTEX_WAKE_LOG` names (create, append), never the
/// application's output, which a benchmark reads.
#[cfg(feature = "futex-histogram")]
fn open_wake_log() {
    let Some(path) = std::env::var_os("AGENTRUN_SENTRY_FUTEX_WAKE_LOG") else {
        return;
    };
    if let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = WAKE_LOG.set(file);
    }
}

#[cfg(not(feature = "futex-histogram"))]
fn open_wake_log() {}

/// Writes the record of when queued waiters' wakes arrived.
#[cfg(feature = "futex-histogram")]
fn report_wake_arrivals() {
    use std::io::Write;
    if let Some(mut file) = WAKE_LOG.get() {
        let _ = file.write_all(agentrun_sentry_kernel::futex::histogram::report().as_bytes());
    }
}

#[cfg(not(feature = "futex-histogram"))]
fn report_wake_arrivals() {}

fn make_log(log_fd: Option<i32>) -> Log {
    let json = log_fd.map(|fd| {
        let _ = sys::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC as u64);
        if sys::fstat(fd).is_ok_and(|s| s.st_mode & libc::S_IFMT == libc::S_IFIFO)
            && let Ok(fl) = sys::fcntl(fd, libc::F_GETFL, 0)
        {
            let _ = sys::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK as u64);
        }
        Box::new(FdOut(fd)) as Box<dyn crate::log::Out>
    });
    Log::new(json, Box::new(StderrOut), wall_clock)
}

/// The panic hook: a `panic` record with its place and the thread's return addresses, then
/// `_exit(134)`.
///
/// The process ends here, before the stack unwinds: no destructor sees state that the panic left
/// half changed, and no other thread takes a lock over it. So nothing in the sentry catches a
/// panic. The record goes to the node's operator: a panic's text names no byte of a tenant.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let message = info.to_string();
        let frames = super::frames::panic_frames();
        let (file, line) = info
            .location()
            .map_or(("", 0), |place| (place.file(), place.line()));
        if let Some(log) = LOG.get() {
            log.write(
                Level::Error,
                Limit::None,
                "panic",
                &[
                    ("message", Value::Str(&message)),
                    ("file", Value::Str(file)),
                    ("line", Value::Uint(u64::from(line))),
                    ("tid", Value::Int(i64::from(sys::gettid()))),
                    ("frames", Value::Str(&frames)),
                ],
            );
        }
        super::waiter::exit(134);
    }));
}

/// The clock source: the sentry's own `[vdso]`; where there is none or it crosses a 4 GiB
/// boundary, the auxiliary vector's `AT_SYSINFO_EHDR` becomes `AT_IGNORE` so the C library makes
/// raw clock calls. Answers the range the filter's rule takes.
fn settle_clock() -> Option<(u64, u64)> {
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let vdso = plan::vdso_range(&plan::parse_maps(&maps));
    if crate::filter::sentry::vdso_rule_range(vdso).is_none() {
        super::platform::ignore_vdso();
        return None;
    }
    vdso
}

fn start_sentry(o: &Options, log: &Arc<Log>, vdso: Option<(u64, u64)>) -> Result<i32, Error> {
    #[allow(unsafe_code)]
    // SAFETY: `umask` changes the process's mask and touches no memory.
    unsafe {
        libc::umask(0);
    }
    super::platform::start_signals(o.console_fd.is_some());
    let pid = plain(libc::SYS_getpid, [0; 6]).map_err(fail("getpid"))? as i32;
    let _ = PID.set(pid);
    // The first thread's stack bounds, while the C library may still make the calls it finds
    // them by: the filter refuses them later.
    super::frames::record_stack();
    super::platform::install_fault_handlers();
    // 3. The options that need --confine, and the one user's identity.
    o.check()?;
    // 4. The indirect branch barrier, with one thread and no child.
    if o.indirect_branch_barrier {
        sys::prctl(53, 1, 8).map_err(|e| {
            start(format!(
                "the kernel refused the indirect branch barrier: errno {}",
                e.0
            ))
        })?;
    }
    // 5. Every descriptor no argument names is closed.
    let mut named = o.named_fds();
    named.extend(o.log_fd);
    for (lo, hi) in plan::close_gaps(&named) {
        plain(436, args(&[u64::from(lo), u64::from(hi), 0])).map_err(fail("close_range"))?;
    }
    // After the sweep above, which would close their numbers, and before the confinement, which
    // takes their paths away.
    open_lock_order_log();
    open_wake_log();
    // 6. The console and the binds.
    if let Some(console) = o.console_fd {
        let _ = plain(libc::SYS_setsid, [0; 6]);
        plain(libc::SYS_ioctl, args(&[console as u64, sys::TIOCSCTTY, 0]))
            .map_err(fail("TIOCSCTTY"))?;
    }
    let binds = collect_binds(o)?;
    if binds.is_empty() {
        return Err(start("no bind of the view"));
    }
    // 7. The maker: the launcher's, or the sentry's own broker.
    let maker = match o.netns_factory_fd {
        Some(fd) => Some(fd),
        None => Some(
            super::broker::start_broker(o.userns_fd, o.features.network_namespaces)
                .map_err(fail("the broker"))?,
        ),
    };
    // 8. The cgroup and the sysfs trees, while the guest's root is reachable.
    let cgroup = super::platform::open_cgroup();
    let sysfs_named: Vec<(bool, i32)> = [
        (true, &b"/sys/devices/system/cpu"[..]),
        (false, b"/sys/devices/system/node"),
    ]
    .iter()
    .filter_map(|&(cpu, p)| {
        sys::openat2(
            -100,
            p,
            (libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64,
            0,
            0,
        )
        .ok()
        .map(|fd| (cpu, fd))
    })
    .collect();
    let sysfs: Vec<i32> = sysfs_named.iter().map(|&(_, fd)| fd).collect();
    // The descriptors the host keeps of the trees: the originals, or their confined copies.
    let mut kept_sysfs: Vec<(bool, i32)> = sysfs_named.clone();
    // 9. The launcher's limits, then the sentry's own raised.
    let rlimits = launcher_rlimits();
    raise_limits();
    let who = Who::of(o.tenant_user.as_ref());
    // 10. The confinement's first steps and the waiter.
    let mut copies: Vec<Copy> = Vec::new();
    let mut pipe = None;
    if let Some(_dir) = &o.confine {
        if o.userns_fd.is_none() {
            confine::ping(who.ping_group())?;
        }
        confine::map_count()?;
        for b in &binds {
            let kind = match &b.file {
                Some(_) => CopyKind::File(b.flags.unwrap_or_default()),
                None => CopyKind::Directory(b.flags),
            };
            copies.push(Copy {
                fd: confine::copy(b.fd, b.file.as_deref(), kind)?,
                kind,
                file: b.file.clone(),
            });
        }
        for fd in cgroup.iter().chain(sysfs.iter()) {
            copies.push(Copy {
                fd: confine::copy(*fd, None, CopyKind::ReadTree)?,
                kind: CopyKind::ReadTree,
                file: None,
            });
        }
        if let Some(bp) = o.bind_point_fd {
            copies.push(Copy {
                fd: confine::copy(bp, None, CopyKind::BindPoint)?,
                kind: CopyKind::BindPoint,
                file: None,
            });
        }
        let waiter_log = Arc::clone(log);
        let log_fd = o.log_fd;
        pipe = Some(confine::namespaces_and_fork(move |child, pipe| {
            super::waiter::run(child, pipe, &waiter_log, log_fd)
        })?);
    }
    // 11. The device: revision 30, then the spare space.
    let device = match o.aspace_fd {
        Some(fd) => {
            #[allow(unsafe_code)]
            // SAFETY: the launcher passed this descriptor for the sentry alone.
            let owned = unsafe { OwnedFd::from_raw_fd(fd) };
            Device::from_fd(owned)
        }
        None => Device::open().map_err(fail("open /dev/aspace"))?,
    };
    let revision = device.revision().map_err(fail("REVISION"))?;
    if revision != REVISION {
        return Err(start(format!(
            "the switcher answers revision {revision}, not {REVISION}"
        )));
    }
    let (spare, _) = device.create(None).map_err(|e| {
        if e == Errno::EOPNOTSUPP {
            start("the switcher refused CREATE: boot it with ia32_emulation=off")
        } else {
            sys_error("CREATE", e.0)
        }
    })?;
    // 12. The executable ranges and the text range.
    let maps = sys::read_file(-100, b"/proc/self/maps", 1 << 20).map_err(fail("maps"))?;
    let parsed = plan::parse_maps(&String::from_utf8_lossy(&maps));
    let ranges = plan::exec_ranges(&parsed);
    let text = plan::text_range(&ranges, run as fn(&Options) -> i32 as usize as u64);
    let _ = BASE.set(text.map_or(0, |t| t.0));
    // 13. The rest of the confinement.
    let mut launcher_binds = Vec::new();
    let mut mount_ns = None;
    let launcher_uid;
    let mut cgroup = cgroup;
    let mut bind_point = o.bind_point_fd;
    if let Some(dir) = &o.confine {
        confine::empty_root(dir, &copies)?;
        let n = binds.len();
        let (mut writable, mut reads, mut files) = (Vec::new(), Vec::new(), Vec::new());
        let originals: Vec<i32> = cgroup.iter().chain(sysfs.iter()).copied().collect();
        for (i, c) in copies.iter().enumerate() {
            let place = confine::place_of(i, c);
            match (binds.get(i), c.kind) {
                (Some(b), CopyKind::File(_)) => {
                    let dir = reopen(format!("/file/{i}").as_bytes(), false)?;
                    let file = reopen(&place, true)?;
                    launcher_binds.push(launcher_bind(dir, file, b)?);
                    files.push(file);
                }
                (Some(b), _) => {
                    let fd = reopen(&place, false)?;
                    launcher_binds.push(launcher_bind(fd, fd, b)?);
                    writable.push(fd);
                }
                (None, CopyKind::BindPoint) => {
                    let fd = reopen(&place, false)?;
                    bind_point = Some(fd);
                    writable.push(fd);
                }
                (None, _) => {
                    let fd = reopen(&place, false)?;
                    if i == n && cgroup.is_some() {
                        cgroup = Some(fd);
                    } else if let Some(k) = i
                        .checked_sub(n + usize::from(cgroup.is_some()))
                        .and_then(|at| kept_sysfs.get_mut(at))
                    {
                        k.1 = fd;
                    }
                    reads.push(fd);
                }
            }
        }
        if files.len() > 64 {
            return Err(start("more than 64 binds of one file"));
        }
        drop(copies);
        for fd in binds
            .iter()
            .map(|b| b.fd)
            .chain(originals)
            .chain(o.bind_point_fd)
        {
            let _ = sys::close(fd);
        }
        mount_ns = Some(confine::scratch_and_seal()?);
        let p = who.plan(o.userns_fd.is_some());
        confine::identity(&p, o.userns_fd)?;
        launcher_uid = confine::launcher_uid(o.userns_fd.is_some(), who.uid())?;
        if let Some(fd) = o.userns_fd {
            let _ = sys::close(fd);
        }
        confine::parent_death(pipe.unwrap_or(-1))?;
        let rules = landlock_rules(&writable, &reads, &files)?;
        confine::landlock(!o.no_landlock_file_rules, &rules)?;
    } else {
        for b in &binds {
            launcher_binds.push(launcher_bind(b.fd, b.fd, b)?);
        }
        launcher_uid = plain(libc::SYS_getuid, [0; 6]).map_or(0, |u| u as u32);
    }
    // 14. The host, which reads the identity the thread holds now and the process ID: a confined
    // sentry runs as the child of its own PID namespace, so the ID is read again here.
    let identity = own_identity(&who)?;
    let pid = plain(libc::SYS_getpid, [0; 6]).map_err(fail("getpid"))? as i32;
    let host = LinuxHost::new(HostParts {
        device,
        spare,
        text,
        ranges: ranges.clone(),
        rlimits,
        identity,
        pid,
        binds: launcher_binds,
        maker: maker.map(|m| {
            #[allow(unsafe_code)]
            // SAFETY: the maker's channel is the sentry's alone from here on.
            unsafe {
                OwnedFd::from_raw_fd(m)
            }
        }),
        mount_ns,
        sys_trees: sys_trees(&kept_sysfs, cgroup),
    })
    .map_err(fail("PLACEHOLDER"))?;
    // 15. The probe of a throwaway space.
    probe(&host)?;
    // 16. Room for 1,024 descriptor numbers.
    let any = host.shared().spare.as_raw_fd();
    let host_dyn: Arc<dyn Host> = host.clone();
    let room =
        agentrun_sentry_kernel::fs::take_room(&*host_dyn, any).map_err(fail("descriptor room"))?;
    // The sentry's own broker started beside all of this; nothing runs before it serves.
    if o.netns_factory_fd.is_none() {
        host.maker.ready().map_err(fail("the broker"))?;
    }
    // 17. Process 1, the UTS names, the start record.
    let kernel = Kernel::new(
        Arc::clone(&host_dyn),
        KernelConfig {
            log: log.clone() as Arc<dyn LogSink>,
            guest_record_locks: !o.no_guest_record_locks,
            features: o.features,
        },
    )
    .map_err(fail("the kernel"))?;
    set_names(&kernel, o);
    let mode = if o.exec.is_some() { "exec" } else { "control" };
    log.write(
        Level::Info,
        Limit::None,
        "start",
        &[
            ("version", Value::Str(env!("CARGO_PKG_VERSION"))),
            ("revision", Value::Uint(u64::from(revision))),
            (
                "build_id",
                Value::Str(super::frames::image().map_or("", |i| i.build_id.as_str())),
            ),
            ("base", Value::Uint(base())),
            ("mode", Value::Str(mode)),
            ("descriptor_room", Value::Uint(u64::from(room))),
        ],
    );
    // 18. The filter, on every thread at once.
    let program = filter::sentry::program(
        text.ok_or_else(|| start("the sentry's text range is not in its maps"))?,
        vdso,
        &o.features,
        filter::sentry::REFUSE,
    )
    .map_err(|e| start(format!("the filter does not fit: {e:?}")))?;
    super::seccomp::install(&program, super::seccomp::TSYNC)
        .map_err(|e| start(format!("the filter could not be installed: errno {}", e.0)))?;
    // 19. The watchdog and the sweep's timer.
    let bound = o
        .watchdog
        .map_or(DEFAULT_BOUND, |s| Duration::from_secs(u64::from(s)));
    let watchdog = Arc::new(Watchdog::new(bound));
    let timer = kernel.exec.sweep.start(&*host_dyn).ok();
    // 20. The control channel and the program.
    let wake_fd = host_dyn.eventfd(0, false).map_err(fail("eventfd"))?;
    let broadcast = Arc::new(Broadcast::default());
    let events = Events::new(Some(Arc::clone(&broadcast)), Box::new(WakeFd(wake_fd)));
    kernel.add_listener(events.clone());
    let early_off = Arc::new(AtomicBool::new(false));
    let platform = Arc::new(LinuxPlatform::new(Arc::clone(&host), bind_point));
    let backend = Arc::new(KernelBackend {
        kernel: Arc::clone(&kernel),
        events: Arc::clone(&events),
        broadcast: Arc::clone(&broadcast),
        log: Arc::clone(log),
        watchdog: Arc::clone(&watchdog),
        platform,
        early_off: Arc::clone(&early_off),
        ended_space: parking_lot::Mutex::new(None),
        console: Console::new(o.console_fd.and_then(super::platform::device_of)),
    });
    let server = Server::new(
        backend.clone(),
        Arc::clone(&broadcast),
        log.clone(),
        launcher_uid,
    );
    if o.watchdog.is_some() {
        start_watchdog(
            Arc::clone(&backend),
            Arc::clone(&server.requests),
            o.watchdog_action,
            bound,
        );
    }
    let sweep = {
        let k = Arc::clone(&kernel);
        move || {
            let now = agentrun_sentry_kernel::platform::monotonic_ns(&**k.host());
            k.exec.sweep.run(&k, now);
        }
    };
    let end = EndWait {
        wake: wake_fd,
        timer: timer.filter(|&t| t >= 0),
    };
    let waits = Pause(Arc::clone(&host_dyn));
    match &o.exec {
        Some(program) => {
            if let Some(fd) = o.control_fd {
                start_memory_watch(cgroup, &backend, log, &early_off);
                serve_side(fd, server, log);
            }
            // The program runs before its pid is known here, and may end first.
            events.expect_first();
            let pid = spawn_program(&kernel, o, program)?;
            events.set_first(pid);
            let mut sweep = sweep;
            end.wait(&waits, &mut sweep);
            Ok(events.code().unwrap_or(1))
        }
        None => {
            let Some(fd) = o.control_fd else {
                return Ok(0);
            };
            start_memory_watch(cgroup, &backend, log, &early_off);
            if let Some(console) = o.console_fd {
                start_console_follower(console, &backend, log);
            }
            let mut sweep = sweep;
            let ended = Arc::clone(&events);
            let end_thread = crate::spawn::spawn(crate::endwait::STACK, move || {
                end.wait(&waits, &mut sweep);
                let code = ended.code().unwrap_or(0);
                if let Some(l) = LOG.get() {
                    l.write(
                        Level::Info,
                        Limit::None,
                        "end",
                        &[("code", Value::Int(i64::from(code)))],
                    );
                }
                super::waiter::exit(code)
            });
            if end_thread.is_err() {
                return Err(start("the end-wait thread could not start"));
            }
            let listener = listener(fd);
            let ended = server.serve(&listener);
            log.write(
                Level::Error,
                Limit::None,
                "control channel ended",
                &[("error", Value::Int(i64::from(ended.errno)))],
            );
            Ok(1)
        }
    }
}

/// The eventfd the end's reporter writes.
#[derive(Debug)]
struct WakeFd(i32);

impl Wake for WakeFd {
    fn wake(&self) {
        let _ = sys::write(self.0, &1u64.to_ne_bytes());
    }
}

fn listener(fd: i32) -> UnixListener {
    #[allow(unsafe_code)]
    // SAFETY: the launcher passed this listening socket for the sentry alone.
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    UnixListener::from(owned)
}

/// Each `--bind-fd` in the order given, then each `--bind`, opened now; then the file binds.
fn collect_binds(o: &Options) -> Result<Vec<Collected>, Error> {
    let mut out = Vec::new();
    for b in o
        .binds
        .iter()
        .filter(|b| matches!(b.source, BindSource::Fd(_)))
    {
        if let BindSource::Fd(fd) = b.source {
            out.push(Collected {
                fd,
                file: None,
                dest: b.dest.clone(),
                flags: b.flags,
            });
        }
    }
    for b in &o.binds {
        if let BindSource::Path(src) = &b.source {
            let fd = sys::openat2(
                -100,
                src,
                (libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64,
                0,
                0,
            )
            .map_err(fail("open a bind"))?;
            out.push(Collected {
                fd,
                file: None,
                dest: b.dest.clone(),
                flags: b.flags,
            });
        }
    }
    for b in &o.binds {
        if let BindSource::File { fd, name } = &b.source {
            out.push(Collected {
                fd: *fd,
                file: Some(name.clone()),
                dest: b.dest.clone(),
                flags: b.flags,
            });
        }
    }
    Ok(out)
}

/// Reopens a copy where it hangs now: a directory, or the file of a one-file directory.
fn reopen(place: &[u8], file: bool) -> Result<i32, Error> {
    let flags = if file {
        libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC
    } else {
        libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC
    };
    sys::openat2(-100, place, flags as u64, 0, 0).map_err(fail("reopen a copy"))
}

/// The view's record of a bind: its root (for a bind of one file, the file's directory) and its
/// flags, computed once from `statfs` of what the sentry holds of the bind itself.
fn launcher_bind(root: i32, stat_fd: i32, b: &Collected) -> Result<LauncherBind, Error> {
    let fs = sys::fstatfs(stat_fd).map_err(fail("statfs of a bind"))?;
    let flags = plan::view_flags(fs.f_flags as u64, b.flags);
    Ok(LauncherBind {
        path: b.dest.clone(),
        root,
        file: b.file.clone(),
        flags,
        fs_type: super::platform::fs_name(fs.f_type).as_bytes().to_vec(),
        // No mount call named a source: the tables show the filesystem type, as Linux does.
        source: Vec::new(),
    })
}

/// The Landlock rules: each bind copy of a directory, the scratch tmpfs and the bind point
/// writable; `/proc/self` and the listed `/proc` paths the guest has; the read trees; each
/// one-file copy.
fn landlock_rules(writable: &[i32], reads: &[i32], files: &[i32]) -> Result<Vec<Rule>, Error> {
    let mut rules: Vec<Rule> = writable
        .iter()
        .map(|&fd| Rule {
            fd,
            beneath: Beneath::Writable,
        })
        .collect();
    let mut add = |path: Vec<u8>, beneath: Beneath| -> Result<(), Error> {
        let found = if beneath == Beneath::ProcSelf {
            confine::rule_fd_followed(&path)?
        } else {
            confine::rule_fd(&path)?
        };
        if let Some((fd, dir)) = found {
            let beneath = match beneath {
                Beneath::ProcEntry { .. } => Beneath::ProcEntry { dir },
                b => b,
            };
            rules.push(Rule { fd, beneath });
        }
        Ok(())
    };
    add(b"/scratch".to_vec(), Beneath::Writable)?;
    add(b"/proc/self".to_vec(), Beneath::ProcSelf)?;
    for e in PROC_ENTRIES {
        add(
            format!("/proc/{e}").into_bytes(),
            Beneath::ProcEntry { dir: false },
        )?;
    }
    rules.extend(reads.iter().map(|&fd| Rule {
        fd,
        beneath: Beneath::ReadTree,
    }));
    rules.extend(files.iter().map(|&fd| Rule {
        fd,
        beneath: Beneath::OneFile,
    }));
    Ok(rules)
}

/// The sentry's own file identity, read from the thread now.
fn own_identity(who: &Who) -> Result<Identity, Error> {
    let uid = plain(libc::SYS_setfsuid, args(&[u64::from(u32::MAX)])).map_or(0, |u| u as u32);
    let gid = plain(libc::SYS_setfsgid, args(&[u64::from(u32::MAX)])).map_or(0, |g| g as u32);
    let (effective, permitted, _) = super::host::capget().map_err(fail("capget"))?;
    let own = FileIdentity {
        fsuid: uid,
        fsgid: gid,
        groups: Vec::new(),
        caps: effective & plan::EFFECTIVE,
    };
    let one_user = match who {
        Who::Own => None,
        Who::OneUser(t) => Some(FileIdentity {
            fsuid: t.uid,
            fsgid: t.gid,
            groups: t.groups.clone(),
            caps: 0,
        }),
    };
    let _ = SENTRY_ID;
    Ok(Identity {
        own,
        caps: permitted & plan::EFFECTIVE,
        one_user,
    })
}

/// Step 15: `IO`, `SET_EXE`, `ATOMIC`, `HANDLE` and `PATH_STATX` on a throwaway space; `ENOTTY`
/// from any stops the start.
fn probe(host: &LinuxHost) -> Result<(), Error> {
    let space = host.create_probe().map_err(fail("CREATE"))?;
    let fd = space.as_fd();
    let checks: [(&str, Result<(), Errno>); 5] = [
        (
            "IO",
            device::io_file(Via::Ioctl(fd), 1, -1, &[], 0).map(drop),
        ),
        ("SET_EXE", device::set_exe(fd, -1)),
        (
            "ATOMIC",
            device::atomic(Via::Ioctl(fd), 0, device::AtomicOp::Add(0)).map(drop),
        ),
        ("HANDLE", device::handle(fd).map(drop)),
        (
            "PATH_STATX",
            device::path_statx(Via::Ioctl(fd), -1, c"", 0, 0, 0x7ff, &mut [0u8; 256]),
        ),
    ];
    for (name, r) in checks {
        if r == Err(Errno::ENOTTY) {
            return Err(start(format!("the switcher has no {name} request")));
        }
    }
    Ok(())
}

/// The launcher's 16 limits for its tenants.
fn launcher_rlimits() -> [(u64, u64); 16] {
    std::array::from_fn(|r| confine::get_rlimit(r as u32).unwrap_or((u64::MAX, u64::MAX)))
}

/// The sentry's own limits: it holds the real descriptors, files and timers of every process.
fn raise_limits() {
    let nr_open = sys::read_file(-100, b"/proc/sys/fs/nr_open", 64)
        .ok()
        .and_then(|t| String::from_utf8_lossy(&t).trim().parse::<u64>().ok());
    if let Ok((_, hard)) = confine::get_rlimit(sys::RLIMIT_NOFILE) {
        let want = nr_open.map_or(hard, |n| n.max(hard));
        if confine::set_rlimit(sys::RLIMIT_NOFILE, want, want).is_err() {
            let _ = confine::set_rlimit(sys::RLIMIT_NOFILE, hard, hard);
        }
    }
    for r in [sys::RLIMIT_FSIZE, sys::RLIMIT_SIGPENDING] {
        if let Ok((_, hard)) = confine::get_rlimit(r) {
            let _ = confine::set_rlimit(r, hard, hard);
        }
    }
}

/// The first UTS names: the options', else the guest's `uname`.
fn set_names(kernel: &Kernel, o: &Options) {
    let (mut host, mut domain) = super::platform::uname();
    if let Some(h) = &o.hostname {
        host = h.clone();
    }
    if let Some(d) = &o.domainname {
        domain = d.clone();
    }
    *kernel.pseudo.names.lock() = (host, domain);
}

/// The program of `--exec`: copies of the sentry's standard streams at 0 to 2, its own
/// environment, a new session, the user of `--uid` and `--gid` or of `--tenant-user`.
fn spawn_program(kernel: &Arc<Kernel>, o: &Options, program: &[Vec<u8>]) -> Result<i32, Error> {
    let host = kernel.host();
    let mut attached = Vec::new();
    for target in 0..3 {
        let copy = sys::fcntl(target, libc::F_DUPFD_CLOEXEC, 3).map_err(fail("dup a stream"))?;
        let (status, kind) = super::platform::describe(copy as i32, false);
        attached.push(agentrun_sentry_kernel::fs::Attached {
            target,
            fd: agentrun_sentry_kernel::platform::HostFd::new(copy as i32, Arc::clone(host)),
            status,
            kind,
        });
    }
    let (uid, gid, groups) = o.program_identity();
    let envp = std::env::vars_os()
        .map(|(k, v)| {
            let mut e = std::os::unix::ffi::OsStrExt::as_bytes(k.as_os_str()).to_vec();
            e.push(b'=');
            e.extend_from_slice(std::os::unix::ffi::OsStrExt::as_bytes(v.as_os_str()));
            e
        })
        .collect();
    let req = SpawnRequest {
        argv: program.to_vec(),
        envp,
        cwd: o.cwd.clone(),
        uid,
        gid,
        groups,
        attached,
        new_session: true,
        ..SpawnRequest::default()
    };
    kernel
        .spawn(req)
        .map_err(|e| sys_error("the program did not start", e.0))
}

/// The side server of a start with `--exec`, on a 256 KiB thread: no memory watch.
fn serve_side(fd: i32, server: Arc<Server>, log: &Arc<Log>) {
    let l = Arc::clone(log);
    let _ = crate::spawn::spawn(crate::control::server::READER_STACK, move || {
        let ended = server.serve(&listener(fd));
        l.write(
            Level::Error,
            Limit::None,
            "control channel ended",
            &[("error", Value::Int(i64::from(ended.errno)))],
        );
    });
}

/// The stack of the console follower.
const CONSOLE_STACK: usize = 64 * 1024;

/// The console follower: a 64 KiB thread that reads each `SIGWINCH` and sizes every terminal on
/// the console as the console is.
fn start_console_follower(console: i32, backend: &Arc<KernelBackend>, log: &Arc<Log>) {
    let off = |errno: i32| {
        log.write(
            Level::Warn,
            Limit::None,
            "console follower off",
            &[("errno", Value::Int(i64::from(errno)))],
        );
    };
    let reader = match super::platform::winch_reader() {
        Ok(fd) => fd,
        Err(e) => return off(e.0),
    };
    let b = Arc::clone(backend);
    let started = crate::spawn::spawn(CONSOLE_STACK, move || {
        // One `signalfd_siginfo`: what it says does not matter, the console's size does.
        let mut record = [0u8; 128];
        loop {
            match sys::read(reader, &mut record) {
                Ok(_) => {}
                Err(e) if e == Errno::EINTR => continue,
                Err(_) => return,
            }
            if let Some((rows, columns)) = super::platform::window_of(console) {
                b.size_console(rows, columns);
            }
        }
    });
    if let Err(e) = started {
        off(e.raw_os_error().unwrap_or(0));
    }
}

/// The memory watch: with a cgroup whose four files open, a 128 KiB thread.
fn start_memory_watch(
    cgroup: Option<i32>,
    backend: &Arc<KernelBackend>,
    log: &Arc<Log>,
    early_off: &Arc<AtomicBool>,
) {
    let Some(dir) = cgroup else {
        return;
    };
    let files = match MemoryFiles::open(dir) {
        Ok(f) => f,
        Err((name, errno)) => {
            let level = if errno == libc::ENOENT {
                Level::Info
            } else {
                Level::Warn
            };
            log.write(
                level,
                Limit::None,
                "memory watch off",
                &[
                    ("file", Value::Str(name)),
                    ("errno", Value::Int(i64::from(errno))),
                ],
            );
            return;
        }
    };
    let mut watch = MemoryWatch::new(Arc::clone(early_off));
    watch.first_look(&files);
    let b = Arc::clone(backend);
    let _ = crate::spawn::spawn(crate::watch::STACK, move || watch.run(&files, &*b));
}

/// The watchdog thread: a check every quarter of the bound; with the abort action any finding
/// ends the sentry with status 134.
fn start_watchdog(
    backend: Arc<KernelBackend>,
    requests: Arc<crate::control::Requests>,
    action: WatchdogAction,
    bound: Duration,
) {
    let _ = crate::spawn::spawn(crate::watchdog::STACK, move || {
        loop {
            super::platform::pause(check_period(bound));
            let f = backend.check(&requests.now());
            if f.any() && action == WatchdogAction::Abort {
                backend
                    .log
                    .write(Level::Error, Limit::None, "watchdog abort", &[]);
                super::waiter::exit(134);
            }
        }
    });
}

/// The host's own descriptors of the sysfs trees and the cgroup: copies, so the start's own
/// descriptors keep their other users.
fn sys_trees(sysfs: &[(bool, i32)], cgroup: Option<i32>) -> super::sysfs::SysTrees {
    let dup = |fd: i32| -> Option<OwnedFd> {
        let new = sys::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0).ok()? as i32;
        #[allow(unsafe_code)]
        // SAFETY: the new descriptor is the host's alone.
        Some(unsafe { OwnedFd::from_raw_fd(new) })
    };
    let pick = |cpu: bool| {
        sysfs
            .iter()
            .find(|&&(c, _)| c == cpu)
            .and_then(|&(_, fd)| dup(fd))
    };
    super::sysfs::SysTrees {
        cpu: pick(true),
        node: pick(false),
        cgroup: cgroup.and_then(dup),
    }
}
