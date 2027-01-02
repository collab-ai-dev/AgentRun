//! The run loop of a tenant thread, its guarded enter, and the exit handler.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_aspace_sys::abi::USER_TOP;
use agentrun_aspace_sys::exit::{SIGBUS, SIGSEGV, TRAP_PAGE_FAULT, TRAP_STACK_SEGMENT};

use crate::account::{BATCH, ExitKind};
use crate::context::{ThreadContext, published};
use crate::platform::{Errno, Exit, SysResult};
use crate::serve::{carried_done, redo, serve};
use crate::sys::nr;
use crate::task::ExitStatus;
use crate::task::thread::{IN_APPLICATION, SECCOMP_FILTER};
use crate::{fs, io, proc, ptrace, signals};

/// The calls after which a thread keeps the descriptor numbers it held for a carried call.
pub const KEEPS_HELD: [u32; 12] = [
    nr::READ,
    nr::WRITE,
    nr::PREAD64,
    nr::PWRITE64,
    nr::READV,
    nr::WRITEV,
    nr::RECVFROM,
    nr::SENDTO,
    nr::LSEEK,
    nr::FSTAT,
    nr::NEWFSTATAT,
    nr::GETDENTS64,
];

/// Whether a thread keeps the descriptor numbers it held for a carried call after call `nr`: a
/// bit test of the twelve [`KEEPS_HELD`] numbers, with no conversion.
pub const fn keeps_held(nr: u64) -> bool {
    const READ: u64 = nr::READ as u64;
    const WRITE: u64 = nr::WRITE as u64;
    const PREAD64: u64 = nr::PREAD64 as u64;
    const PWRITE64: u64 = nr::PWRITE64 as u64;
    const READV: u64 = nr::READV as u64;
    const WRITEV: u64 = nr::WRITEV as u64;
    const RECVFROM: u64 = nr::RECVFROM as u64;
    const SENDTO: u64 = nr::SENDTO as u64;
    const LSEEK: u64 = nr::LSEEK as u64;
    const FSTAT: u64 = nr::FSTAT as u64;
    const NEWFSTATAT: u64 = nr::NEWFSTATAT as u64;
    const GETDENTS64: u64 = nr::GETDENTS64 as u64;
    matches!(
        nr,
        READ | WRITE
            | PREAD64
            | PWRITE64
            | READV
            | WRITEV
            | RECVFROM
            | SENDTO
            | LSEEK
            | FSTAT
            | NEWFSTATAT
            | GETDENTS64
    )
}

/// The `si_code` of the `SIGBUS` a refused enter with a stack pointer that is not canonical
/// forces, as the kernel's own return to such a stack faults.
pub const SI_KERNEL: i32 = 128;

/// Runs the thread until it ends, then makes its end.
pub fn run(ctx: &mut ThreadContext) {
    // 1. The space, where a kick finds it; the count of enters is a local of the loop.
    drop(ctx.thread.set_space(Some(Arc::clone(&ctx.space))));
    let mut count: u32 = 0;
    loop {
        // 2. Signals.
        if deliver(ctx) {
            break;
        }
        // 3. The guarded enter.
        let exit = guarded_enter(ctx, &mut count);
        // 4. A thread whose end another thread made serves no exit.
        if ctx.thread.interrupted() && ctx.thread.ended_elsewhere() {
            ctx.result.ends = true;
            break;
        }
        // 5. The exit, or the refused enter.
        match exit {
            Ok(e) => handle_exit(ctx, e),
            Err(e) => refused_enter(ctx, e),
        }
        // 6.
        if ctx.result.ends {
            break;
        }
    }
    // 7.
    end(ctx);
}

/// Signal delivery: the take of the interrupted flag first; a thread whose flag was set reads its
/// end word, and a thread whose end another thread made is ended. Answers whether the thread
/// ended.
pub fn deliver(ctx: &mut ThreadContext) -> bool {
    if ctx.thread.take_interrupt() && ctx.thread.ended_elsewhere() {
        ctx.result.ends = true;
        return true;
    }
    signals::deliver(ctx);
    ctx.result.ends
}

