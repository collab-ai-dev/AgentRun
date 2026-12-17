//! `wait4` and `waitid`. A zombie is taken under its own state lock by one waiter only, then
//! reaped (unless `WNOWAIT`), even when the writes of its status or usage fault.

use std::sync::Arc;

use super::exit::reap;
use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::signals::{
    CLD_CONTINUED, CLD_DUMPED, CLD_EXITED, CLD_KILLED, CLD_STOPPED, CLD_TRAPPED, SIGCHLD, SIGCONT,
    WaitReport,
};
use crate::sys::{CallTable, nr};
use crate::task::{ExitStatus, Process};
use crate::wait::{WaitEnd, Watch};
use crate::{ptrace, time};

pub const WNOHANG: u32 = 1;
pub const WUNTRACED: u32 = 2;
pub const WSTOPPED: u32 = 2;
pub const WEXITED: u32 = 4;
pub const WCONTINUED: u32 = 8;
pub const WNOWAIT: u32 = 0x0100_0000;
pub const WNOTHREAD: u32 = 0x2000_0000;
pub const WALL: u32 = 0x4000_0000;
pub const WCLONE: u32 = 0x8000_0000;

pub const P_ALL: u32 = 0;
pub const P_PID: u32 = 1;
pub const P_PGID: u32 = 2;
pub const P_PIDFD: u32 = 3;

/// The size of the `siginfo` a `waitid` writes, and of a `struct rusage`.
pub const SIGINFO_SIZE: usize = 128;
pub const RUSAGE_SIZE: usize = 144;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::WAIT4, wait4);
    table.handle(nr::WAITID, waitid);
}

/// Which children a wait takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
    Any,
    /// A table ID.
    Pid(i32),
    /// A group, as a table ID.
    Group(i32),
    /// An ID the caller's namespace does not hold: no child.
    Nothing,
}

/// What a wait found: a zombie it took, a stop or a continue it reports, or a tracee's report.
#[derive(Debug)]
pub struct Found {
    /// The zombie to reap, unless `WNOWAIT`.
    pub zombie: Option<Arc<Process>>,
    /// The child's ID in the caller's namespace.
    pub local: i32,
    pub uid: u32,
    /// The `wait4` status.
    pub status: i32,
    /// The `waitid` code and status.
    pub code: i32,
    pub si_status: i32,
    pub user_ns: u64,
    pub sys_ns: u64,
    pub maxrss_kb: u64,
    /// The voluntary and involuntary context switches.
    pub switches: [u64; 2],
}

/// Whether a wait selects `child`: by the selection, then by its exit signal (`__WCLONE`), unless
/// `__WALL` or the caller traces it (a traced child is waited for whatever its exit signal).
fn eligible(
    child: &Process,
    exit_signal: u32,
    sel: Select,
    pgid: i32,
    options: u32,
    traced: bool,
) -> bool {
    let matches = match sel {
        Select::Any => true,
        Select::Pid(p) => child.id() == p,
        Select::Group(g) => pgid == g,
        Select::Nothing => false,
    };
    if !matches {
        return false;
    }
    if traced || options & WALL != 0 {
        return true;
    }
    let clone_child = exit_signal != SIGCHLD;
    clone_child == (options & WCLONE != 0)
}

