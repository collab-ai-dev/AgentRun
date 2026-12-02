//! The ID calls, process groups and sessions, and `set_tid_address`. Every ID a call answers is
//! translated into the caller's PID namespace, 0 where that namespace does not show it.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::context::{ThreadContext, published};
use crate::platform::{Answer, Errno, SysResult};
use crate::sys::{CallTable, nr};
use crate::task::Process;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::GETPID, getpid);
    table.handle(nr::GETTID, gettid);
    table.handle(nr::GETPPID, getppid);
    table.handle(nr::GETPGRP, getpgrp);
    table.handle(nr::GETPGID, getpgid);
    table.handle(nr::GETSID, getsid);
    table.handle(nr::SETSID, setsid);
    table.handle(nr::SETPGID, setpgid);
    table.handle(nr::SET_TID_ADDRESS, set_tid_address);
}

/// The ID of table ID `global` in the caller's namespace, 0 where it is not shown.
pub fn local(ctx: &ThreadContext, global: i32) -> i32 {
    ctx.process.pidns().local_id(global).unwrap_or(0)
}

fn answer(v: i32) -> u64 {
    v as u32 as u64
}

/// Publishes a fixed answer once the thread may have answers.
fn publish(ctx: &mut ThreadContext, call: u32, bit: u8, value: i32) {
    if ctx.answers.published & bit == 0
        && ctx.thread.work() == 0
        && ctx
            .space
            .publish(u64::from(call), Some(Answer::Value(i64::from(value))))
    {
        ctx.answers.published |= bit;
    }
}

/// `getpid`: published, so the switcher answers the later calls.
pub fn getpid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let pid = local(ctx, ctx.process.id());
    publish(ctx, nr::GETPID, published::PROCESS_ID, pid);
    Ok(answer(pid))
}

/// `gettid`: published.
pub fn gettid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let tid = local(ctx, ctx.thread.id());
    publish(ctx, nr::GETTID, published::THREAD_ID, tid);
    Ok(answer(tid))
}

/// `getppid`: 0 for a parent outside the caller's namespace, the sentry's process 1 among them.
pub fn getppid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let parent = ctx.process.parent_id();
    if parent <= 1 {
        return Ok(0);
    }
    Ok(answer(local(ctx, parent)))
}

/// `getpgrp`.
pub fn getpgrp(ctx: &mut ThreadContext) -> SysResult<u64> {
    let pgid = ctx.process.state.lock().pgid;
    Ok(answer(local(ctx, pgid)))
}

/// The process of `pid` in the caller's namespace (0: the caller), where a thread's ID names
/// its process.
fn target(ctx: &ThreadContext, pid: i32) -> SysResult<Arc<Process>> {
    if pid == 0 {
        return Ok(Arc::clone(&ctx.process));
    }
    let global = ctx.process.pidns().global_id(pid).ok_or(Errno::ESRCH)?;
    let t = ctx.kernel.table.lock();
    if let Some(p) = t.process(global) {
        return Ok(Arc::clone(p));
    }
    let thread = t.thread(global).cloned();
    drop(t);
    thread.and_then(|th| th.process()).ok_or(Errno::ESRCH)
}

/// `getpgid`.
pub fn getpgid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let p = target(ctx, ctx.arg_i32(0))?;
    let pgid = p.state.lock().pgid;
    Ok(answer(local(ctx, pgid)))
}

/// `getsid`.
pub fn getsid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let p = target(ctx, ctx.arg_i32(0))?;
    let sid = p.state.lock().sid;
    Ok(answer(local(ctx, sid)))
}

/// `setsid`: `EPERM` when any process of the table has the caller's ID as its group, the caller
/// too; else the session and the group become the caller's ID.
pub fn setsid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let pid = ctx.process.id();
    let processes: Vec<Arc<Process>> = ctx.kernel.table.lock().processes().cloned().collect();
    if processes.iter().any(|p| p.state.lock().pgid == pid) {
        return Err(Errno::EPERM);
    }
    // A new session has no controlling terminal.
    let old_tty = {
        let mut s = ctx.process.state.lock();
        s.sid = pid;
        s.pgid = pid;
        s.pseudo.tty.take()
    };
    drop(old_tty);
    Ok(answer(local(ctx, pid)))
}

/// `setpgid`.
pub fn setpgid(ctx: &mut ThreadContext) -> SysResult<u64> {
    let pid = ctx.arg_i32(0);
    let pgid = ctx.arg_i32(1);
    if pgid < 0 {
        return Err(Errno::EINVAL);
    }
    let target = if pid == 0 {
        Arc::clone(&ctx.process)
    } else {
        let global = ctx.process.pidns().global_id(pid).ok_or(Errno::ESRCH)?;
        let (process, thread) = {
            let t = ctx.kernel.table.lock();
            (t.process(global).cloned(), t.thread(global).is_some())
        };
        match process {
            Some(p) => p,
            None if thread => return Err(Errno::EINVAL),
            None => return Err(Errno::ESRCH),
        }
    };
    let own = Arc::ptr_eq(&target, &ctx.process);
    let child = !own
        && target
            .state
            .lock()
            .parent
            .upgrade()
            .is_some_and(|p| Arc::ptr_eq(&p, &ctx.process));
    if !own && !child {
        return Err(Errno::ESRCH);
    }
    let my_sid = ctx.process.state.lock().sid;
    {
        let s = target.state.lock();
        if s.sid != my_sid {
            return Err(Errno::EPERM);
        }
        if child && s.proc.execed {
            return Err(Errno::EACCES);
        }
        if s.sid == target.id() {
            return Err(Errno::EPERM);
        }
    }
    let group = if pgid == 0 {
        target.id()
    } else {
        ctx.process.pidns().global_id(pgid).ok_or(Errno::EPERM)?
    };
    if group != target.id() {
        let processes: Vec<Arc<Process>> = ctx.kernel.table.lock().processes().cloned().collect();
        let member = processes.iter().any(|p| {
            let s = p.state.lock();
            s.pgid == group && s.sid == my_sid
        });
        if !member {
            return Err(Errno::EPERM);
        }
    }
    let mut s = target.state.lock();
    if s.sid != my_sid {
        return Err(Errno::EPERM);
    }
    s.pgid = group;
    Ok(0)
}

/// `set_tid_address`: stores the child-TID address; answers the caller's ID.
pub fn set_tid_address(ctx: &mut ThreadContext) -> SysResult<u64> {
    ctx.thread
        .futex
        .clear_child_tid
        .store(ctx.arg(0), Ordering::Release);
    Ok(answer(local(ctx, ctx.thread.id())))
}
