//! The Linux glue of the portable parts: the log's outputs, the start's signals and fault
//! handlers, the clock source's rewrite, the end-wait's polls, the memory watch's files, and the
//! backend's reads of the sentry's own `/proc`.

use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_sentry_kernel::fs::AttachedKind;
use agentrun_sentry_kernel::log::{Level, Limit, Value};
use agentrun_sentry_kernel::platform::{Host, POLLPRI, PollEntry, SysResult};

use super::host::LinuxHost;
use super::sys::{self, args, call, plain};
use crate::backend::Platform;
use crate::endwait::Waits;
use crate::log::Out;
use crate::watch::{Cgroup, FILE_NAMES, File};

/// The log's descriptor.
#[derive(Debug)]
pub struct FdOut(pub i32);

impl Out for FdOut {
    fn write(&self, buf: &[u8]) -> Result<usize, i32> {
        sys::write(self.0, buf).map_err(|e| e.0)
    }
}

/// Standard error, for a sentry with no log.
#[derive(Debug)]
pub struct StderrOut;

impl Out for StderrOut {
    fn write(&self, buf: &[u8]) -> Result<usize, i32> {
        sys::write(2, buf).map_err(|e| e.0)
    }
}

/// A pause by `ppoll` with no descriptor: the filter refuses `nanosleep`.
#[allow(unsafe_code)]
pub fn pause(d: Duration) {
    let ts = sys::timespec(u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
    // SAFETY: an empty set and a `timespec` on this stack, borrowed for the call.
    let _ = unsafe {
        call(
            libc::SYS_ppoll,
            args(&[0, 0, &ts as *const libc::timespec as u64, 0, 8]),
        )
    };
}

/// The end-wait's polls through the host.
#[derive(Debug)]
pub struct Pause(pub Arc<dyn Host>);

impl Waits for Pause {
    fn poll(&self, fds: &mut [PollEntry], timeout_ns: Option<u64>) -> SysResult<usize> {
        self.0.poll(fds, timeout_ns)
    }

    fn read_count(&self, fd: i32) -> SysResult<u64> {
        let mut b = [0u8; 8];
        sys::read(fd, &mut b)?;
        Ok(u64::from_ne_bytes(b))
    }
}

/// Rewrites the auxiliary vector's `AT_SYSINFO_EHDR` (33) to `AT_IGNORE` (1), so the C library
/// makes raw clock calls. The vector follows the environment's null on the start's stack.
#[allow(unsafe_code)]
pub fn ignore_vdso() {
    // SAFETY: `environ` points to the process's first environment array, on the stack the kernel
    // built, which the program has not replaced at this point of the start (nothing set a
    // variable); the auxiliary vector follows its null entry as pairs of words up to `AT_NULL`.
    // Only the type word of the one `AT_SYSINFO_EHDR` pair is written, before any clock read.
    unsafe {
        unsafe extern "C" {
            static mut environ: *mut *mut libc::c_char;
        }
        let mut p = environ;
        if p.is_null() {
            return;
        }
        while !(*p).is_null() {
            p = p.add(1);
        }
        let mut aux = p.add(1).cast::<u64>();
        while *aux != 0 {
            if *aux == 33 {
                *aux = 1;
            }
            aux = aux.add(2);
        }
    }
}

/// The start's signals: `SIGPIPE` and `SIGXFSZ` ignored; signals 61, 62 and `SIGIO` blocked, and
/// `SIGWINCH` and `SIGHUP` with a console.
#[allow(unsafe_code)]
pub fn start_signals(console: bool) {
    for s in [libc::SIGPIPE, libc::SIGXFSZ] {
        // SAFETY: "ignore" runs no handler.
        unsafe {
            libc::signal(s, libc::SIG_IGN);
        }
    }
    let mut mask: u64 = (1 << 60) | (1 << 61) | (1 << (libc::SIGIO - 1));
    if console {
        mask |= (1 << (libc::SIGWINCH - 1)) | (1 << (libc::SIGHUP - 1));
    }
    // SAFETY: the mask is one word on this stack, borrowed for the call.
    let _ = unsafe {
        call(
            libc::SYS_rt_sigprocmask,
            args(&[libc::SIG_BLOCK as u64, &mask as *const u64 as u64, 0, 8]),
        )
    };
}

/// The bytes of the stack the first fault's records are written on.
const LAST_WORDS_STACK: usize = 64 * 1024;

/// The stack the first fault's records are written on. The alternate stack the standard library
/// gives each thread is the C library's minimum, of which the kernel's signal frame takes much;
/// one static stack, untouched until a fault, costs the threads nothing.
#[repr(C, align(16))]
struct LastWordsStack(UnsafeCell<[u8; LAST_WORDS_STACK]>);

#[allow(unsafe_code)]
// SAFETY: the bytes are only ever the stack of the one fault handler that takes them (by the
// swap of `LAST_WORDS_TAKEN`), reached by their address; no reference to them is made.
unsafe impl Sync for LastWordsStack {}

static LAST_WORDS: LastWordsStack = LastWordsStack(UnsafeCell::new([0; LAST_WORDS_STACK]));
/// Whether a fault handler took the last-words stack.
static LAST_WORDS_TAKEN: AtomicBool = AtomicBool::new(false);

/// What the kernel gave a fault handler.
#[repr(C)]
struct Fault {
    signo: i32,
    info: *mut libc::siginfo_t,
    ctx: *mut libc::c_void,
}

/// The fault handler: the first fault writes its records on the last-words stack; a fault of
/// another thread meanwhile writes its own on its alternate stack. Then the default action runs
/// the fault again.
extern "C" fn on_fault(signo: i32, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    let fault = Fault { signo, info, ctx };
    if LAST_WORDS_TAKEN.swap(true, Ordering::Acquire) {
        last_words(&fault);
    } else {
        on_last_words_stack(&fault);
    }
    default_action(signo);
}

/// Puts back the default action of `signo`, as `SA_RESETHAND` did when the handler was entered,
/// so that the fault, run again, ends the sentry even where the entry left the handler in place
/// (a translator of x86_64 code may).
#[allow(unsafe_code)]
fn default_action(signo: i32) {
    // The kernel's `sigaction`: the handler (0, the default), the flags, the restorer, the mask.
    let action = [0u64; 4];
    // SAFETY: the action is four words on this stack, borrowed for the call; no old action is
    // written back.
    let _ = unsafe {
        call(
            libc::SYS_rt_sigaction,
            args(&[signo as u64, action.as_ptr() as u64, 0, 8]),
        )
    };
}

/// Runs `last_words(fault)` on the last-words stack, and comes back to this one.
#[allow(unsafe_code)]
fn on_last_words_stack(fault: &Fault) {
    let top = LAST_WORDS.0.get() as u64 + LAST_WORDS_STACK as u64;
    // SAFETY: `top` is the 16-byte aligned end of the static stack, which this thread alone took.
    // The stack pointer is kept in `r12`, which the callee saves, and put back after the call.
    // The call follows the C convention: its one argument in `rdi`, every register it may change
    // marked clobbered; `last_words` neither unwinds nor answers anything.
    unsafe {
        core::arch::asm!(
            "mov r12, rsp",
            "mov rsp, {top}",
            "call {f}",
            "mov rsp, r12",
            top = in(reg) top,
            f = sym last_words,
            in("rdi") fault as *const Fault,
            out("r12") _,
            clobber_abi("C"),
        );
    }
}

/// A fault's records: a `fault` record with the signal, the address, the instruction pointer,
/// its offset in the image and the thread; then, for a thread that recorded its stack bounds, a
/// `fault frames` record with the faulting function and its callers. It allocates nothing and
/// takes no lock: the log writes records with no limit from a buffer on the stack, and the frames
/// are walked into fixed buffers.
extern "C" fn last_words(fault: &Fault) {
    let Fault { signo, info, ctx } = *fault;
    #[allow(unsafe_code)]
    // SAFETY: the kernel passes a valid `siginfo_t` and `ucontext_t` to an `SA_SIGINFO` handler;
    // both are read only.
    let (addr, ip, sp, bp) = unsafe {
        let addr = (*info).si_addr() as u64;
        let gregs = &(*ctx.cast::<libc::ucontext_t>()).uc_mcontext.gregs;
        (
            addr,
            gregs[libc::REG_RIP as usize] as u64,
            gregs[libc::REG_RSP as usize] as u64,
            gregs[libc::REG_RBP as usize] as u64,
        )
    };
    let Some(log) = super::start::log() else {
        return;
    };
    let base = super::start::base();
    let tid = i64::from(sys::gettid());
    log.write(
        Level::Error,
        Limit::None,
        "fault",
        &[
            ("signal", Value::Int(i64::from(signo))),
            ("addr", Value::Uint(addr)),
            ("ip", Value::Uint(ip)),
            ("offset", Value::Uint(ip.wrapping_sub(base))),
            ("tid", Value::Int(tid)),
        ],
    );
    let mut field = [0u8; super::frames::FRAMES_FIELD];
    if let Some(len) = super::frames::fault_frames(ip, sp, bp, &mut field) {
        // The field is ASCII: `0x`, hexadecimal digits and commas.
        let frames = std::str::from_utf8(&field[..len]).unwrap_or_default();
        log.write(
            Level::Error,
            Limit::None,
            "fault frames",
            &[("frames", Value::Str(frames)), ("tid", Value::Int(tid))],
        );
    }
}

/// The build that reports refused calls: the filter traps, and this handler prints the call's
/// number and ends the sentry with status 77.
#[cfg(feature = "report-refused-calls")]
extern "C" fn on_refused(_signo: i32, info: *mut libc::siginfo_t, _ctx: *mut libc::c_void) {
    #[allow(unsafe_code)]
    // SAFETY: the kernel passes a valid `siginfo_t`; a seccomp trap's call number is the `int`
    // at offset 24 of it.
    let nr = unsafe { std::ptr::read_unaligned(info.cast::<u8>().add(24).cast::<i32>()) };
    let line = format!("agentrun-sentry: refused call {nr}\n");
    let _ = sys::write(2, line.as_bytes());
    super::waiter::exit(77);
}

/// Installs the fault handlers on the alternate stack.
#[allow(unsafe_code)]
pub fn install_fault_handlers() {
    #[cfg(feature = "report-refused-calls")]
    // SAFETY: an all-zero `sigaction` is a valid value; the handler is a function of this program.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction =
            on_refused as extern "C" fn(i32, *mut libc::siginfo_t, *mut libc::c_void) as usize;
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        libc::sigaction(libc::SIGSYS, &sa, std::ptr::null_mut());
    }
    for s in [
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGFPE,
        libc::SIGTRAP,
    ] {
        // SAFETY: an all-zero `sigaction` is a valid value; the handler is a function of this
        // program that writes only through the log, which takes no lock for its records.
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction =
                on_fault as extern "C" fn(i32, *mut libc::siginfo_t, *mut libc::c_void) as usize;
            sa.sa_flags =
                libc::SA_SIGINFO | libc::SA_RESETHAND | libc::SA_NODEFER | libc::SA_ONSTACK;
            libc::sigaction(s, &sa, std::ptr::null_mut());
        }
    }
}

