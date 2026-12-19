use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::kernel::KernelEvent;
use crate::platform::Exit;
use crate::sys::CallTable;
use crate::task::thread::{END_ELSEWHERE, IN_APPLICATION, WORK_TRACED};
use crate::testhost::{SpaceLog, TestHost, World};

/// The signal the thread forced on itself: the context's slot, else the thread's queue.
fn forced(ctx: &mut ThreadContext) -> Option<crate::signals::SigInfo> {
    ctx.signals
        .forced
        .take()
        .or_else(|| ctx.thread.signals.pending.take(0))
}

const PROBE: u32 = 400;

fn probe(ctx: &mut ThreadContext) -> SysResult<u64> {
    let standing = ctx.carry.standing_error.map_or(0, |e| e.0 as u64);
    let count = ctx.carry.standing_count.unwrap_or(0);
    Ok(u64::from(ctx.carry.serve_yourself) * 1_000_000 + standing * 1000 + count)
}

fn world() -> World {
    let mut t = CallTable::empty();
    t.handle(PROBE, probe);
    World::with(TestHost::new(), t)
}

#[test]
fn a_system_call_exit_is_served() {
    let world = world();
    let mut ctx = world.context();
    handle_exit(&mut ctx, Exit::Syscall { nr: 333 });
    assert_eq!(ctx.regs.rax, Errno::ENOSYS.to_rax());
    assert_eq!(ctx.call.orig_rax, 333);
    assert_eq!(world.kernel.stats.refusals.call(333), 1);
    handle_exit(
        &mut ctx,
        Exit::Syscall {
            nr: u64::from(PROBE),
        },
    );
    assert_eq!(ctx.regs.rax, 0);
}

#[test]
fn system_call_exits_are_added_once_in_256() {
    let world = world();
    let mut ctx = world.context();
    for _ in 0..255 {
        handle_exit(
            &mut ctx,
            Exit::Syscall {
                nr: u64::from(PROBE),
            },
        );
    }
    assert_eq!(world.kernel.stats.exits(ExitKind::Syscall), 0);
    handle_exit(
        &mut ctx,
        Exit::Syscall {
            nr: u64::from(PROBE),
        },
    );
    assert_eq!(world.kernel.stats.exits(ExitKind::Syscall), 256);
    handle_exit(
        &mut ctx,
        Exit::Syscall {
            nr: u64::from(PROBE),
        },
    );
    end(&mut ctx);
    assert_eq!(world.kernel.stats.exits(ExitKind::Syscall), 257);
}

#[test]
fn held_numbers_stay_only_for_a_call_that_may_name_one() {
    let world = world();
    let mut ctx = world.context();
    ctx.carry.held = [5, 6];
    handle_exit(
        &mut ctx,
        Exit::Syscall {
            nr: u64::from(nr::READ),
        },
    );
    assert_eq!(ctx.carry.held, [5, 6]);
    handle_exit(
        &mut ctx,
        Exit::Syscall {
            nr: u64::from(PROBE),
        },
    );
    assert_eq!(ctx.carry.held, [-1, -1]);
}

#[test]
fn a_fault_is_forced_as_its_signal() {
    let world = world();
    let mut ctx = world.context();
    handle_exit(
        &mut ctx,
        Exit::Fault {
            signo: 11,
            code: 1,
            trap: 14,
            addr: 0xdead,
            error: 6,
        },
    );
    assert_eq!(world.kernel.stats.exits(ExitKind::Fault), 1);
    assert_eq!(ctx.call.orig_rax, u64::MAX);
    let info = forced(&mut ctx);
    assert_eq!(
        info.map(|i| (i.signo, i.code, i.trap, i.addr, i.error)),
        Some((11, 1, 14, 0xdead, 6))
    );
    handle_exit(
        &mut ctx,
        Exit::Fault {
            signo: 4,
            code: 2,
            trap: 6,
            addr: 0x1000,
            error: 0,
        },
    );
    assert_eq!(world.kernel.stats.exits(ExitKind::Exception), 1);
}

#[test]
fn a_signal_and_a_kick_are_counted_only() {
    let world = world();
    let mut ctx = world.context();
    ctx.call.orig_rax = 5;
    handle_exit(&mut ctx, Exit::Signal);
    handle_exit(&mut ctx, Exit::Kick);
    handle_exit(&mut ctx, Exit::Kick);
    assert_eq!(world.kernel.stats.exits(ExitKind::Signal), 1);
    assert_eq!(world.kernel.stats.exits(ExitKind::Kick), 2);
    assert_eq!(ctx.call.orig_rax, u64::MAX);
    assert!(!ctx.result.ends);
}