/// The guarded enter: the progress word says "in application" before the interrupted flag is
/// read, so an interrupter that stored the flag and then read the word kicks the thread, or the
/// thread sees the flag and does not enter.
pub fn guarded_enter(ctx: &mut ThreadContext, count: &mut u32) -> SysResult<Exit> {
    *count = count.wrapping_add(1);
    let seq = u64::from(*count) << 32;
    ctx.thread
        .progress
        .store(seq | IN_APPLICATION, Ordering::SeqCst);
    if ctx.thread.interrupted.load(Ordering::SeqCst) {
        ctx.thread.progress.store(seq, Ordering::SeqCst);
        return Ok(Exit::Kick);
    }
    settle_answers(ctx);
    settle_file_answers(ctx);
    let exit = ctx.space.enter(&mut ctx.regs);
    // No load of this thread depends on this store's order: a sender that still reads "in
    // application" kicks a thread that already left, and the kick answers that.
    ctx.thread.progress.store(seq, Ordering::Release);
    exit
}

/// Whether calls may be answered without an exit at all: not in a guest that traces its calls.
const MAY_ANSWER: bool = cfg!(any(test, not(feature = "trace-calls")));

/// The published answers are wanted when the work word is 0, or exactly a filter that allows
/// every answered call. A `false` from the space leaves the state for the next enter.
fn settle_answers(ctx: &mut ThreadContext) {
    let work = ctx.thread.work();
    let (answered, _, _) = ctx.thread.filter_allows();
    let wanted = MAY_ANSWER && (work == 0 || (work == SECCOMP_FILTER && answered));
    if wanted != ctx.answers.enabled && ctx.space.answers(wanted) {
        ctx.answers.enabled = wanted;
    }
}

/// A thread that published the file answers and may no longer have them takes them back: a work
/// word that is not 0 (unless a filter that allows the four file calls), a child user namespace,
/// or a file with `O_ASYNC` that the I/O of a regular file can make signal. The same for a sink's
/// `write`, by the work word and the filter's `write` flag alone.
fn settle_file_answers(ctx: &mut ThreadContext) {
    let held = ctx.answers.published & (published::FILE_CALLS | published::SINK_WRITE);
    if held == 0 {
        return;
    }
    if held & published::FILE_CALLS != 0 && !may_have_file_answers(ctx) {
        for call in [nr::READ, nr::PREAD64, nr::LSEEK, nr::FSTAT] {
            ctx.space.publish(u64::from(call), None);
        }
        ctx.answers.published &= !published::FILE_CALLS;
    }
    if held & published::SINK_WRITE != 0 && !may_have_sink_answer(ctx) {
        ctx.space.publish(u64::from(nr::WRITE), None);
        ctx.answers.published &= !published::SINK_WRITE;
    }
}

/// Whether the thread may have the four file answers: no work bit, or only a filter that always
/// allows the four calls whatever their arguments; not in a child user namespace (the sentry
/// writes that namespace's IDs into an `fstat`); and no file with `O_ASYNC` of every kind.
pub fn may_have_file_answers(ctx: &ThreadContext) -> bool {
    let work = ctx.thread.work();
    let (_, files, _) = ctx.thread.filter_allows();
    MAY_ANSWER
        && (work == 0 || (work == SECCOMP_FILTER && files))
        && !ctx.thread.creds.in_child_userns()
        && !io::async_signals_regular_io(&ctx.kernel)
}

/// Whether the thread may have the answer of a sink's `write`: no work bit, or only a filter that
/// always allows `write`.
pub fn may_have_sink_answer(ctx: &ThreadContext) -> bool {
    let work = ctx.thread.work();
    let (_, _, write) = ctx.thread.filter_allows();
    MAY_ANSWER && (work == 0 || (work == SECCOMP_FILTER && write))
}