/// The sentry's cgroup: the `0::` line of `/proc/self/cgroup` under `/sys/fs/cgroup`, only when
/// its filesystem is cgroup2.
pub fn open_cgroup() -> Option<i32> {
    let text = sys::read_file(-100, b"/proc/self/cgroup", 4096).ok()?;
    let text = String::from_utf8_lossy(&text);
    let path = text.lines().find_map(|l| l.strip_prefix("0::"))?;
    let full = format!("/sys/fs/cgroup{path}");
    let fd = sys::openat2(
        -100,
        full.as_bytes(),
        (libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64,
        0,
        0,
    )
    .ok()?;
    match sys::fstatfs(fd) {
        Ok(s) if s.f_type == 0x6367_7270 => Some(fd),
        _ => {
            let _ = sys::close(fd);
            None
        }
    }
}

/// A filesystem's name by its magic.
pub fn fs_name(magic: i64) -> &'static str {
    match magic {
        0x0102_1994 => "tmpfs",
        0xEF53 => "ext4",
        0x5846_5342 => "xfs",
        0x9123_683E => "btrfs",
        0x794C_7630 => "overlay",
        0x6969 => "nfs",
        0x6573_5546 => "fuse",
        0x0102_1997 => "9p",
        0x7371_7368 => "squashfs",
        0xE0F5_E1E2 => "erofs",
        0x6367_7270 => "cgroup2",
        0x6265_6572 => "sysfs",
        0x9fa0 => "proc",
        _ => "none",
    }
}