/// One look of a wait: `Some` ends the wait (a child found, nothing with `WNOHANG`, or
/// `ECHILD`); `None` waits on. Children first: a zombie (taken under its own lock by one waiter
/// only), then an unreported stop with `WUNTRACED`, then a continue with `WCONTINUED`; then the
/// tracees, whatever their parent.
fn look(ctx: &ThreadContext, sel: Select, options: u32) -> Option<SysResult<Option<Found>>> {
    let traced: Vec<i32> = ctx
        .process
        .ptrace
        .tracees
        .lock()
        .iter()
        .map(|t| t.id())
        .collect();
    let children = ctx.process.state.lock().children.clone();
    let me = ctx.thread.id();
    let mut any = false;
    for c in &children {
        let found = {
            let mut cs = c.state.lock();
            if cs.reaped
                || !eligible(
                    c,
                    cs.exit_signal,
                    sel,
                    cs.pgid,
                    options,
                    traced.contains(&c.id()),
                )
                || (options & WNOTHREAD != 0 && cs.creator_tid != me)
            {
                continue;
            }
            // A zombie another wait took counts as no child.
            if cs.zombie.is_some() && cs.claimed {
                continue;
            }
            // A zombie a tracer in another process holds waits for that tracer.
            if cs.zombie.is_some() && cs.held_for_tracer {
                any = true;
                continue;
            }
            // A zombie is nothing to wait for without `WEXITED`: it will neither stop nor
            // continue.
            if cs.zombie.is_some() && options & WEXITED == 0 {
                continue;
            }
            any = true;
            let keep = options & WNOWAIT != 0;
            match (cs.zombie, cs.signals.report) {
                (Some(status), _) if options & WEXITED != 0 => {
                    if !keep {
                        cs.claimed = true;
                    }
                    let (code, si_status) = match status {
                        ExitStatus::Exited(code) => (CLD_EXITED, code & 0xff),
                        ExitStatus::Signaled { signo, core } => {
                            (if core { CLD_DUMPED } else { CLD_KILLED }, signo as i32)
                        }
                    };
                    Some((
                        Some(Arc::clone(c)),
                        status.wait_status() & !0x80,
                        code,
                        si_status,
                        (
                            cs.ended_user_ns.saturating_add(cs.time.children_user_ns),
                            cs.ended_sys_ns.saturating_add(cs.time.children_sys_ns),
                            cs.ended_maxrss_kb.max(cs.time.children_maxrss_kb),
                            [
                                cs.ended_switches[0].saturating_add(cs.time.children_switches[0]),
                                cs.ended_switches[1].saturating_add(cs.time.children_switches[1]),
                            ],
                        ),
                    ))
                }
                (None, Some(WaitReport::Stopped(sig))) if options & WSTOPPED != 0 => {
                    if !keep {
                        cs.signals.report = None;
                    }
                    Some((
                        None,
                        0x7f | (sig as i32) << 8,
                        CLD_STOPPED,
                        sig as i32,
                        (0, 0, 0, [0; 2]),
                    ))
                }
                (None, Some(WaitReport::Continued)) if options & WCONTINUED != 0 => {
                    if !keep {
                        cs.signals.report = None;
                    }
                    Some((
                        None,
                        0xffff,
                        CLD_CONTINUED,
                        SIGCONT as i32,
                        (0, 0, 0, [0; 2]),
                    ))
                }
                _ => None,
            }
        };
        if let Some((zombie, status, code, si_status, usage)) = found {
            return Some(Ok(Some(Found {
                zombie,
                local: ctx.process.pidns().local_id(c.id()).unwrap_or(0),
                uid: c.credentials().ruid,
                status,
                code,
                si_status,
                user_ns: usage.0,
                sys_ns: usage.1,
                maxrss_kb: usage.2,
                switches: usage.3,
            })));
        }
    }
    let pid = match sel {
        Select::Pid(p) => Some(p),
        _ => None,
    };
    // A tracee a wait reaped neither counts as one to wait for nor is reported again.
    let tracees = ptrace::forget_reaped(&ctx.process);
    if tracees && !matches!(sel, Select::Nothing | Select::Group(_)) {
        any = true;
        if let Some(r) = ptrace::wait_tracees(ctx, pid, options) {
            return Some(Ok(Some(Found {
                zombie: None,
                local: r.tid,
                uid: 0,
                status: r.status,
                code: r.code,
                // A stop and an exit show the code above the low byte; a kill its signal.
                si_status: if r.code == CLD_TRAPPED || r.code == crate::signals::CLD_EXITED {
                    (r.status >> 8) & 0xff
                } else {
                    r.status & 0x7f
                },
                user_ns: 0,
                sys_ns: 0,
                maxrss_kb: 0,
                switches: [0; 2],
            })));
        }
    }
    if !any {
        return Some(Err(Errno::ECHILD));
    }
    if options & WNOHANG != 0 {
        return Some(Ok(None));
    }
    None
}