/// Handles one exit (step 5 of the loop).
pub fn handle_exit(ctx: &mut ThreadContext, exit: Exit) {
    match exit {
        Exit::CallFailed { errno } => {
            ctx.carry.standing_error = Some(Errno(errno));
            redo(ctx);
            ctx.carry.standing_error = None;
        }
        Exit::CallShort { count } => {
            ctx.carry.standing_count = Some(count);
            redo(ctx);
            ctx.carry.standing_count = None;
        }
        Exit::CallNotRun => redo(ctx),
        other => {
            // An armed call that the enter ran and that passed is accounted here. A kick that came
            // before the enter ran nothing: the call stays armed for the next enter, and the
            // restart below puts its number back in `rax`.
            if ctx.carry.armed {
                carried_done(ctx);
            }
            if let Exit::Syscall { nr } = other {
                syscall_exit(ctx, nr);
                return;
            }
            ctx.call.orig_rax = u64::MAX;
            match other {
                Exit::Fault {
                    signo,
                    code,
                    trap,
                    addr,
                    error,
                } => {
                    let kind = if trap == TRAP_PAGE_FAULT {
                        ExitKind::Fault
                    } else {
                        ExitKind::Exception
                    };
                    ctx.kernel.stats.exit(kind, 1);
                    signals::force_fault(ctx, signo, code, trap, addr, error);
                }
                Exit::FrameFailed => {
                    proc::exit_group(
                        ctx,
                        ExitStatus::Signaled {
                            signo: SIGSEGV,
                            core: true,
                        },
                    );
                }
                Exit::Signal => ctx.kernel.stats.exit(ExitKind::Signal, 1),
                Exit::Kick => ctx.kernel.stats.exit(ExitKind::Kick, 1),
                _ => {}
            }
        }
    }
}

/// A system call exit: counted (a local count added to the totals every 256 calls, when the
/// metrics switches are read again), the held numbers dropped unless the call may name one, then
/// served.
fn syscall_exit(ctx: &mut ThreadContext, nr: u64) {
    ctx.uncounted += 1;
    if ctx.uncounted >= BATCH {
        flush_counts(ctx);
    }
    if !keeps_held(nr) {
        fs::drop_held(ctx);
    }
    serve(ctx, nr);
}

/// Adds the uncounted exits to the totals, flushes the call metrics and reads the switches again.
/// A flush with both switches off drops the table.
pub(crate) fn flush_counts(ctx: &mut ThreadContext) {
    let stats = &ctx.kernel.stats;
    stats.exit(ExitKind::Syscall, u64::from(ctx.uncounted));
    ctx.uncounted = 0;
    if let Some(m) = ctx.metrics.as_mut() {
        m.flush(&stats.calls);
    }
    ctx.switches = stats.calls.switches();
    if ctx.switches == 0 {
        ctx.metrics = None;
    }
}

/// Whether `addr` is canonical in 48 bits.
pub const fn canonical(addr: u64) -> bool {
    let top = addr >> 47;
    top == 0 || top == 0x1_ffff
}

/// A refused enter: `EINVAL` with `rip` in the user half and a stack pointer that is not
/// canonical forces `SIGBUS` (`si_code` 128, address 0, trap 12), as the kernel's own return to
/// such a stack faults; any other refusal ends the process by `SIGSEGV`.
pub fn refused_enter(ctx: &mut ThreadContext, errno: Errno) {
    ctx.call.orig_rax = u64::MAX;
    if errno == Errno::EINVAL && ctx.regs.rip < USER_TOP && !canonical(ctx.regs.rsp) {
        signals::force_fault(ctx, SIGBUS, SI_KERNEL, TRAP_STACK_SEGMENT, 0, 0);
    } else {
        proc::exit_group(
            ctx,
            ExitStatus::Signaled {
                signo: SIGSEGV,
                core: false,
            },
        );
    }
}

/// The thread's end (step 7): unless another thread made its end, a traced thread takes the
/// ptrace exit event; the uncounted calls go to the total and the call metrics flush; the end
/// word goes from free to held. A thread whose end word says "elsewhere" drops what it holds alone
/// and does nothing more; otherwise it runs its end.
pub fn end(ctx: &mut ThreadContext) {
    if !ctx.thread.ended_elsewhere() {
        ptrace::exit_event(ctx);
    }
    flush_counts(ctx);
    ctx.metrics = None;
    if !ctx.thread.take_own_end() {
        fs::drop_cache(ctx);
        return;
    }
    proc::thread_end(ctx);
}

#[cfg(test)]
#[path = "run.test.rs"]
mod tests;
