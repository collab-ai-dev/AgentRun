//! The fuzzer's one module of unsafe code: raw system calls, the mappings of the pool, the stacks
//! and the tally, the start of a thread by raw `clone` or `clone3`, and the process calls of the
//! parent. Linux on x86_64 only, as the sentry.
//!
//! A started thread runs with whatever TLS its draw gave it, so everything it runs after its
//! start (the draws, the calls, the tally) takes no lock, allocates nothing, touches no
//! thread-local and calls no C library function.

use std::ffi::CStr;
use std::sync::atomic::AtomicU32;

use crate::mix::{Bases, POOL_BYTES, STACK_BYTES, TALLY_ADDRESS};
use crate::tally::Tally;

/// What a started thread needs: its seed, the child's bases, the tally and the count of threads
/// that ended their draws. It lives as long as the child.
#[derive(Debug)]
pub struct ThreadStart {
    pub seed: u64,
    pub bases: Bases,
    pub tally: &'static Tally,
    pub done: &'static AtomicU32,
}

/// One raw system call with six arguments; answers the raw result (-4,095 to -1 an errno).
#[allow(unsafe_code)]
pub fn syscall6(nr: u64, args: [u64; 6]) -> i64 {
    let ret: i64;
    // SAFETY: a system call reads and writes only what its arguments name; the fuzzer's calls are
    // made with arguments of any value on purpose, inside the sentry, whose answers are the
    // subject of the run. It keeps every register but `rax`, `rcx` and `r11` and uses no stack of
    // the caller.
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") nr as i64 => ret,
            in("rdi") args[0],
            in("rsi") args[1],
            in("rdx") args[2],
            in("r10") args[3],
            in("r8") args[4],
            in("r9") args[5],
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    ret
}

/// The raw `exit` of the calling thread.
pub fn exit_thread(code: i32) -> ! {
    loop {
        syscall6(60, [code as u64, 0, 0, 0, 0, 0]);
    }
}

/// The raw `exit_group`.
pub fn exit_group(code: i32) -> ! {
    loop {
        syscall6(231, [code as u64, 0, 0, 0, 0, 0]);
    }
}

/// The calling thread's ID by the raw call.
pub fn gettid() -> i32 {
    syscall6(186, [0; 6]) as i32
}

const PROT_RW: u64 = 0x3;
const MAP_PRIVATE_ANON: u64 = 0x02 | 0x20;
const MAP_SHARED_ANON: u64 = 0x01 | 0x20;
const MAP_FIXED_NOREPLACE: u64 = 0x10_0000;

fn mmap(addr: u64, len: u64, prot: u64, flags: u64) -> Result<u64, i64> {
    let r = syscall6(9, [addr, len, prot, flags, u64::MAX, 0]);
    if crate::tally::is_error(r) {
        Err(-r)
    } else {
        Ok(r as u64)
    }
}

/// The pool: 32 readable and writable pages, then one inaccessible page.
pub fn map_pool() -> Result<u64, i64> {
    let base = mmap(0, POOL_BYTES + 4096, PROT_RW, MAP_PRIVATE_ANON)?;
    let r = syscall6(10, [base + POOL_BYTES, 4096, 0, 0, 0, 0]);
    if crate::tally::is_error(r) {
        return Err(-r);
    }
    Ok(base)
}

/// A started thread's stack; answers its top.
pub fn map_stack() -> Result<u64, i64> {
    Ok(mmap(0, STACK_BYTES, PROT_RW, MAP_PRIVATE_ANON)? + STACK_BYTES)
}

/// The tally, in a zeroed shared mapping at its fixed address, which every child inherits.
#[allow(unsafe_code)]
pub fn map_tally() -> Result<&'static Tally, i64> {
    let len = std::mem::size_of::<Tally>().next_multiple_of(4096) as u64;
    let at = mmap(
        TALLY_ADDRESS,
        len,
        PROT_RW,
        MAP_SHARED_ANON | MAP_FIXED_NOREPLACE,
    )?;
    if at != TALLY_ADDRESS {
        return Err(17);
    }
    // SAFETY: the mapping is new, page-aligned, as long as a `Tally`, zeroed by the kernel, and
    // never unmapped; a `Tally` is atomics only, for which zeroed memory is a valid value, and
    // every access is atomic, so the parent and every child may share it.
    Ok(unsafe { &*(at as *const Tally) })
}

/// The pool's words, for the child's first thread before any other thread starts.
#[allow(unsafe_code)]
pub fn pool_words(pool: u64) -> &'static mut [u64] {
    // SAFETY: `pool` is the start of the pool's 32 pages, mapped readable and writable by
    // `map_pool` and never unmapped by this code; only the child's first thread holds the slice,
    // and only before it starts the other threads.
    unsafe { std::slice::from_raw_parts_mut(pool as *mut u64, crate::mix::POOL_WORDS) }
}

/// Writes `bytes` at `addr` of the pool by the raw `process_vm_writev` of the child itself, so a
/// page a call unmapped or protected answers an error and faults nothing.
pub fn write_pool(addr: u64, bytes: &[u8]) {
    let local = [bytes.as_ptr() as u64, bytes.len() as u64];
    let remote = [addr, bytes.len() as u64];
    let pid = syscall6(39, [0; 6]);
    syscall6(
        311,
        [
            pid as u64,
            local.as_ptr() as u64,
            1,
            remote.as_ptr() as u64,
            1,
            0,
        ],
    );
}

