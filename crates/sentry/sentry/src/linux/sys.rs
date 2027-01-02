//! The raw calls of the Linux platform: one system call by number, the errno, and the small
//! wrappers the other Linux modules share. Each wrapper borrows what its pointers name for the
//! call alone.

use std::ffi::{CStr, CString};

use agentrun_sentry_kernel::platform::{Errno, SysResult};

/// The calling thread's errno.
pub fn errno() -> Errno {
    Errno(
        std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(Errno::EIO.0),
    )
}

/// One system call by number with up to six arguments: one `syscall` instruction of the
/// sentry's own text, with no variadic call and no store of the thread's `errno`.
///
/// # Safety
///
/// Every argument that the call reads as a pointer names memory that is valid, for the length
/// the call reads or writes, for the whole call; no other thread writes memory the call reads.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
#[inline]
pub unsafe fn call(nr: i64, a: [u64; 6]) -> SysResult<u64> {
    let r: i64;
    // SAFETY: the caller's contract covers every pointer argument; the call itself is made by an
    // instruction of the sentry's own text, as its filter requires. The kernel keeps every
    // register but `rax`, `rcx` and `r11`; the C clobbers are declared all the same, and the
    // stack is not touched.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") nr => r,
            in("rdi") a[0],
            in("rsi") a[1],
            in("rdx") a[2],
            in("r10") a[3],
            in("r8") a[4],
            in("r9") a[5],
            lateout("rcx") _,
            lateout("r11") _,
            clobber_abi("C"),
            options(nostack),
        );
    }
    if (-4095..0).contains(&r) {
        Err(Errno(-r as i32))
    } else {
        Ok(r as u64)
    }
}

/// One system call by number with up to six arguments, through the C library.
///
/// # Safety
///
/// Every argument that the call reads as a pointer names memory that is valid, for the length
/// the call reads or writes, for the whole call; no other thread writes memory the call reads.
#[cfg(not(target_arch = "x86_64"))]
#[allow(unsafe_code)]
pub unsafe fn call(nr: i64, a: [u64; 6]) -> SysResult<u64> {
    // SAFETY: the caller's contract covers every pointer argument; the call itself is made by an
    // instruction of the sentry's own text, as its filter requires.
    let r = unsafe { libc::syscall(nr, a[0], a[1], a[2], a[3], a[4], a[5]) };
    if r < 0 { Err(errno()) } else { Ok(r as u64) }
}

/// A call whose arguments are numbers alone: no argument is a pointer.
#[allow(unsafe_code)]
pub fn plain(nr: i64, a: [u64; 6]) -> SysResult<u64> {
    // SAFETY: no argument of the calls made through this function is read as a pointer.
    unsafe { call(nr, a) }
}

/// Up to six arguments, the rest zero.
pub fn args(list: &[u64]) -> [u64; 6] {
    let mut a = [0u64; 6];
    for (slot, v) in a.iter_mut().zip(list) {
        *slot = *v;
    }
    a
}

/// A path as a C string; a NUL inside answers `EINVAL`.
pub fn cpath(path: &[u8]) -> SysResult<CString> {
    CString::new(path).map_err(|_| Errno::EINVAL)
}

/// The longest path, with its NUL, that [`with_cpath`] puts on the stack.
pub const SMALL_PATH: usize = 256;

/// Runs `f` with `path` as a C string: on the stack when it is shorter than [`SMALL_PATH`], else
/// an owned one. A NUL inside answers `EINVAL` either way.
#[inline]
pub fn with_cpath<T>(path: &[u8], f: impl FnOnce(&CStr) -> SysResult<T>) -> SysResult<T> {
    if path.len() < SMALL_PATH {
        let mut buf = [0u8; SMALL_PATH];
        buf[..path.len()].copy_from_slice(path);
        return f(CStr::from_bytes_with_nul(&buf[..path.len() + 1]).map_err(|_| Errno::EINVAL)?);
    }
    f(&cpath(path)?)
}