/// The guest's `uname` names, or `sandbox` and `(none)` where it fails.
#[allow(unsafe_code)]
pub fn uname() -> (Vec<u8>, Vec<u8>) {
    // SAFETY: an all-zero `utsname` is a valid value of the plain C structure.
    let mut u: libc::utsname = unsafe { std::mem::zeroed() };
    // SAFETY: the call writes one `utsname` at `u`, borrowed mutably for the call.
    if unsafe { libc::uname(&mut u) } < 0 {
        let (h, d) = crate::plan::FALLBACK_NAMES;
        return (h.as_bytes().to_vec(), d.as_bytes().to_vec());
    }
    let field = |f: &[libc::c_char]| {
        f.iter()
            .take_while(|&&c| c != 0)
            .map(|&c| c as u8)
            .collect::<Vec<u8>>()
    };
    (field(&u.nodename), field(&u.domainname))
}

/// A received descriptor's status and kind; a pipe or a socket is made non-blocking, and so is
/// one a terminal's pump takes (`pumped`): a terminal of the host, which an OCI runtime hands
/// over, would hold the pump in a read of its input while the tenant's output waits.
pub fn describe(fd: i32, pumped: bool) -> (u32, AttachedKind) {
    let mask = (libc::O_ACCMODE | libc::O_APPEND | libc::O_DIRECT | libc::O_NOATIME) as u64;
    let status = sys::fcntl(fd, libc::F_GETFL, 0).map_or(0, |f| (f & mask) as u32);
    let kind = match sys::fstat(fd).map(|s| s.st_mode & libc::S_IFMT) {
        Ok(libc::S_IFIFO) => AttachedKind::Pipe,
        Ok(libc::S_IFSOCK) => AttachedKind::Socket,
        _ => AttachedKind::File,
    };
    if (pumped || kind != AttachedKind::File)
        && let Ok(fl) = sys::fcntl(fd, libc::F_GETFL, 0)
    {
        let _ = sys::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK as u64);
    }
    (status, kind)
}

