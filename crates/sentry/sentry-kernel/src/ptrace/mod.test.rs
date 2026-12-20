use std::time::{Duration, Instant};

use super::requests::{USER_REGS_SIZE, user_regs};
use super::*;
use crate::context::ThreadContext;
use crate::platform::{Errno, Regs};
use crate::serve::serve;
use crate::signals::{SIGTRAP, SIGUSR1, deliver};
use crate::sys::nr;
use crate::testhost::World;

const BUF: u64 = 0x10_0000;

fn sys(ctx: &mut ThreadContext, nr: u32, args: &[u64]) -> i64 {
    let mut a = [0u64; 6];
    a[..args.len()].copy_from_slice(args);
    ctx.regs.set_args(a);
    serve(ctx, u64::from(nr));
    ctx.regs.rax as i64
}

fn err(e: Errno) -> i64 {
    -i64::from(e.0)
}

fn ptrace(ctx: &mut ThreadContext, request: u64, pid: i32, addr: u64, data: u64) -> i64 {
    sys(ctx, nr::PTRACE, &[request, pid as u32 as u64, addr, data])
}

fn regs_of(ctx: &ThreadContext) -> Vec<u64> {
    let mut b = vec![0u8; USER_REGS_SIZE];
    ctx.space.read(BUF, &mut b).unwrap();
    b.chunks_exact(8)
        .map(|c| u64::from_ne_bytes(c.try_into().unwrap()))
        .collect()
}

