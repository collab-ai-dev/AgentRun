use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::account::{ExitKind, SWITCH_CALLS, SWITCH_LATENCY};
use crate::log::{Level, Limit};
use crate::platform::Errno;
use crate::sys::{CallTable, nr};
use crate::task::Credentials;
use crate::testhost::{HostLog, TestHost, World};

const SUM: u32 = 7;
const FAIL: u32 = 8;
const RESTART: u32 = 9;
const FINAL: u32 = 10;
const FIXED: u32 = 11;

fn sum(ctx: &mut ThreadContext) -> SysResult<u64> {
    let mut v = 0;
    for i in (0..6).rev() {
        v = v * 10 + ctx.arg(i);
    }
    Ok(v)
}

fn fail(_ctx: &mut ThreadContext) -> SysResult<u64> {
    Err(Errno::EBADF)
}

fn restart(_ctx: &mut ThreadContext) -> SysResult<u64> {
    Err(Errno::ERESTARTSYS)
}

fn final_rax(ctx: &mut ThreadContext) -> SysResult<u64> {
    ctx.set_final_rax(0x1234);
    Ok(999)
}

fn read_count(ctx: &mut ThreadContext) -> SysResult<u64> {
    match ctx.arg(2) {
        9 => Err(Errno::EINVAL),
        5 => Err(Errno::EIO),
        n => Ok(n),
    }
}

fn table() -> CallTable {
    let mut t = CallTable::empty();
    t.handle(SUM, sum);
    t.handle(FAIL, fail);
    t.handle(RESTART, restart);
    t.handle(FINAL, final_rax);
    t.handle(nr::READ, read_count);
    t.refuse(FIXED, Errno::EPERM);
    t
}

fn world() -> World {
    World::with(TestHost::new(), table())
}

#[test]
fn a_call_is_served_with_its_registers() {
    let world = world();
    let mut ctx = world.context();
    ctx.regs.set_args([1, 2, 3, 4, 5, 6]);
    serve(&mut ctx, u64::from(SUM));
    assert_eq!(ctx.regs.rax, 654_321);
    assert_eq!(ctx.call.nr, u64::from(SUM));
    assert_eq!(ctx.call.orig_rax, u64::from(SUM));
    assert!(!ctx.result.rax_final);
    assert_eq!(ctx.result.restart, 0);
}

#[test]
fn an_error_lands_negated() {
    let world = world();
    let mut ctx = world.context();
    serve(&mut ctx, u64::from(FAIL));
    assert_eq!(ctx.regs.rax, Errno::EBADF.to_rax());
    // A fixed arm answers its error and counts nothing.
    serve(&mut ctx, u64::from(FIXED));
    assert_eq!(ctx.regs.rax, Errno::EPERM.to_rax());
    assert_eq!(world.kernel.stats.refusals.call(u64::from(FIXED)), 0);
}

#[test]
fn every_number_without_an_arm_answers_enosys_counted_by_number() {
    let world = world();
    let mut ctx = world.context();
    for n in [300u64, 300, 511, 512, 1023, 1024, 5000, 0x4000_0000] {
        serve(&mut ctx, n);
        assert_eq!(ctx.regs.rax, Errno::ENOSYS.to_rax(), "{n}");
    }
    let refusals = &world.kernel.stats.refusals;
    assert_eq!(refusals.call(300), 2);
    assert_eq!(refusals.call(511), 1);
    assert_eq!(refusals.call(512), 1);
    assert_eq!(refusals.call(1023), 1);
    // Every number from 1,024 up, x32 numbers among them, shares one count.
    assert_eq!(refusals.call(1024), 3);
    assert_eq!(refusals.call(u64::MAX), 3);
    // The first of each count is logged.
    let logged = world.log.of("refused call");
    assert_eq!(logged.len(), 5);
    assert!(
        logged
            .iter()
            .all(|r| r.level == Level::Warn && r.limit == Limit::Refused)
    );
    assert_eq!(logged[0].fields[0], ("nr".to_owned(), "300".to_owned()));
}

#[test]
fn the_kernels_own_table_answers_enosys_where_no_subsystem_registers() {
    let world = World::new();
    let mut ctx = world.context();
    // `lookup_dcookie` has a name and no arm; 134 has no name; 1,023 is past the table.
    for n in [212u32, 134, 1023] {
        serve(&mut ctx, u64::from(n));
        assert_eq!(ctx.regs.rax, Errno::ENOSYS.to_rax());
    }
}

#[test]
fn a_final_rax_and_a_restart_code() {
    let world = world();
    let mut ctx = world.context();
    serve(&mut ctx, u64::from(FINAL));
    assert_eq!(ctx.regs.rax, 0x1234);
    assert!(ctx.result.rax_final);
    serve(&mut ctx, u64::from(RESTART));
    assert_eq!(ctx.result.restart, 512);
    assert!(!ctx.result.rax_final);
    serve(&mut ctx, u64::from(SUM));
    assert_eq!(ctx.result.restart, 0);
}