#[test]
fn a_carried_calls_failures_are_served_again() {
    let world = world();
    let mut ctx = world.context();
    handle_exit(
        &mut ctx,
        Exit::Syscall {
            nr: u64::from(PROBE),
        },
    );
    ctx.call.orig_rax = u64::from(PROBE);
    handle_exit(&mut ctx, Exit::CallFailed { errno: 11 });
    assert_eq!(ctx.regs.rax, 1_011_000);
    handle_exit(&mut ctx, Exit::CallShort { count: 40 });
    assert_eq!(ctx.regs.rax, 1_000_040);
    handle_exit(&mut ctx, Exit::CallNotRun);
    assert_eq!(ctx.regs.rax, 1_000_000);
    // The three keep the original `rax`.
    assert_eq!(ctx.call.orig_rax, u64::from(PROBE));
    assert_eq!(ctx.carry.standing_error, None);
    assert_eq!(ctx.carry.standing_count, None);
}

#[test]
fn a_failed_frame_ends_the_process_with_a_core() {
    let world = world();
    let mut ctx = world.context();
    handle_exit(&mut ctx, Exit::FrameFailed);
    assert!(ctx.result.ends);
    let exiting = ctx.process.state.lock().exiting;
    assert_eq!(
        exiting,
        Some(ExitStatus::Signaled {
            signo: 11,
            core: true
        })
    );
}

#[test]
fn a_refused_enter() {
    let world = world();
    let mut ctx = world.context();
    ctx.regs.rip = 0x40_1000;
    ctx.regs.rsp = 0x8000_0000_0000_0000;
    refused_enter(&mut ctx, Errno::EINVAL);
    let info = forced(&mut ctx);
    assert_eq!(
        info.map(|i| (i.signo, i.code, i.trap, i.addr)),
        Some((7, 128, 12, 0))
    );
    assert!(!ctx.result.ends);
    refused_enter(&mut ctx, Errno::EPERM);
    assert!(ctx.result.ends);
    let exiting = ctx.process.state.lock().exiting;
    assert_eq!(
        exiting,
        Some(ExitStatus::Signaled {
            signo: 11,
            core: false
        })
    );
    assert!(canonical(0x7fff_ffff_ffff));
    assert!(canonical(0xffff_8000_0000_0000));
    assert!(!canonical(0x8000_0000_0000));
}

#[test]
fn the_guarded_enter_does_not_enter_an_interrupted_thread() {
    let world = world();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    let mut count = 0;
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    assert_eq!(guarded_enter(&mut ctx, &mut count), Ok(Exit::Kick));
    assert_eq!(space.enters.load(Ordering::SeqCst), 0);
    assert_eq!(ctx.thread.progress(), 1 << 32);
    ctx.thread.interrupted.store(false, Ordering::SeqCst);
    assert_eq!(guarded_enter(&mut ctx, &mut count), Ok(Exit::Kick));
    assert_eq!(space.enters.load(Ordering::SeqCst), 1);
    assert_eq!(ctx.thread.progress(), 2 << 32);
    assert_eq!(ctx.thread.progress() & IN_APPLICATION, 0);
    // The answers are turned on once, at the first enter of a thread with no work.
    assert_eq!(guarded_enter(&mut ctx, &mut count), Ok(Exit::Kick));
    let turns: Vec<SpaceLog> = space
        .log()
        .into_iter()
        .filter(|l| matches!(l, SpaceLog::Answers(_)))
        .collect();
    assert_eq!(turns, [SpaceLog::Answers(true)]);
    assert!(ctx.answers.enabled);
}

#[test]
fn a_traced_thread_turns_its_answers_off_and_takes_back_file_answers() {
    let world = world();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    let mut count = 0;
    let _ = guarded_enter(&mut ctx, &mut count);
    ctx.answers.published = crate::context::published::FILE_CALLS;
    ctx.thread.set_work(WORK_TRACED, false, false, false);
    let _ = guarded_enter(&mut ctx, &mut count);
    assert!(!ctx.answers.enabled);
    assert_eq!(ctx.answers.published, 0);
    let taken_back = space
        .log()
        .iter()
        .filter(|l| matches!(l, SpaceLog::Publish(_, None)))
        .count();
    assert_eq!(taken_back, 4);
}

#[test]
fn a_space_with_nothing_to_turn_is_asked_again() {
    let world = world();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.set_answers_turn(false);
    let mut count = 0;
    let _ = guarded_enter(&mut ctx, &mut count);
    let _ = guarded_enter(&mut ctx, &mut count);
    let turns = space
        .log()
        .iter()
        .filter(|l| matches!(l, SpaceLog::Answers(true)))
        .count();
    assert_eq!(turns, 2);
    assert!(!ctx.answers.enabled);
}