/// Waits until the tracer's wait reports a stop; answers its status.
fn stopped(tracer: &ThreadContext) -> i32 {
    let start = Instant::now();
    loop {
        if let Some(r) = wait_tracees(tracer, None, 0) {
            return r.status;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "no stop");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_register_order_and_the_refusals_of_a_set() {
    let r = Regs {
        r15: 1,
        rax: 2,
        rdi: 3,
        rip: 4,
        rflags: 0x246,
        rsp: 5,
        fsbase: 6,
        ..Regs::default()
    };
    let w = user_regs(&r, 39);
    assert_eq!(w[0], 1);
    assert_eq!(w[10], 2);
    assert_eq!(w[14], 3);
    assert_eq!(w[15], 39);
    assert_eq!(w[16], 4);
    assert_eq!(w[17], 0x33);
    assert_eq!(w[18], 0x246);
    assert_eq!(w[19], 5);
    assert_eq!(w[20], 0x2b);
    assert_eq!(w[21], 6);
    assert_eq!(w.len() * 8, USER_REGS_SIZE);
}

#[test]
fn attach_checks() {
    let world = World::new();
    let mut tracer = world.context();
    let own = tracer.thread.id();
    assert_eq!(
        ptrace(&mut tracer, PTRACE_ATTACH, own, 0, 0),
        err(Errno::EPERM)
    );
    assert_eq!(
        ptrace(&mut tracer, PTRACE_SEIZE, 3_999_000, 0, 0),
        err(Errno::ESRCH)
    );
    let tracee = world.context();
    let tid = tracee.thread.id();
    assert_eq!(
        ptrace(&mut tracer, PTRACE_SEIZE, tid, 0, 0x20_0000),
        err(Errno::EIO),
        "PTRACE_O_SUSPEND_SECCOMP"
    );
    assert_eq!(
        ptrace(&mut tracer, PTRACE_SEIZE, tid, 8, 0),
        err(Errno::EIO)
    );
    // No trace yet: every other request answers ESRCH.
    assert_eq!(
        ptrace(&mut tracer, PTRACE_CONT, tid, 0, 0),
        err(Errno::ESRCH)
    );
    assert_eq!(ptrace(&mut tracer, PTRACE_ATTACH, tid, 0, 0), 0);
    assert!(tracee.thread.work() & crate::task::thread::WORK_TRACED != 0);
    assert!(tracee.thread.signals.pending.has(crate::signals::SIGSTOP));
    assert!(tracee.thread.interrupted());
    assert_eq!(
        ptrace(&mut tracer, PTRACE_ATTACH, tid, 0, 0),
        err(Errno::EPERM),
        "traced already"
    );
    // Not stopped: requests that need a stop answer ESRCH; INTERRUPT of an attach EIO.
    assert_eq!(
        ptrace(&mut tracer, PTRACE_GETREGS, tid, 0, BUF),
        err(Errno::ESRCH)
    );
    assert_eq!(
        ptrace(&mut tracer, PTRACE_INTERRUPT, tid, 0, 0),
        err(Errno::EIO)
    );
}

#[test]
fn a_tracer_and_its_tracee_through_syscall_stops() {
    let world = World::new();
    let mut tracer = world.context();
    let tracee = world.context();
    let tid = tracee.thread.id();
    assert_eq!(
        ptrace(
            &mut tracer,
            PTRACE_SEIZE,
            tid,
            0,
            u64::from(PTRACE_O_TRACESYSGOOD)
        ),
        0
    );
    assert_eq!(ptrace(&mut tracer, PTRACE_INTERRUPT, tid, 0, 0), 0);
    let run = std::thread::spawn(move || {
        let mut t = tracee;
        deliver(&mut t);
        let r = sys(&mut t, nr::GETTIMEOFDAY, &[0, 0]);
        (r, t)
    });
    // The interrupt's stop: EVENT_STOP.
    let code = SIGTRAP as i32 | (PTRACE_EVENT_STOP as i32) << 8;
    assert_eq!(stopped(&tracer), 0x7f | code << 8);
    assert!(
        wait_tracees(&tracer, None, 0).is_none(),
        "a stop is reported once"
    );
    assert_eq!(ptrace(&mut tracer, PTRACE_GETSIGINFO, tid, 0, BUF), 0);
    assert_eq!(ptrace(&mut tracer, PTRACE_SYSCALL, tid, 0, 0), 0);
    // The entry stop: TRACESYSGOOD, rax -ENOSYS, the call in orig_rax.
    let sysgood = SIGTRAP as i32 | 0x80;
    assert_eq!(stopped(&tracer), 0x7f | sysgood << 8);
    assert_eq!(ptrace(&mut tracer, PTRACE_GETREGS, tid, 0, BUF), 0);
    let w = regs_of(&tracer);
    assert_eq!(w[15], u64::from(nr::GETTIMEOFDAY));
    assert_eq!(w[10], Errno::ENOSYS.to_rax());
    // A set with a bad segment changes nothing.
    let mut bad = w.clone();
    bad[17] = 0x23;
    let bytes: Vec<u8> = bad.iter().flat_map(|v| v.to_ne_bytes()).collect();
    world.space_of(&tracer).poke(BUF + 0x400, &bytes);
    assert_eq!(
        ptrace(&mut tracer, PTRACE_SETREGS, tid, 0, BUF + 0x400),
        err(Errno::EIO)
    );
    assert_eq!(
        ptrace(&mut tracer, PTRACE_POKEUSR, tid, 848, 0),
        0,
        "a debug register takes 0"
    );
    assert_eq!(
        ptrace(&mut tracer, PTRACE_POKEUSR, tid, 880, 0),
        err(Errno::EIO)
    );
    assert_eq!(
        ptrace(&mut tracer, PTRACE_PEEKUSR, tid, 3, BUF),
        err(Errno::EIO)
    );
    assert_eq!(
        ptrace(&mut tracer, PTRACE_SINGLESTEP, tid, 0, 0),
        err(Errno::EIO)
    );
    // GET_SYSCALL_INFO at the entry.
    assert_eq!(
        ptrace(&mut tracer, PTRACE_GET_SYSCALL_INFO, tid, 88, BUF + 0x800),
        80
    );
    assert_eq!(ptrace(&mut tracer, PTRACE_SYSCALL, tid, 0, 0), 0);
    // The exit stop: the call's answer.
    assert_eq!(stopped(&tracer), 0x7f | sysgood << 8);
    assert_eq!(ptrace(&mut tracer, PTRACE_GETREGS, tid, 0, BUF), 0);
    assert_eq!(regs_of(&tracer)[10], 0);
    // The tracer changes the answer at the exit stop.
    assert_eq!(ptrace(&mut tracer, PTRACE_POKEUSR, tid, 10 * 8, 1234), 0);
    assert_eq!(ptrace(&mut tracer, PTRACE_CONT, tid, 0, 0), 0);
    let (r, t) = run.join().unwrap();
    assert_eq!(r, 1234);
    assert!(t.thread.work() & crate::task::thread::WORK_SYSCALL_STOPS == 0);
    // The tracer's end detaches its tracee.
    release_tracer(&world.kernel, &tracer.thread, &tracer.process);
    assert!(t.thread.ptrace.get().is_none());
    assert_eq!(t.thread.work() & crate::task::thread::WORK_TRACE_MASK, 0);
}

#[test]
fn a_signal_delivery_stop_and_the_signal_the_tracer_names() {
    let world = World::new();
    let mut tracer = world.context();
    let tracee = world.context();
    let tid = tracee.thread.id();
    assert_eq!(ptrace(&mut tracer, PTRACE_SEIZE, tid, 0, 0), 0);
    let _ = tracee.thread.signals.pending.push(
        crate::signals::SigInfo::kernel(SIGUSR1),
        u64::MAX,
        false,
    );
    let run = std::thread::spawn(move || {
        let mut t = tracee;
        deliver(&mut t);
        t
    });
    assert_eq!(stopped(&tracer), 0x7f | (SIGUSR1 as i32) << 8);
    assert_eq!(ptrace(&mut tracer, PTRACE_GETSIGINFO, tid, 0, BUF), 0);
    let mut b = [0u8; 4];
    tracer.space.read(BUF, &mut b).unwrap();
    assert_eq!(i32::from_ne_bytes(b), SIGUSR1 as i32);
    // The tracer takes the signal away.
    assert_eq!(ptrace(&mut tracer, PTRACE_CONT, tid, 0, 0), 0);
    let t = run.join().unwrap();
    assert!(!t.result.ends);
    assert!(t.thread.signals.pending.is_empty());
}

#[test]
fn the_end_of_a_tracee_of_another_parent_is_told_once_and_leaves_the_tracer() {
    let world = World::new();
    let mut tracer = world.context();
    let mut tracee = world.context();
    let tid = tracee.thread.id();
    assert_eq!(ptrace(&mut tracer, PTRACE_SEIZE, tid, 0, 0), 0);
    assert_ne!(tracee.thread.work() & crate::task::thread::WORK_TRACED, 0);
    tracee.process.state.lock().exiting = Some(crate::task::ExitStatus::Exited(9));
    exit_event(&mut tracee);
    assert!(tracee.process.state.lock().held_for_tracer);
    let r =
        wait_tracees(&tracer, None, crate::proc::wait::WEXITED).unwrap_or_else(|| panic!("no end"));
    assert_eq!(r.status, 9 << 8);
    assert_eq!(r.code, crate::signals::CLD_EXITED);
    assert!(wait_tracees(&tracer, None, crate::proc::wait::WEXITED).is_none());
    assert!(tracer.process.ptrace.tracees.lock().is_empty());
    assert!(tracee.thread.ptrace.get().is_none());
    assert_eq!(
        tracee.thread.work() & crate::task::thread::WORK_TRACE_MASK,
        0
    );
    // The parent hears now.
    assert!(!tracee.process.state.lock().held_for_tracer);
}

#[test]
fn a_blocked_signal_the_tracer_names_waits_once() {
    use crate::signals::{SIGUSR2, SigInfo};
    use std::sync::atomic::Ordering;
    let world = World::new();
    let mut tracer = world.context();
    let mut tracee = world.context();
    let tid = tracee.thread.id();
    assert_eq!(ptrace(&mut tracer, PTRACE_SEIZE, tid, 0, 0), 0);
    tracee
        .thread
        .signals
        .blocked
        .store(crate::task::pending::bit(SIGUSR2), Ordering::SeqCst);
    for round in 0..3 {
        let _ = tracee
            .thread
            .signals
            .pending
            .push(SigInfo::kernel(SIGUSR1), u64::MAX, false);
        let run = std::thread::spawn(move || {
            let mut t = tracee;
            deliver(&mut t);
            t
        });
        assert_eq!(
            stopped(&tracer),
            0x7f | (SIGUSR1 as i32) << 8,
            "round {round}"
        );
        assert_eq!(
            ptrace(&mut tracer, PTRACE_CONT, tid, 0, u64::from(SIGUSR2)),
            0
        );
        tracee = run.join().unwrap();
        assert!(!tracee.result.ends);
        assert!(tracee.thread.signals.pending.has(SIGUSR2));
        assert_eq!(tracee.thread.signals.pending.len(), 1, "round {round}");
    }
}