/// The device that a character device names, its `st_rdev`; None for any other file.
pub fn device_of(fd: i32) -> Option<u64> {
    let st = sys::fstat(fd).ok()?;
    (st.st_mode & libc::S_IFMT == libc::S_IFCHR).then_some(st.st_rdev)
}

/// The rows and columns of a terminal's window; None where `fd` is no terminal.
#[allow(unsafe_code)]
pub fn window_of(fd: i32) -> Option<(u16, u16)> {
    let mut size = [0u16; 4];
    // SAFETY: the call writes one 8-byte `struct winsize` at `size`, borrowed mutably for it.
    unsafe {
        call(
            libc::SYS_ioctl,
            args(&[fd as u64, sys::TIOCGWINSZ, size.as_mut_ptr() as u64]),
        )
    }
    .ok()?;
    Some((size[0], size[1]))
}

/// A descriptor that reads the process's `SIGWINCH`, which every thread blocks from the start on
/// with a console.
#[allow(unsafe_code)]
pub fn winch_reader() -> SysResult<i32> {
    let mask: u64 = 1 << (libc::SIGWINCH - 1);
    // SAFETY: the mask is one 64-bit word on this stack, borrowed for the call.
    let fd = unsafe {
        call(
            libc::SYS_signalfd4,
            args(&[
                u64::MAX,
                &mask as *const u64 as u64,
                8,
                libc::SFD_CLOEXEC as u64,
            ]),
        )
    }?;
    Ok(fd as i32)
}

