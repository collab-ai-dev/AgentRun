//! The end in a thread's place.
//!
//! A `SIGKILL`, a group exit and an exec reach a thread as a kick, which ends no killable sleep of
//! the guest kernel (a read of a network filesystem whose server does not answer). So after its
//! kicks the caller **looks** at the process's threads, and another sentry thread makes the end of
//! each one that sleeps so, in its place:
//!
//! 1. A look reads the threads, whether the process exits, whether it is killed (`SIGKILL` pending
//!    in its queue or a thread's) and the thread that execs; a process that does none of the three
//!    has nothing to look at.
//! 2. Each thread but the exec's, in its application and not ended elsewhere, is asked how its
//!    sentry thread sleeps. One in a killable sleep of a killed process that no group exit marked
//!    yet makes the group exit of a thread that took the signal; then the claim is tried, and a
//!    claim that stands makes the end.
//! 3. While a thread is **inside** (in its application, neither claimed nor in an uninterruptible
//!    sleep) and less than 1 ms passed, the caller looks again every 20 us. Then, when a thread
//!    could still start a killable sleep (**later**: it runs, sleeps uninterruptibly, or its claim
//!    went back) and no exec ends the threads, a later-look thread, one a process, looks after
//!    1 ms, then twice as long each time, at most 1 s, while the process still ends.
//!
//! **The claim** refuses a thread with no sentry thread, a traced one and one that owes a `vfork`
//! parent its release; it needs the progress word "in application" and a killable sleep, takes the
//! end word from free to claiming, reads the sleep, the word and the traced bit again, and stands
//! when all three are unchanged. While the word says claiming the thread cannot pass its own end,
//! so the CPU time and the I/O counts are read there.
//!
//! **The end** runs on a plain sentry thread of its own (or the claimer's, when none starts): it
//! wears the ended thread's file identity (the sentry's own where that fails), releases its
//! `vfork` parent, ends the traces it holds as a tracer, walks its robust list and releases its
//! child-TID word through the address space of its last enter, gives it a private copy of its
//! filesystem context, closes its descriptor table when it holds it last, and makes the end visible
//! with the counts read at the claim.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::platform::{Space, TaskSleep};
use crate::serve::wear_identity;
use crate::signals::SIGKILL;
use crate::task::thread::{END_ELSEWHERE, IN_APPLICATION, WORK_TRACED};
use crate::task::{ExitStatus, Process, Thread};
use crate::{fs, futex, pseudo, ptrace};

/// How long the caller looks again while a thread is inside, and how often.
pub const LOOK_WITHIN_NS: u64 = 1_000_000;
pub const LOOK_PERIOD_NS: u64 = 20_000;
/// The later-look thread's first pause and its longest.
pub const LATER_FIRST_NS: u64 = 1_000_000;
pub const LATER_LONGEST_NS: u64 = 1_000_000_000;

/// What the claimer read while the thread slept: its CPU time (user, system) and its I/O counts.
/// Context switches are not read: only a thread reads its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClaimRead {
    pub cpu: (u64, u64),
    pub io: [u64; 4],
}

/// What one look found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The process exits, is killed, or a thread execs.
    pub ends: bool,
    /// A thread is in its application, neither claimed nor in an uninterruptible sleep.
    pub inside: bool,
    /// A thread in its application can still start a killable sleep.
    pub later: bool,
    /// A thread execs: no later-look thread starts, the exec looks again itself.
    pub exec: bool,
    /// The threads this look ended in their place.
    pub ended: usize,
}

/// The looks after a caller's kicks: a `SIGKILL` sent to `process`, a group exit of it, an exec
/// of one of its threads. Returns after at most 1 ms of looks; a later-look thread goes on where
/// a thread may still start a killable sleep.
pub fn end_in_place(kernel: &Kernel, process: &Arc<Process>) {
    let start = kernel.now_ns();
    loop {
        let l = look(kernel, process);
        if !l.ends {
            return;
        }
        if !l.inside || kernel.now_ns().saturating_sub(start) >= LOOK_WITHIN_NS {
            if l.later && !l.exec {
                later_looks(kernel, process);
            }
            return;
        }
        pause(kernel, LOOK_PERIOD_NS);
    }
}

/// Whether `SIGKILL` waits in the process's queue or a thread's.
fn killed(process: &Process, threads: &[Arc<Thread>]) -> bool {
    process.signals.pending.has(SIGKILL) || threads.iter().any(|t| t.signals.pending.has(SIGKILL))
}

/// One look: steps 1 and 2, and the two facts of step 3.
pub fn look(kernel: &Kernel, process: &Arc<Process>) -> Look {
    let (threads, mut exiting, exec_tid) = {
        let s = process.state.lock();
        (s.threads.clone(), s.exiting.is_some(), s.exec_tid)
    };
    let killed = killed(process, &threads);
    let mut out = Look {
        exec: exec_tid != 0,
        ..Look::default()
    };
    if !exiting && !killed && exec_tid == 0 {
        return out;
    }
    out.ends = true;
    let host = kernel.host();
    for t in &threads {
        if t.id() == exec_tid || !t.in_application() || t.end_word() == END_ELSEWHERE {
            continue;
        }
        let tid = t.host_tid();
        let sleep = if tid > 0 {
            host.task_sleep(tid)
        } else {
            TaskSleep::Other
        };
        match sleep {
            TaskSleep::Killable => {
                if killed && !exiting && exec_tid == 0 {
                    // The group exit a thread that took the signal would make.
                    super::kill_process(
                        kernel,
                        process,
                        ExitStatus::Signaled {
                            signo: SIGKILL,
                            core: false,
                        },
                    );
                    exiting = true;
                }
                if claim(kernel, process, t) {
                    out.ended += 1;
                } else {
                    out.inside = true;
                    out.later = true;
                }
            }
            TaskSleep::Uninterruptible => out.later = true,
            TaskSleep::Running => {
                out.inside = true;
                out.later = true;
            }
            TaskSleep::Interruptible | TaskSleep::Other => out.inside = true,
        }
    }
    out
}

