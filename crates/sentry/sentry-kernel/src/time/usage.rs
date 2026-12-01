//! Usage: a process's CPU time, `times` and `getrusage`.

use crate::account::monotonic_times;
use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::platform::{Errno, SysResult};
use crate::signals::write_out;
use crate::sys::{CallTable, nr};
use crate::task::thread::CpuKept;
use crate::task::{Process, ProcessState};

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
    let host = kernel.host();
    let s = process.state.lock();
    let mut user = s.ended_user_ns;
    let mut sys = s.ended_sys_ns;
    for t in &s.threads {
        if let Ok((u, y)) = t.cpu_times(&**host) {
            user = user.saturating_add(u);
            sys = sys.saturating_add(y);
        }
    }
    (user, sys)
}

/// A wait's reap adds the child's usage and its waited children's to the parent.
pub fn add_child_usage(state: &mut ProcessState, user_ns: u64, sys_ns: u64, maxrss_kb: u64) {
    state.time.children_user_ns = state.time.children_user_ns.saturating_add(user_ns);
    state.time.children_sys_ns = state.time.children_sys_ns.saturating_add(sys_ns);
    state.time.children_maxrss_kb = state.time.children_maxrss_kb.max(maxrss_kb);
}

/// `times(buf)`: four counts of ticks; answers the monotonic time in ticks.
fn times(ctx: &mut ThreadContext) -> SysResult<u64> {
    let buf = ctx.arg(0);
    if buf != 0 {
        let (user, sys) = process_times(&ctx.kernel, &ctx.process);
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
            let own = ctx.host().own_usage().unwrap_or_default();
            let (user, sys) = process_times(&ctx.kernel, &ctx.process);
            let maxrss = ctx.process.state.lock().ended_maxrss_kb.max(own.maxrss_kb);
            rusage_bytes(
                user,
                sys,
                maxrss,
                own.voluntary_switches,
                own.involuntary_switches,
            )
        }
        RUSAGE_CHILDREN => {
            let s = ctx.process.state.lock();
            rusage_bytes(
                s.time.children_user_ns,
                s.time.children_sys_ns,
                s.time.children_maxrss_kb,
                0,
                0,
            )
        }
        RUSAGE_THREAD => {
            let own = ctx.host().own_usage()?;
            let (user, sys) = {
                let mut kept = ctx.thread.last_cpu.lock();
                let mut pair = (kept.user_ns, kept.sys_ns);
                let answer = monotonic_times(&mut pair, (own.user_ns, own.sys_ns));
                *kept = CpuKept {
                    user_ns: pair.0,
                    sys_ns: pair.1,
                };
                answer
            };
            let maxrss = ctx.process.state.lock().ended_maxrss_kb.max(own.maxrss_kb);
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