/// Starts a thread by `clone` or `clone3` on the stack whose top is `stack_top`; the thread runs
/// `entry(start)` and never returns. Answers the raw result.
#[allow(unsafe_code)]
pub fn start_thread(
    plan: &crate::mix::ThreadPlan,
    stack_top: u64,
    entry: extern "C" fn(u64) -> !,
    start: &'static ThreadStart,
) -> i64 {
    let args = [
        plan.flags,
        0,
        plan.child_tid,
        plan.parent_tid,
        0,
        stack_top - STACK_BYTES,
        STACK_BYTES,
        plan.tls,
    ];
    let (nr, a) = if plan.clone3 {
        (
            435u64,
            [args.as_ptr() as u64, (args.len() * 8) as u64, 0, 0, 0],
        )
    } else {
        (
            56u64,
            [
                plan.flags,
                stack_top,
                plan.parent_tid,
                plan.child_tid,
                plan.tls,
            ],
        )
    };
    let ret: i64;
    // SAFETY: the new thread starts on its own stack (`stack_top`, 16-aligned, mapped for the
    // child's life) with a copy of these registers: it finds `rax` 0, calls `entry` with `start`
    // (in `r12` and `r13`, which the call keeps) and never comes back to this frame, because
    // `entry` never returns. The calling thread goes on past the label with the result. `start`
    // and the `clone3` arguments outlive the call.
    unsafe {
        core::arch::asm!(
            "syscall",
            "test rax, rax",
            "jnz 2f",
            "xor ebp, ebp",
            "mov rdi, r12",
            "call r13",
            "ud2",
            "2:",
            inlateout("rax") nr as i64 => ret,
            in("rdi") a[0],
            in("rsi") a[1],
            in("rdx") a[2],
            in("r10") a[3],
            in("r8") a[4],
            in("r12") start as *const ThreadStart as u64,
            in("r13") entry as usize as u64,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    ret
}

/// The `ThreadStart` a started thread's entry was given.
#[allow(unsafe_code)]
pub fn thread_start(raw: u64) -> &'static ThreadStart {
    // SAFETY: `raw` is the address `start_thread` passed, of a `ThreadStart` leaked for the
    // child's life.
    unsafe { &*(raw as *const ThreadStart) }
}

/// Answers a C call's result as the raw form: the value, or the negative errno.
fn c_result(r: i64) -> i64 {
    if r < 0 {
        -i64::from(std::io::Error::last_os_error().raw_os_error().unwrap_or(5))
    } else {
        r
    }
}

/// Opens `path` with `flags`; answers the descriptor or the negative errno.
#[allow(unsafe_code)]
pub fn open(path: &CStr, flags: i32) -> i64 {
    // SAFETY: `path` is a NUL-terminated string borrowed for the call.
    c_result(i64::from(unsafe { libc::open(path.as_ptr(), flags) }))
}

/// A pair of descriptors made by `pipe2` (true) or `socketpair` (false).
#[allow(unsafe_code)]
pub fn pair(pipe: bool) -> (i64, i64) {
    let mut fds = [-1i32; 2];
    // SAFETY: both calls write two descriptors into `fds`, which is borrowed for the call.
    let r = unsafe {
        if pipe {
            libc::pipe2(fds.as_mut_ptr(), 0)
        } else {
            libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr())
        }
    };
    if r < 0 {
        let e = c_result(-1);
        (e, e)
    } else {
        (i64::from(fds[0]), i64::from(fds[1]))
    }
}

/// An eventfd, a UDP socket and an epoll.
#[allow(unsafe_code)]
pub fn eventfd_udp_epoll() -> (i64, i64, i64) {
    // SAFETY: none of the three calls takes a pointer.
    unsafe {
        (
            c_result(i64::from(libc::eventfd(0, 0))),
            c_result(i64::from(libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0))),
            c_result(i64::from(libc::epoll_create1(0))),
        )
    }
}

/// Closes descriptors 0 to 2.
#[allow(unsafe_code)]
pub fn close_standard() {
    for fd in 0..3 {
        // SAFETY: a close of a number this process owns; nothing else uses it afterwards.
        unsafe {
            libc::close(fd);
        }
    }
}

/// The process ID and a pidfd of it.
pub fn pid_and_pidfd() -> (i32, i32) {
    let pid = syscall6(39, [0; 6]) as i32;
    let pidfd = syscall6(434, [pid as u64, 0, 0, 0, 0, 0]) as i32;
    (pid, pidfd)
}

/// Ignores the four timer signals.
#[allow(unsafe_code)]
pub fn ignore_signals(signals: &[u32]) {
    for &s in signals {
        // SAFETY: setting a signal's disposition to "ignore" runs no handler.
        unsafe {
            libc::signal(s as i32, libc::SIG_IGN);
        }
    }
}

/// `fork`: answers the child's ID in the parent, 0 in the child, or the negative errno.
#[allow(unsafe_code)]
pub fn fork() -> i64 {
    // SAFETY: the parent has one thread, so the child's copy holds no lock another thread held.
    c_result(i64::from(unsafe { libc::fork() }))
}

/// How a wait found a child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Running,
    Ended,
    Stopped,
    Gone,
}

/// One `waitpid` with no wait, stops reported.
#[allow(unsafe_code)]
pub fn look(pid: i32) -> Found {
    let mut status = 0i32;
    // SAFETY: `status` is borrowed for the call.
    let r = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG | libc::WUNTRACED) };
    if r == 0 {
        Found::Running
    } else if r < 0 {
        Found::Gone
    } else if libc::WIFSTOPPED(status) {
        Found::Stopped
    } else {
        Found::Ended
    }
}

/// `SIGKILL` to a child.
#[allow(unsafe_code)]
pub fn kill(pid: i32) {
    // SAFETY: a signal to the fuzzer's own child.
    unsafe {
        libc::kill(pid, libc::SIGKILL);
    }
}