/// Closes a descriptor with the raw call; its answer.
pub fn close(fd: i32) -> SysResult<()> {
    plain(libc::SYS_close, args(&[fd as u64])).map(drop)
}

/// `struct open_how` of `openat2`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct OpenHow {
    pub flags: u64,
    pub mode: u64,
    pub resolve: u64,
}

pub const RESOLVE_NO_XDEV: u64 = 0x01;
pub const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
pub const RESOLVE_NO_SYMLINKS: u64 = 0x04;
pub const RESOLVE_BENEATH: u64 = 0x08;
pub const RESOLVE_IN_ROOT: u64 = 0x10;

// The kernel's numbers of the limits and terminal requests the raw calls pass, typed for them:
// the C libraries give them other types (an unsigned `int` in glibc, an `int` in musl).
pub const RLIMIT_FSIZE: u32 = 1;
pub const RLIMIT_CORE: u32 = 4;
pub const RLIMIT_NOFILE: u32 = 7;
pub const RLIMIT_SIGPENDING: u32 = 11;
pub const RLIMIT_NICE: u32 = 13;
pub const TIOCSCTTY: u64 = 0x540e;
pub const TIOCGWINSZ: u64 = 0x5413;
pub const FIONREAD: u64 = 0x541b;

/// `openat2(dir, path, how)`.
#[allow(unsafe_code)]
pub fn openat2(dir: i32, path: &[u8], flags: u64, mode: u64, resolve: u64) -> SysResult<i32> {
    if flags > u64::from(u32::MAX) || mode > u64::from(u32::MAX) {
        return Err(Errno::EINVAL);
    }
    let how = OpenHow {
        flags,
        mode,
        resolve,
    };
    with_cpath(path, |c| {
        // SAFETY: the path is a NUL-terminated string and `how` a live `open_how` of the size
        // passed, both borrowed for the call.
        let r = unsafe {
            call(
                libc::SYS_openat2,
                args(&[
                    dir as i64 as u64,
                    c.as_ptr() as u64,
                    &how as *const OpenHow as u64,
                    std::mem::size_of::<OpenHow>() as u64,
                ]),
            )
        }?;
        Ok(r as i32)
    })
}

/// Reads a whole small file below `dir` (at most `limit` bytes).
pub fn read_file(dir: i32, path: &[u8], limit: usize) -> SysResult<Vec<u8>> {
    let fd = openat2(
        dir,
        path,
        (libc::O_RDONLY | libc::O_CLOEXEC) as u64,
        0,
        RESOLVE_NO_MAGICLINKS,
    )?;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    let result = loop {
        match read(fd, &mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                out.extend_from_slice(&buf[..n]);
                if out.len() >= limit {
                    out.truncate(limit);
                    break Ok(());
                }
            }
            Err(e) if e == Errno::EINTR => {}
            Err(e) => break Err(e),
        }
    };
    let _ = close(fd);
    result.map(|()| out)
}

/// `read`.
#[allow(unsafe_code)]
pub fn read(fd: i32, buf: &mut [u8]) -> SysResult<usize> {
    // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_read,
            args(&[fd as u64, buf.as_mut_ptr() as u64, buf.len() as u64]),
        )
    }
    .map(|n| n as usize)
}

/// `write`.
#[allow(unsafe_code)]
pub fn write(fd: i32, buf: &[u8]) -> SysResult<usize> {
    // SAFETY: the call reads at most `buf.len()` bytes at `buf`, borrowed for the call.
    unsafe {
        call(
            libc::SYS_write,
            args(&[fd as u64, buf.as_ptr() as u64, buf.len() as u64]),
        )
    }
    .map(|n| n as usize)
}

/// `pread64`.
#[allow(unsafe_code)]
pub fn pread(fd: i32, buf: &mut [u8], offset: u64) -> SysResult<usize> {
    // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_pread64,
            args(&[fd as u64, buf.as_mut_ptr() as u64, buf.len() as u64, offset]),
        )
    }
    .map(|n| n as usize)
}