/// The memory watch's four files, opened once and kept.
#[derive(Debug)]
pub struct MemoryFiles {
    fds: [i32; 4],
}

impl MemoryFiles {
    /// Opens the four files of the cgroup directory; the first that does not open answers its
    /// name and errno, the others closed.
    pub fn open(dir: i32) -> Result<MemoryFiles, (&'static str, i32)> {
        let mut fds = [-1i32; 4];
        for (i, (_, name)) in FILE_NAMES.iter().enumerate() {
            match sys::openat2(
                dir,
                name.as_bytes(),
                (libc::O_RDONLY | libc::O_CLOEXEC) as u64,
                0,
                sys::RESOLVE_NO_SYMLINKS | sys::RESOLVE_NO_MAGICLINKS,
            ) {
                Ok(fd) => fds[i] = fd,
                Err(e) => {
                    for &f in &fds[..i] {
                        let _ = sys::close(f);
                    }
                    return Err((name, e.0));
                }
            }
        }
        Ok(MemoryFiles { fds })
    }

    fn fd(&self, file: File) -> i32 {
        let i = FILE_NAMES.iter().position(|(f, _)| *f == file).unwrap_or(0);
        self.fds[i]
    }
}

impl Cgroup for MemoryFiles {
    fn read(&self, file: File, buf: &mut [u8]) -> Result<usize, i32> {
        sys::pread(self.fd(file), buf, 0).map_err(|e| e.0)
    }

    fn wait(&self, timeout: Option<Duration>) {
        let mut set = [PollEntry {
            fd: self.fd(File::Events),
            events: POLLPRI,
            revents: 0,
        }];
        let ts = timeout.map(|d| sys::timespec(d.as_nanos() as u64));
        let tsp = ts.as_ref().map_or(0, |t| t as *const libc::timespec as u64);
        #[allow(unsafe_code)]
        // SAFETY: the entry is laid out as `struct pollfd` and the timeout, when given, a
        // `timespec` on this stack; both borrowed for the call.
        let _ = unsafe {
            call(
                libc::SYS_ppoll,
                args(&[set.as_mut_ptr() as u64, 1, tsp, 0, 8]),
            )
        };
    }

    fn now(&self) -> Duration {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        #[allow(unsafe_code)]
        // SAFETY: the call writes one `timespec` at `ts`, borrowed mutably for the call.
        unsafe {
            libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
        }
        Duration::new(ts.tv_sec.max(0) as u64, ts.tv_nsec.max(0) as u32)
    }

    fn pause(&self, d: Duration) {
        pause(d);
    }
}

/// The backend's platform on Linux.
#[derive(Debug)]
pub struct LinuxPlatform {
    host: Arc<LinuxHost>,
    bind_point: Option<i32>,
}

impl LinuxPlatform {
    pub fn new(host: Arc<LinuxHost>, bind_point: Option<i32>) -> LinuxPlatform {
        LinuxPlatform { host, bind_point }
    }
}

fn status_value(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find_map(|l| l.strip_prefix(key))
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| v.parse().ok())
}

impl Platform for LinuxPlatform {
    fn describe(&self, fd: i32, pumped: bool) -> (u32, AttachedKind) {
        describe(fd, pumped)
    }