/// Waits for a child, registered among the process's waiters; reaps a zombie it took unless
/// `WNOWAIT`. An interrupted wait answers `ERESTARTSYS`.
pub fn wait_child(ctx: &mut ThreadContext, sel: Select, options: u32) -> SysResult<Option<Found>> {
    // No child and no tracee: nothing a wait could find, before any registration.
    let childless = ctx.process.state.lock().children.is_empty();
    if childless && ctx.process.ptrace.tracees.lock().is_empty() {
        return Err(Errno::ECHILD);
    }
    let host = Arc::clone(ctx.kernel.host());
    ctx.process.signals.waiters.add(&ctx.thread);
    let got = {
        let me: &ThreadContext = ctx;
        me.thread
            .block_until(&host, None, Watch::Park, |_| look(me, sel, options))
    };
    ctx.process.signals.waiters.remove(&ctx.thread);
    let found = match got {
        Ok(r) => r?,
        Err(WaitEnd::Interrupted) => return Err(Errno::ERESTARTSYS),
        Err(WaitEnd::Timeout) => return Err(Errno::EINTR),
        Err(WaitEnd::Error(e)) => return Err(e),
    };
    if let Some(f) = &found
        && let Some(z) = &f.zombie
        && options & WNOWAIT == 0
    {
        time::add_child_usage(
            &mut ctx.process.state.lock(),
            f.user_ns,
            f.sys_ns,
            f.maxrss_kb,
            f.switches,
        );
        reap(&ctx.kernel, z);
    }
    Ok(found)
}

/// The `struct rusage` of a waited child: its two times, its largest resident size and its
/// context switches.
pub fn rusage_bytes(
    user_ns: u64,
    sys_ns: u64,
    maxrss_kb: u64,
    switches: [u64; 2],
) -> [u8; RUSAGE_SIZE] {
    let mut b = [0u8; RUSAGE_SIZE];
    let tv = |ns: u64| ((ns / 1_000_000_000), (ns % 1_000_000_000) / 1000);
    let (us, uu) = tv(user_ns);
    let (ss, su) = tv(sys_ns);
    b[0..8].copy_from_slice(&us.to_le_bytes());
    b[8..16].copy_from_slice(&uu.to_le_bytes());
    b[16..24].copy_from_slice(&ss.to_le_bytes());
    b[24..32].copy_from_slice(&su.to_le_bytes());
    b[32..40].copy_from_slice(&maxrss_kb.to_le_bytes());
    b[128..136].copy_from_slice(&switches[0].to_le_bytes());
    b[136..144].copy_from_slice(&switches[1].to_le_bytes());
    b
}

/// The selection of a PID argument: positive a process, -1 any, 0 the caller's group, below
/// -1 a group; an ID outside the caller's namespace names no child.
fn select(ctx: &ThreadContext, pid: i32) -> Select {
    let ns = ctx.process.pidns();
    match pid {
        -1 => Select::Any,
        0 => Select::Group(ctx.process.state.lock().pgid),
        p if p > 0 => ns.global_id(p).map_or(Select::Nothing, Select::Pid),
        p => ns
            .global_id(p.wrapping_neg())
            .map_or(Select::Nothing, Select::Group),
    }
}

/// `wait4`.
pub fn wait4(ctx: &mut ThreadContext) -> SysResult<u64> {
    let pid = ctx.arg_i32(0);
    let status_addr = ctx.arg(1);
    let options = ctx.arg_u32(2);
    let ru = ctx.arg(3);
    if options & !(WNOHANG | WUNTRACED | WCONTINUED | WNOTHREAD | WALL | WCLONE) != 0 {
        return Err(Errno::EINVAL);
    }
    if pid == i32::MIN {
        return Err(Errno::ESRCH);
    }
    let sel = select(ctx, pid);
    let mut wait_options = options | WEXITED;
    if options & WUNTRACED == 0 {
        wait_options &= !WSTOPPED;
    }
    let Some(f) = wait_child(ctx, sel, wait_options)? else {
        return Ok(0);
    };
    let mut fault = false;
    if status_addr != 0 {
        fault |= ctx
            .space
            .write(status_addr, &f.status.to_le_bytes())
            .is_err();
    }
    if ru != 0 {
        let b = rusage_bytes(f.user_ns, f.sys_ns, f.maxrss_kb, f.switches);
        fault |= ctx.space.write(ru, &b).is_err();
    }
    if fault {
        return Err(Errno::EFAULT);
    }
    Ok(f.local as u32 as u64)
}