/// `fstat` into the kernel crate's stat.
#[allow(unsafe_code)]
pub fn fstat(fd: i32) -> SysResult<libc::stat> {
    // SAFETY: an all-zero `stat` is a valid value of the plain C structure.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: the call writes one `struct stat` at `st`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_fstat,
            args(&[fd as u64, &mut st as *mut libc::stat as u64]),
        )
    }?;
    Ok(st)
}

/// A word of the kernel's `struct statfs`.
pub type FsWord = i64;

/// The kernel's `struct statfs` of a 64-bit architecture: 120 bytes, the same on x86_64 and
/// aarch64. The sentry keeps its own: the libc crate's glibc x86_64 structure hides `f_flags`
/// in private padding.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Statfs {
    pub f_type: FsWord,
    pub f_bsize: FsWord,
    pub f_blocks: u64,
    pub f_bfree: u64,
    pub f_bavail: u64,
    pub f_files: u64,
    pub f_ffree: u64,
    pub f_fsid: [i32; 2],
    pub f_namelen: FsWord,
    pub f_frsize: FsWord,
    pub f_flags: FsWord,
    pub f_spare: [FsWord; 4],
}

const _: () = assert!(std::mem::size_of::<Statfs>() == 120);

/// `fstatfs`: the 120 bytes of `struct statfs`.
#[allow(unsafe_code)]
pub fn fstatfs(fd: i32) -> SysResult<Statfs> {
    let mut st = Statfs::default();
    // SAFETY: the call writes one 120-byte `struct statfs` at `st`, a `#[repr(C)]` structure of
    // that layout borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_fstatfs,
            args(&[fd as u64, &mut st as *mut Statfs as u64]),
        )
    }?;
    Ok(st)
}

/// `fcntl` with a number argument.
pub fn fcntl(fd: i32, cmd: i32, arg: u64) -> SysResult<u64> {
    plain(libc::SYS_fcntl, args(&[fd as u64, cmd as u64, arg]))
}

/// `prctl` with number arguments.
pub fn prctl(option: i32, a2: u64, a3: u64) -> SysResult<u64> {
    plain(libc::SYS_prctl, args(&[option as u64, a2, a3]))
}

/// A timespec of a relative timeout in nanoseconds.
pub fn timespec(ns: u64) -> libc::timespec {
    libc::timespec {
        tv_sec: (ns / 1_000_000_000) as i64,
        tv_nsec: (ns % 1_000_000_000) as libc::c_long,
    }
}

/// `getrandom` into all of `buf`.
#[allow(unsafe_code)]
pub fn getrandom(buf: &mut [u8]) -> SysResult<usize> {
    // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_getrandom,
            args(&[buf.as_mut_ptr() as u64, buf.len() as u64, 0]),
        )
    }
    .map(|n| n as usize)
}

/// The calling thread's ID.
pub fn gettid() -> i32 {
    plain(libc::SYS_gettid, [0; 6]).map_or(0, |t| t as i32)
}

/// The first of the open and access calls the sentry makes (`openat2`, `faccessat2`) that this
/// host answers `ENOSYS`, for a test of them to skip on: every kernel the sentry runs on serves
/// both, while a translator of x86-64 code (Rosetta's for Linux) serves neither.
#[cfg(test)]
#[allow(unsafe_code)]
pub fn unserved_call() -> Option<&'static str> {
    match openat2(
        libc::AT_FDCWD,
        b"/",
        (libc::O_PATH | libc::O_CLOEXEC) as u64,
        0,
        0,
    ) {
        Err(Errno::ENOSYS) => return Some("openat2"),
        Ok(fd) => drop(close(fd)),
        Err(_) => {}
    }
    let root = c"/";
    // SAFETY: the path is a NUL-terminated string borrowed for the call.
    let access = unsafe {
        call(
            libc::SYS_faccessat2,
            args(&[
                libc::AT_FDCWD as u64,
                root.as_ptr() as u64,
                libc::F_OK as u64,
                0,
            ]),
        )
    };
    (access == Err(Errno::ENOSYS)).then_some("faccessat2")
}

#[cfg(test)]
#[path = "sys.test.rs"]
mod tests;