    fn device(&self, fd: i32) -> Option<u64> {
        device_of(fd)
    }

    fn open_bind(&self, below: &str) -> Result<(i32, u32, Vec<u8>), i32> {
        let bp = self.bind_point.ok_or(libc::EOPNOTSUPP)?;
        let fd = sys::openat2(
            bp,
            below.as_bytes(),
            (libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64,
            0,
            sys::RESOLVE_BENEATH | sys::RESOLVE_NO_SYMLINKS | sys::RESOLVE_NO_MAGICLINKS,
        )
        .map_err(|e| e.0)?;
        let fs = sys::fstatfs(fd).map_err(|e| e.0)?;
        let flags = crate::plan::view_flags(fs.f_flags as u64, None);
        // A new superblock in the view: the kept filesystem types of devices go.
        self.host.forget_magics();
        Ok((fd, flags, fs_name(fs.f_type).as_bytes().to_vec()))
    }

    fn own_usage(&self) -> (Option<u64>, Option<u64>, Option<u64>) {
        let status = sys::read_file(-100, b"/proc/self/status", 1 << 16)
            .map(|t| String::from_utf8_lossy(&t).into_owned())
            .unwrap_or_default();
        let rss = status_value(&status, "VmRSS:").map(|kb| kb * 1024);
        let threads = status_value(&status, "Threads:");
        let fds = count_fds();
        (rss, threads, fds)
    }

    fn host_thread(&self, host_tid: i32) -> (String, i64, Option<u64>) {
        let stat = sys::read_file(
            -100,
            format!("/proc/self/task/{host_tid}/stat").as_bytes(),
            4096,
        )
        .map(|t| String::from_utf8_lossy(&t).into_owned())
        .unwrap_or_default();
        let state = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .unwrap_or("")
            .to_owned();
        let call_text = sys::read_file(
            -100,
            format!("/proc/self/task/{host_tid}/syscall").as_bytes(),
            512,
        )
        .map(|t| String::from_utf8_lossy(&t).into_owned())
        .unwrap_or_default();
        let mut words = call_text.split_whitespace();
        let call = words.next().and_then(|w| w.parse().ok()).unwrap_or(-1);
        let arg0 = words
            .next()
            .and_then(|w| u64::from_str_radix(w.trim_start_matches("0x"), 16).ok());
        (state, call, arg0)
    }

    fn page_call(&self, host_tid: i32) -> Option<(u64, [u64; 3])> {
        self.host.page_call(host_tid)
    }
}

/// The sentry's open descriptors, from `getdents64` of `/proc/self/fd`.
#[allow(unsafe_code)]
fn count_fds() -> Option<u64> {
    let fd = sys::openat2(
        -100,
        b"/proc/self/fd",
        (libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64,
        0,
        0,
    )
    .ok()?;
    let mut buf = [0u8; 4096];
    let mut count = 0u64;
    loop {
        // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably.
        let n = match unsafe {
            call(
                libc::SYS_getdents64,
                args(&[fd as u64, buf.as_mut_ptr() as u64, buf.len() as u64]),
            )
        } {
            Ok(0) | Err(_) => break,
            Ok(n) => n as usize,
        };
        let mut at = 0;
        while at + 19 <= n {
            let reclen = usize::from(u16::from_ne_bytes([buf[at + 16], buf[at + 17]]));
            if reclen == 0 {
                break;
            }
            if buf[at + 19] != b'.' {
                count += 1;
            }
            at += reclen;
        }
    }
    let _ = sys::close(fd);
    // The directory's own descriptor is not the sentry's.
    Some(count.saturating_sub(1))
}

/// A plain call by number with no pointer, for the other Linux modules.
pub fn number_call(nr: i64, list: &[u64]) -> SysResult<u64> {
    plain(nr, args(list))
}

#[cfg(test)]
#[path = "platform.test.rs"]
mod tests;
