//! Usage: a process's CPU time, `times` and `getrusage`.

use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::mm::record::PAGE;
use crate::platform::{Errno, Space, SysResult, Usage};
use crate::signals::write_out;
use crate::sys::{CallTable, nr};
use crate::task::{Process, ProcessState, Thread};

const RUSAGE_SELF: i32 = 0;
const RUSAGE_CHILDREN: i32 = -1;
const RUSAGE_THREAD: i32 = 1;
/// Clock ticks a second of `times`.
const TICKS: u64 = 100;
const NS_PER_TICK: u64 = 1_000_000_000 / TICKS;

pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::TIMES, times);
    table.handle(nr::GETRUSAGE, getrusage);
}

/// The process's user and system time: its ended threads, and under the state lock each live
/// thread's, each read passing the rule that no read goes back.
pub fn process_times(kernel: &Kernel, process: &Process) -> (u64, u64) {
    process_times_with(kernel, process, None)
}

/// [`process_times`], where `own` is the calling thread's one read of its own usage, which
/// stands for that thread's read of its clocks.
pub fn process_times_with(
    kernel: &Kernel,
    process: &Process,
    own: Option<(&Thread, &Usage)>,
) -> (u64, u64) {
    let host = kernel.host();
    let s = process.state.lock();
    let mut user = s.ended_user_ns;
    let mut sys = s.ended_sys_ns;
    for t in &s.threads {
        let read = match own {
            Some((me, usage)) if std::ptr::eq(me, &**t) => {
                Ok(t.kept_times((usage.user_ns, usage.sys_ns)))
            }
            _ => t.cpu_times(&**host),
        };
        if let Ok((u, y)) = read {
            user = user.saturating_add(u);
            sys = sys.saturating_add(y);
        }
    }
    (user, sys)
}

/// The process's run time, its CPU clock: the ended threads' precise run time and one read of
/// each live thread's, under the state lock.
pub fn process_runtime(kernel: &Kernel, process: &Process) -> u64 {
    let host = kernel.host();
    let s = process.state.lock();
    let mut run = s.ended_run_ns;
    for t in &s.threads {
        if let Ok(r) = t.runtime(&**host) {
            run = run.saturating_add(r);
        }
    }
    run
}

/// The process's most resident memory, in KiB: the peak of its address map, raised from the
/// space's resident pages at this read (one request), and the peaks of its earlier images and of
/// its ended threads.
pub fn maxrss_kb(process: &Process, space: &dyn Space) -> u64 {
    let peak = {
        let map = process.mm.map.get();
        let mut m = map.lock();
        if let Ok((resident, _)) = space.stat() {
            m.peak_resident = m.peak_resident.max(resident);
        }
        m.peak_resident
    };
    let ended = process.state.lock().ended_maxrss_kb;
    ended.max(peak.saturating_mul(PAGE / 1024))
}

/// A wait's reap adds the child's usage and its waited children's to the parent.
pub fn add_child_usage(
    state: &mut ProcessState,
    user_ns: u64,
    sys_ns: u64,
    maxrss_kb: u64,
    switches: [u64; 2],
) {
    state.time.children_user_ns = state.time.children_user_ns.saturating_add(user_ns);
    state.time.children_sys_ns = state.time.children_sys_ns.saturating_add(sys_ns);
    state.time.children_maxrss_kb = state.time.children_maxrss_kb.max(maxrss_kb);
    for (sum, n) in state.time.children_switches.iter_mut().zip(switches) {
        *sum = sum.saturating_add(n);
    }
}

/// `times(buf)`: four counts of ticks; answers the monotonic time in ticks.
fn times(ctx: &mut ThreadContext) -> SysResult<u64> {
    let buf = ctx.arg(0);
    if buf != 0 {
        let own = ctx.host().own_usage().ok();
        let (user, sys) = process_times_with(
            &ctx.kernel,
            &ctx.process,
            own.as_ref().map(|u| (&*ctx.thread, u)),
        );
        let (cu, cs) = {
            let s = ctx.process.state.lock();
            (s.time.children_user_ns, s.time.children_sys_ns)
        };
        let mut b = [0u8; 32];
        for (i, ns) in [user, sys, cu, cs].iter().enumerate() {
            b[i * 8..i * 8 + 8].copy_from_slice(&(ns / NS_PER_TICK).to_ne_bytes());
        }
        write_out(ctx, buf, &b)?;
    }
    Ok(ctx.kernel.now_ns() / NS_PER_TICK)
}

/// The 144-byte `struct rusage`: the two times, the most resident memory, the context switches.
pub fn rusage_bytes(user: u64, sys: u64, maxrss_kb: u64, nvcsw: u64, nivcsw: u64) -> [u8; 144] {
    let mut b = [0u8; 144];
    let tv = |ns: u64| {
        let us = ns / 1000;
        ((us / 1_000_000) as i64, (us % 1_000_000) as i64)
    };
    let mut put = |at: usize, v: i64| b[at..at + 8].copy_from_slice(&v.to_ne_bytes());
    let (us, uus) = tv(user);
    let (ss, sus) = tv(sys);
    put(0, us);
    put(8, uus);
    put(16, ss);
    put(24, sus);
    put(32, maxrss_kb as i64);
    put(128, nvcsw as i64);
    put(136, nivcsw as i64);
    b
}

/// `getrusage(who, usage)`: `RUSAGE_THREAD` is one read of the caller's own usage, which passes
/// the rule that no read goes back.
fn getrusage(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (who, addr) = (ctx.arg_i32(0), ctx.arg(1));
    let record = match who {
        RUSAGE_SELF => {
            let own = ctx.host().own_usage().ok();
            let (user, sys) = process_times_with(
                &ctx.kernel,
                &ctx.process,
                own.as_ref().map(|u| (&*ctx.thread, u)),
            );
            let own = own.unwrap_or_default();
            let maxrss = maxrss_kb(&ctx.process, &*ctx.space);
            let ended = ctx.process.state.lock().ended_switches;
            rusage_bytes(
                user,
                sys,
                maxrss,
                own.voluntary_switches.saturating_add(ended[0]),
                own.involuntary_switches.saturating_add(ended[1]),
            )
        }
        RUSAGE_CHILDREN => {
            let s = ctx.process.state.lock();
            rusage_bytes(
                s.time.children_user_ns,
                s.time.children_sys_ns,
                s.time.children_maxrss_kb,
                s.time.children_switches[0],
                s.time.children_switches[1],
            )
        }
        RUSAGE_THREAD => {
            let own = ctx.host().own_usage()?;
            let (user, sys) = ctx.thread.kept_times((own.user_ns, own.sys_ns));
            let maxrss = maxrss_kb(&ctx.process, &*ctx.space);
            rusage_bytes(
                user,
                sys,
                maxrss,
                own.voluntary_switches,
                own.involuntary_switches,
            )
        }
        _ => return Err(Errno::EINVAL),
    };
    write_out(ctx, addr, &record)?;
    Ok(0)
}

#[cfg(test)]
#[path = "usage.test.rs"]
mod tests;