/// The claim of a thread's end; a claim that stood has started the end.
fn claim(kernel: &Kernel, process: &Arc<Process>, thread: &Arc<Thread>) -> bool {
    let host = kernel.host();
    let Some(me) = kernel.proc.me.get().and_then(std::sync::Weak::upgrade) else {
        return false;
    };
    let tid = thread.host_tid();
    if tid <= 0 || thread.work() & WORK_TRACED != 0 || thread.proc.vfork.lock().is_some() {
        return false;
    }
    let Some(space) = thread.space() else {
        return false;
    };
    let progress = thread.progress();
    if progress & IN_APPLICATION == 0 || host.task_sleep(tid) != TaskSleep::Killable {
        return false;
    }
    let mut read = ClaimRead::default();
    let stood = thread.claim_end(|| {
        let still = host.task_sleep(tid) == TaskSleep::Killable
            && thread.progress() == progress
            && thread.work() & WORK_TRACED == 0;
        if still {
            read = ClaimRead {
                cpu: thread.cpu_times(&**host).unwrap_or_default(),
                io: thread.io_counts.total(&**host),
            };
        }
        still
    });
    if stood {
        start_end(me, process, thread, space, read);
    }
    stood
}

/// The end of a claimed thread.
struct EndJob {
    kernel: Arc<Kernel>,
    process: Arc<Process>,
    thread: Arc<Thread>,
    space: Arc<dyn Space>,
    read: ClaimRead,
}

/// Starts the end on a plain sentry thread: the end closes descriptors, and the close of a FUSE
/// file waits for its daemon, while the killer's own call returns at once. Where no thread starts,
/// the claimer makes the end itself.
fn start_end(
    kernel: Arc<Kernel>,
    process: &Arc<Process>,
    thread: &Arc<Thread>,
    space: Arc<dyn Space>,
    read: ClaimRead,
) {
    let host = Arc::clone(kernel.host());
    let job = Arc::new(Lock::with_class(
        Some(EndJob {
            kernel,
            process: Arc::clone(process),
            thread: Arc::clone(thread),
            space,
            read,
        }),
        "proc::EndJob",
    ));
    let theirs = Arc::clone(&job);
    let started = host.spawn(Box::new(move || {
        if let Some(j) = theirs.swap(None) {
            make_end(j);
        }
    }));
    if started.is_err()
        && let Some(j) = job.swap(None)
    {
        make_end(j);
    }
}

/// The end itself, in its order.
fn make_end(job: EndJob) {
    let EndJob {
        kernel,
        process,
        thread,
        space,
        read,
    } = job;
    let mut ctx = ThreadContext::new(
        Arc::clone(&kernel),
        Arc::clone(&thread),
        Arc::clone(&process),
        Arc::clone(&space),
    );
    // 1. The ended thread's file identity, which a FUSE daemon reads from each flush and release.
    if wear_identity(&mut ctx).is_err() {
        let _ = kernel.host().wear(None);
    }
    // 2. The `vfork` parent.
    super::release_vfork(&ctx);
    // 3. The traces it holds as a tracer.
    ptrace::release_tracer(&kernel, &thread, &process);
    // 4. The robust list and the child-TID word, through the space of its last enter.
    let tid = process.pidns().local_id(thread.id()).unwrap_or(0);
    futex::thread_exit(&kernel, &thread, &space, tid as u32);
    // 5. A private copy of its filesystem context: it lives on while it sleeps.
    let copy = Arc::new(thread.fs.context.get().copy());
    drop(thread.fs.context.replace(copy));
    // 6. The end made visible, with the counts read at the claim.
    fs::end_thread_files(&mut ctx);
    pseudo::deliver_hangups(&kernel);
    super::exit::end_thread_counted(&kernel, &process, &thread, Some(read));
}

/// Starts the later-look thread of a process, one at a time: it looks after 1 ms, then twice as
/// long each time, at most 1 s, until a look finds no thread that may still start a killable
/// sleep, or the process no longer ends; then it clears the flag. A thread that cannot start
/// clears it at once.
fn later_looks(kernel: &Kernel, process: &Arc<Process>) {
    if process.later_look().swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(me) = kernel.proc.me.get().and_then(std::sync::Weak::upgrade) else {
        process.later_look().store(false, Ordering::SeqCst);
        return;
    };
    let p = Arc::clone(process);
    let started = kernel.host().spawn(Box::new(move || {
        let mut wait = LATER_FIRST_NS;
        loop {
            pause(&me, wait);
            let l = look(&me, &p);
            if !l.ends || !l.later || l.exec {
                break;
            }
            wait = (wait * 2).min(LATER_LONGEST_NS);
        }
        p.later_look().store(false, Ordering::SeqCst);
    }));
    if started.is_err() {
        process.later_look().store(false, Ordering::SeqCst);
    }
}

/// A pause of `ns` on a word no one wakes.
pub(crate) fn pause(kernel: &Kernel, ns: u64) {
    let word = AtomicU32::new(0);
    let until = kernel.now_ns().saturating_add(ns);
    loop {
        let now = kernel.now_ns();
        if now >= until {
            return;
        }
        kernel.host().park(&word, 0, Some(until - now));
    }
}

#[cfg(test)]
#[path = "in_place.test.rs"]
mod tests;