/// The child a pidfd names, and whether the pidfd is non-blocking: not a pidfd `EBADF`; a gone
/// process, or a `PIDFD_THREAD` pidfd of a thread that leads no process, `ECHILD`.
fn pidfd_select(ctx: &mut ThreadContext, fd: i32) -> SysResult<(Select, bool)> {
    let file = crate::fs::fd::file(ctx, fd)?;
    let target = super::pidfd::target_of(&file).ok_or(Errno::EBADF)?;
    let process = match target {
        crate::signals::PidfdTarget::Process(p) => p,
        crate::signals::PidfdTarget::Thread(t, _) => {
            let p = t.process().ok_or(Errno::ECHILD)?;
            if t.id() != p.id() {
                return Err(Errno::ECHILD);
            }
            p
        }
    };
    if process.state.lock().reaped {
        return Err(Errno::ECHILD);
    }
    let nonblock = file.status() & crate::fs::types::O_NONBLOCK != 0;
    Ok((Select::Pid(process.id()), nonblock))
}

/// `waitid`.
pub fn waitid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let idtype = ctx.arg_u32(0);
    let id = ctx.arg_i32(1);
    let infop = ctx.arg(2);
    let mut options = ctx.arg_u32(3);
    let ru = ctx.arg(4);
    let mut pidfd_nonblock = false;
    let known = WNOHANG | WNOWAIT | WEXITED | WSTOPPED | WCONTINUED | WNOTHREAD | WALL | WCLONE;
    if options & !known != 0 || options & (WEXITED | WSTOPPED | WCONTINUED) == 0 {
        return Err(Errno::EINVAL);
    }
    let sel = match idtype {
        P_ALL => Select::Any,
        P_PID if id <= 0 => return Err(Errno::EINVAL),
        P_PID => select(ctx, id),
        P_PGID if id < 0 => return Err(Errno::EINVAL),
        P_PGID if id == 0 => select(ctx, 0),
        P_PGID => select(ctx, id.wrapping_neg()),
        P_PIDFD if id < 0 => return Err(Errno::EINVAL),
        P_PIDFD => {
            let (sel, nonblock) = pidfd_select(ctx, id)?;
            // A non-blocking pidfd waits with `WNOHANG`; nothing found answers `EAGAIN` unless
            // the caller asked `WNOHANG` itself.
            if nonblock {
                pidfd_nonblock = options & WNOHANG == 0;
                options |= WNOHANG;
            }
            sel
        }
        _ => return Err(Errno::EINVAL),
    };
    let found = wait_child(ctx, sel, options)?;
    let Some(f) = found else {
        if pidfd_nonblock {
            return Err(Errno::EAGAIN);
        }
        if infop != 0 {
            ctx.space.write(infop, &[0u8; SIGINFO_SIZE])?;
        }
        return Ok(0);
    };
    let (code, status) = (f.code, f.si_status);
    let mut fault = false;
    if infop != 0 {
        let mut info = [0u8; SIGINFO_SIZE];
        info[0..4].copy_from_slice(&(SIGCHLD as i32).to_le_bytes());
        info[8..12].copy_from_slice(&code.to_le_bytes());
        info[16..20].copy_from_slice(&f.local.to_le_bytes());
        let uid = super::userns::uid_out(ctx, f.uid);
        info[20..24].copy_from_slice(&uid.to_le_bytes());
        info[24..28].copy_from_slice(&status.to_le_bytes());
        fault |= ctx.space.write(infop, &info).is_err();
    }
    if ru != 0 {
        let b = rusage_bytes(f.user_ns, f.sys_ns, f.maxrss_kb, f.switches);
        fault |= ctx.space.write(ru, &b).is_err();
    }
    if fault {
        return Err(Errno::EFAULT);
    }
    Ok(0)
}
