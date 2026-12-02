//! The guest calls of scheduling and of what a tenant reads of the guest as a whole: a sentry
//! thread's nice and CPU mask, the caller's round-robin interval, the guest's `sysinfo` record and
//! its random bytes. Each answers the guest kernel's own errno. The sentry's own filter allows
//! `setpriority` and `sched_rr_get_interval` only with a first argument of 0 (a thread, and the
//! caller), which is what these make.

use std::sync::OnceLock;

use agentrun_sentry_kernel::platform::SysResult;

use super::sys::{args, call};

/// The largest CPU mask the sentry reads.
const MASK_MAX: usize = 1024;

/// `setpriority(PRIO_PROCESS, tid, nice)`: `tid` 0 is the calling thread.
pub fn set_nice(tid: i32, nice: i32) -> SysResult<()> {
    super::sys::plain(
        libc::SYS_setpriority,
        args(&[0, tid as u32 as u64, nice as u32 as u64]),
    )
    .map(drop)
}

/// The calling thread's round-robin interval.
#[allow(unsafe_code)]
pub fn rr_interval() -> SysResult<(i64, i64)> {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the call writes one `timespec` at `ts`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_sched_rr_get_interval,
            args(&[0, &mut ts as *mut libc::timespec as u64]),
        )
    }?;
    Ok((ts.tv_sec, ts.tv_nsec))
}

/// The CPU mask of thread `tid` into `buf`; answers the bytes written.
#[allow(unsafe_code)]
pub fn get_affinity(tid: i32, buf: &mut [u8]) -> SysResult<usize> {
    // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_sched_getaffinity,
            args(&[tid as u32 as u64, buf.len() as u64, buf.as_mut_ptr() as u64]),
        )
    }
    .map(|n| n as usize)
}

/// Sets the CPU mask of thread `tid`.
#[allow(unsafe_code)]
pub fn set_affinity(tid: i32, mask: &[u8]) -> SysResult<()> {
    // SAFETY: the call reads at most `mask.len()` bytes at `mask`, borrowed for the call.
    unsafe {
        call(
            libc::SYS_sched_setaffinity,
            args(&[tid as u32 as u64, mask.len() as u64, mask.as_ptr() as u64]),
        )
    }
    .map(drop)
}

/// The guest's CPU mask size (`cpumask_size`), read once: a read of the caller's mask into the
/// largest buffer answers it.
pub fn mask_size() -> usize {
    static SIZE: OnceLock<usize> = OnceLock::new();
    *SIZE.get_or_init(|| {
        let mut buf = [0u8; MASK_MAX];
        get_affinity(0, &mut buf).unwrap_or(8).clamp(8, MASK_MAX)
    })
}

/// Whether setting `mask` on thread `tid` changes it: reuse stops only for a change, since
/// every thread holds the mask it inherited while reuse lasts.
pub fn affinity_changes(tid: i32, mask: &[u8]) -> bool {
    let mut cur = [0u8; MASK_MAX];
    let Ok(n) = get_affinity(tid, &mut cur) else {
        return true;
    };
    let n = n.min(mask.len());
    cur[..n] != mask[..n] || mask[n..].iter().any(|&b| b != 0)
}

/// The guest's `sysinfo` record.
#[allow(unsafe_code)]
pub fn sysinfo(out: &mut [u8; 112]) -> SysResult<()> {
    // SAFETY: the call writes one 112-byte `struct sysinfo` at `out`, borrowed mutably.
    unsafe { call(libc::SYS_sysinfo, args(&[out.as_mut_ptr() as u64])) }.map(drop)
}

/// `getrandom` with `flags` into `buf`; answers the bytes given.
#[allow(unsafe_code)]
pub fn getrandom(buf: &mut [u8], flags: u32) -> SysResult<usize> {
    // SAFETY: the call writes at most `buf.len()` bytes at `buf`, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_getrandom,
            args(&[buf.as_mut_ptr() as u64, buf.len() as u64, u64::from(flags)]),
        )
    }
    .map(|n| n as usize)
}