#[test]
fn the_loop_serves_each_exit_until_a_fault_ends_the_process() {
    let world = world();
    let mut ctx = world.context();
    let pid = ctx.process.id();
    let space = world.space_of(&ctx);
    space.script_exits([
        Ok(Exit::Syscall {
            nr: u64::from(PROBE),
        }),
        Ok(Exit::Signal),
        Ok(Exit::Fault {
            signo: 11,
            code: 1,
            trap: 14,
            addr: 8,
            error: 4,
        }),
    ]);
    run(&mut ctx);
    assert_eq!(space.enters.load(Ordering::SeqCst), 3);
    assert!(!ctx.thread.alive());
    // The process ended by its fault's default action, and process 1 reaped it.
    let status = ExitStatus::Signaled {
        signo: 11,
        core: true,
    };
    assert_eq!(world.events.all(), [KernelEvent::Exited { pid, status }]);
    let t = world.kernel.table.lock();
    assert!(t.process(pid).is_none());
    assert!(t.thread(pid).is_none());
    assert_eq!(t.in_use(), 0);
}

#[test]
fn a_thread_whose_end_was_made_elsewhere_serves_no_exit() {
    let world = world();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    ctx.thread.end.store(END_ELSEWHERE, Ordering::SeqCst);
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    run(&mut ctx);
    assert_eq!(space.enters.load(Ordering::SeqCst), 0);
    // It makes no end of its own: it stays in the table for the thread that made its end.
    assert!(world.kernel.table.lock().thread(ctx.thread.id()).is_some());
    assert!(world.events.all().is_empty());
}

#[test]
fn a_kill_from_another_thread_ends_the_loop() {
    let world = world();
    let mut ctx = world.context();
    let kernel = Arc::clone(&world.kernel);
    let process = Arc::clone(&ctx.process);
    let space = world.space_of(&ctx);
    // The first enter's exit lets the test kill the process from outside.
    space.script_exits([Ok(Exit::Kick)]);
    crate::proc::kill_process(
        &kernel,
        &process,
        ExitStatus::Signaled {
            signo: 9,
            core: false,
        },
    );
    run(&mut ctx);
    assert_eq!(
        world.events.all(),
        [KernelEvent::Exited {
            pid: process.id(),
            status: ExitStatus::Signaled {
                signo: 9,
                core: false
            }
        }]
    );
}

#[test]
fn the_test_of_a_kept_number_answers_as_the_list() {
    for n in 0..1024u64 {
        let listed = u32::try_from(n).is_ok_and(|k| KEEPS_HELD.contains(&k));
        assert_eq!(keeps_held(n), listed, "call {n}");
    }
    // A number past 32 bits whose low bits name a listed call, and the largest, keep nothing.
    assert_eq!(KEEPS_HELD.len(), 12);
    for k in KEEPS_HELD {
        assert!(!keeps_held((1u64 << 32) | u64::from(k)), "call {k}");
    }
    assert!(!keeps_held(u64::MAX));
}

#[test]
fn a_kick_before_the_enter_leaves_its_carried_call_armed_and_restarts_it_by_its_number() {
    let world = world();
    let mut ctx = world.context();
    ctx.call.nr = u64::from(nr::READ);
    ctx.call.orig_rax = u64::from(nr::READ);
    ctx.carry.armed = true;
    // The kick came before the enter ran the call: nothing is answered.
    handle_exit(&mut ctx, Exit::Kick);
    assert!(ctx.carry.armed);
    assert_eq!(ctx.thread.io_counts.read(), [0, 0, 0, 0]);
    assert_eq!(ctx.call.orig_rax, u64::MAX);
    // A restart with no signal pending, through delivery, puts the call's number back and backs
    // `rip` over the `syscall`.
    ctx.result.restart = 512;
    ctx.regs.rip = 0x4000;
    crate::signals::deliver(&mut ctx);
    assert_eq!(ctx.regs.rax, u64::from(nr::READ));
    assert_eq!(ctx.regs.rip, 0x3ffe);
    // And applied on its own, as a handler's absence asks.
    ctx.regs.rip = 0x1000;
    ctx.result.restart = 512;
    crate::signals::apply_restart(&mut ctx, None);
    assert_eq!(ctx.regs.rax, u64::from(nr::READ));
    assert_eq!(ctx.regs.rip, 0x0ffe);
    // The next kick finds the call done: it is accounted and disarmed.
    world.space_of(&ctx).set_call_done(Ok(64));
    handle_exit(&mut ctx, Exit::Kick);
    assert!(!ctx.carry.armed);
    assert_eq!(ctx.thread.io_counts.read(), [1, 64, 0, 0]);
}