#[test]
fn the_identity_is_worn_once_and_again_after_a_change() {
    let world = world();
    let mut ctx = world.context();
    serve(&mut ctx, u64::from(SUM));
    serve(&mut ctx, u64::from(SUM));
    let wears = |w: &World| {
        w.host
            .log()
            .into_iter()
            .filter(|l| matches!(l, HostLog::Wear(_)))
            .count()
    };
    assert_eq!(wears(&world), 1);
    let mut changed = (*ctx.thread.creds.get()).clone();
    changed.fsuid = 1000;
    drop(ctx.thread.creds.commit(Arc::new(changed)));
    serve(&mut ctx, u64::from(SUM));
    assert_eq!(wears(&world), 2);
    let last = world
        .host
        .log()
        .into_iter()
        .rev()
        .find(|l| matches!(l, HostLog::Wear(_)));
    assert!(matches!(last, Some(HostLog::Wear(Some(id))) if id.fsuid == 1000));
}

#[test]
fn a_failed_wear_ends_the_process_by_sigkill_before_the_call() {
    let world = world();
    let mut ctx = world.context();
    world.host.fail_wears(1);
    ctx.regs.set_args([1, 0, 0, 0, 0, 0]);
    ctx.regs.rax = 0;
    serve(&mut ctx, u64::from(SUM));
    // The handler did not run: `rax` holds the call number, not its answer.
    assert_eq!(ctx.regs.rax, u64::from(SUM));
    let exiting = ctx.process.state.lock().exiting;
    assert_eq!(
        exiting,
        Some(crate::task::ExitStatus::Signaled {
            signo: 9,
            core: false
        })
    );
    assert!(ctx.process.attention());
    assert_eq!(ctx.worn, Worn::Unknown);
}

#[test]
fn io_is_accounted_by_the_call() {
    let world = world();
    let mut ctx = world.context();
    for count in [100u64, 9, 5, 28] {
        ctx.regs.set_args([3, 0x1000, count, 0, 0, 0]);
        serve(&mut ctx, u64::from(nr::READ));
    }
    // EINVAL counts nothing; another error counts a call of 0 bytes.
    assert_eq!(ctx.thread.io_counts.read(), [3, 128, 0, 0]);
}

#[test]
fn call_metrics_count_and_time_while_on() {
    let world = world();
    world.host.set_cycle_step(300);
    let mut ctx = world.context();
    serve(&mut ctx, u64::from(SUM));
    assert!(
        ctx.metrics.is_none(),
        "while both switches are off no table is made"
    );
    world
        .kernel
        .stats
        .calls
        .set_switches(SWITCH_CALLS | SWITCH_LATENCY);
    ctx.switches = world.kernel.stats.calls.switches();
    serve(&mut ctx, u64::from(SUM));
    serve(&mut ctx, 600);
    let m = ctx
        .metrics
        .as_ref()
        .map(|m| (m.slot(SUM as usize), m.slot(511)));
    assert_eq!(m, Some((1, 1)));
    crate::run::flush_counts(&mut ctx);
    let calls = &world.kernel.stats.calls;
    assert_eq!(calls.calls[SUM as usize].load(Ordering::Relaxed), 1);
    assert_eq!(calls.calls[511].load(Ordering::Relaxed), 1);
    assert_eq!(calls.count.load(Ordering::Relaxed), 2);
    // 300 cycles fall in bucket 1.
    assert_eq!(calls.buckets[1].load(Ordering::Relaxed), 2);
    assert_eq!(world.kernel.stats.exits(ExitKind::Syscall), 0);
}

#[test]
fn a_redo_serves_the_call_itself() {
    fn probe(ctx: &mut ThreadContext) -> SysResult<u64> {
        let standing = ctx.carry.standing_error.map_or(0, |e| e.0 as u64);
        Ok(u64::from(ctx.carry.serve_yourself) * 100 + standing)
    }
    let mut t = CallTable::empty();
    t.handle(SUM, probe);
    let world = World::with(TestHost::new(), t);
    let mut ctx = world.context();
    serve(&mut ctx, u64::from(SUM));
    assert_eq!(ctx.regs.rax, 0);
    ctx.carry.standing_error = Some(Errno::EAGAIN);
    redo(&mut ctx);
    assert_eq!(ctx.regs.rax, 111);
    assert_eq!(standing_error(&ctx), Some(Errno::EAGAIN));
}

#[test]
fn a_carried_calls_answer_is_accounted_at_the_next_exit() {
    let world = world();
    let mut ctx = world.context();
    ctx.call.nr = u64::from(nr::READ);
    ctx.carry.armed = true;
    world.space_of(&ctx).set_call_done(Ok(64));
    carried_done(&mut ctx);
    assert!(!ctx.carry.armed);
    assert_eq!(ctx.thread.io_counts.read(), [1, 64, 0, 0]);
}

#[test]
fn credentials_of_a_root_context() {
    let world = world();
    let ctx = world.context();
    let creds = ctx.thread.creds.get();
    assert_eq!(*creds, Credentials::root());
}

#[test]
fn the_kept_credentials_give_way_to_a_change_before_the_next_call() {
    use crate::context::CredsRef;
    let world = world();
    let mut ctx = world.context();
    serve(&mut ctx, u64::from(SUM));
    assert!(matches!(ctx.creds(), CredsRef::Kept(_)));
    let mut changed = (*ctx.thread.creds.get()).clone();
    changed.fsuid = 1000;
    drop(ctx.thread.creds.commit(Arc::new(changed)));
    // The change is seen at once, before any call keeps it.
    let now = ctx.creds();
    assert!(matches!(now, CredsRef::Read(_)));
    assert_eq!(now.fsuid, 1000);
    drop(now);
    serve(&mut ctx, u64::from(SUM));
    let kept = ctx.creds();
    assert!(matches!(kept, CredsRef::Kept(_)));
    assert_eq!(kept.fsuid, 1000);
}
