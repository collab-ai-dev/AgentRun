use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::ipc::ns::{IPC_CREAT, IPC_PRIVATE};
use crate::ipc::tests::{call, context_of, space};
use crate::ipc::{let_go_undo, new_namespace, set_namespace};
use crate::platform::SpaceCore;
use crate::testhost::World;

const OPS: u64 = 0x20000;
const BUF: u64 = 0x30000;

fn ops(world: &World, ctx: &ThreadContext, list: &[(u16, i16, i16)]) -> u64 {
    let mut b = Vec::new();
    for &(n, op, flags) in list {
        b.extend_from_slice(&n.to_le_bytes());
        b.extend_from_slice(&op.to_le_bytes());
        b.extend_from_slice(&flags.to_le_bytes());
    }
    space(world, ctx).poke(OPS, &b);
    list.len() as u64
}

fn semop_list(
    world: &World,
    ctx: &mut ThreadContext,
    id: i32,
    list: &[(u16, i16, i16)],
) -> SysResult<u64> {
    let n = ops(world, ctx, list);
    call(ctx, semop, &[id as u64, OPS, n])
}

fn set(ctx: &mut ThreadContext, n: u64) -> i32 {
    call(ctx, semget, &[IPC_PRIVATE as u64, n, 0o600]).unwrap() as i32
}

fn val(ctx: &mut ThreadContext, id: i32, n: u64) -> u64 {
    call(ctx, semctl, &[id as u64, n, GETVAL as u64]).unwrap()
}

#[test]
fn semget_checks_counts_and_sizes() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(call(&mut ctx, semget, &[0, 32_001, 0]), Err(Errno::EINVAL));
    assert_eq!(
        call(&mut ctx, semget, &[0, u64::MAX, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, semget, &[0, 0, 0]), Err(Errno::EINVAL));
    let id = call(&mut ctx, semget, &[5, 3, (IPC_CREAT | 0o600) as u64]).unwrap();
    assert_eq!(call(&mut ctx, semget, &[5, 4, 0]), Err(Errno::EINVAL));
    assert_eq!(call(&mut ctx, semget, &[5, 0, 0]), Ok(id));
    let ns = crate::ipc::namespace(&ctx);
    assert_eq!(ns.semaphores.load(Ordering::SeqCst), 3);
}

#[test]
fn one_count_holds_the_semaphores_of_all_namespaces() {
    let world = World::new();
    let mut ctx = world.context();
    let shared = Arc::clone(world.kernel.ipc.shared());
    shared.semaphores.store(SEMMNS - 2, Ordering::SeqCst);
    let made = new_namespace(&world.kernel, 0).unwrap();
    drop(set_namespace(&ctx.thread, made));
    assert_eq!(call(&mut ctx, semget, &[0, 3, 0]), Err(Errno::ENOSPC));
    let id = set(&mut ctx, 2);
    assert_eq!(shared.semaphores.load(Ordering::SeqCst), SEMMNS);
    call(&mut ctx, semctl, &[id as u64, 0, IPC_RMID as u64]).unwrap();
    assert_eq!(shared.semaphores.load(Ordering::SeqCst), SEMMNS - 2);
}

#[test]
fn operations_go_all_or_nothing() {
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 2);
    semop_list(&world, &mut ctx, id, &[(0, 2, 0)]).unwrap();
    // The second would go negative: nothing changes.
    assert_eq!(
        semop_list(
            &world,
            &mut ctx,
            id,
            &[(0, -1, 0), (1, -1, IPC_NOWAIT as i16)]
        ),
        Err(Errno::EAGAIN)
    );
    assert_eq!(val(&mut ctx, id, 0), 2);
    // A value above 32,767 answers ERANGE.
    assert_eq!(
        semop_list(&world, &mut ctx, id, &[(1, 32_767, 0), (1, 1, 0)]),
        Err(Errno::ERANGE)
    );
    assert_eq!(val(&mut ctx, id, 1), 0);
    // A wait for zero on a nonzero value blocks; IPC_NOWAIT answers EAGAIN.
    assert_eq!(
        semop_list(&world, &mut ctx, id, &[(0, 0, IPC_NOWAIT as i16)]),
        Err(Errno::EAGAIN)
    );
    semop_list(&world, &mut ctx, id, &[(0, -2, 0), (0, 0, 0)]).unwrap();
    assert_eq!(val(&mut ctx, id, 0), 0);
    assert_eq!(
        call(&mut ctx, semctl, &[id as u64, 0, GETPID as u64]),
        Ok(ctx.process.id() as u64)
    );
}

#[test]
fn semop_checks_in_order() {
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 1);
    // The count is the low 32 bits.
    let n = ops(&world, &ctx, &[(0, 1, 0)]);
    assert_eq!(
        call(&mut ctx, semop, &[id as u64, OPS, (1 << 32) | n]),
        Ok(0)
    );
    assert_eq!(
        call(&mut ctx, semop, &[id as u64, OPS, 1 << 32]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, semop, &[u64::MAX, OPS, 1]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, semop, &[id as u64, OPS, 501]),
        Err(Errno::E2BIG)
    );
    space(&world, &ctx).fault_at(OPS + 3);
    assert_eq!(
        call(&mut ctx, semop, &[id as u64, OPS, 1]),
        Err(Errno::EFAULT)
    );
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 1);
    assert_eq!(
        semop_list(&world, &mut ctx, id + 1, &[(0, 1, 0)]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        semop_list(&world, &mut ctx, id, &[(1, 1, 0)]),
        Err(Errno::EFBIG)
    );
    let mut other = context_of(&world, 1000, 1000);
    assert_eq!(
        semop_list(&world, &mut other, id, &[(0, 0, IPC_NOWAIT as i16)]),
        Err(Errno::EACCES)
    );
    // A bad timeout comes after the operations are read.
    let n = ops(&world, &ctx, &[(0, 1, 0)]);
    let mut ts = Vec::new();
    ts.extend_from_slice(&0i64.to_le_bytes());
    ts.extend_from_slice(&1_000_000_000i64.to_le_bytes());
    space(&world, &ctx).poke(BUF, &ts);
    assert_eq!(
        call(&mut ctx, semtimedop, &[id as u64, OPS, n, BUF]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn a_timeout_answers_eagain_after_the_slack() {
    let world = World::new();
    let mut ctx = world.context();
    // A slack no load outlasts between the deadline and the look: the zero timeout's end plus
    // the default 50 us slack can pass before the first look, and such a wait sleeps no time.
    ctx.thread.set_timer_slack(3_600_000_000_000);
    let id = set(&mut ctx, 1);
    let n = ops(&world, &ctx, &[(0, -1, 0)]);
    space(&world, &ctx).poke(BUF, &[0u8; 16]);
    assert_eq!(
        call(&mut ctx, semtimedop, &[id as u64, OPS, n, BUF]),
        Err(Errno::EAGAIN)
    );
    // The zero timeout still slept once.
    assert!(world.host.parks.load(Ordering::SeqCst) >= 1);
}

#[test]
fn a_signal_answers_eintr() {
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 1);
    ctx.thread
        .interrupt(&**world.kernel.host(), world.kernel.log());
    assert_eq!(
        semop_list(&world, &mut ctx, id, &[(0, -1, 0)]),
        Err(Errno::EINTR)
    );
}

#[test]
fn undo_adjustments_are_bounded_and_applied_at_the_last_holder() {
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 2);
    semop_list(&world, &mut ctx, id, &[(0, 5, SEM_UNDO), (1, 3, 0)]).unwrap();
    semop_list(&world, &mut ctx, id, &[(0, -2, SEM_UNDO)]).unwrap();
    assert_eq!(val(&mut ctx, id, 0), 3);
    // An adjustment outside -32,768 to 32,767 answers ERANGE, and nothing changes.
    semop_list(&world, &mut ctx, id, &[(1, 32_000, 0)]).unwrap();
    semop_list(&world, &mut ctx, id, &[(1, -32_003, SEM_UNDO)]).unwrap();
    assert_eq!(
        semop_list(&world, &mut ctx, id, &[(1, 765, 0), (1, -765, SEM_UNDO)]),
        Err(Errno::ERANGE)
    );
    assert_eq!(val(&mut ctx, id, 1), 0);
    semop_list(&world, &mut ctx, id, &[(1, 32_000, 0)]).unwrap();
    // A second holder (CLONE_SYSVSEM) keeps the record.
    let record = ctx.process.state.lock().ipc.undo.clone().unwrap();
    let held = record.hold();
    let_go_undo(&world.kernel, &ctx.process);
    assert_eq!(val(&mut ctx, id, 0), 3);
    // The last holder applies: 3 - 3 = 0 for the first; 32,000 + 32,003 clamps to 32,767 for
    // the second.
    held.let_go(&**world.kernel.host(), 77);
    assert_eq!(val(&mut ctx, id, 0), 0);
    assert_eq!(val(&mut ctx, id, 1), 32_767);
    assert_eq!(
        call(&mut ctx, semctl, &[id as u64, 1, GETPID as u64]),
        Ok(77)
    );
}

#[test]
fn setval_and_setall_clear_the_adjustments() {
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 2);
    semop_list(&world, &mut ctx, id, &[(0, 4, SEM_UNDO), (1, 4, SEM_UNDO)]).unwrap();
    call(&mut ctx, semctl, &[id as u64, 0, SETVAL as u64, 9]).unwrap();
    assert_eq!(
        call(&mut ctx, semctl, &[id as u64, 0, SETVAL as u64, 32_768]),
        Err(Errno::ERANGE)
    );
    assert_eq!(
        call(&mut ctx, semctl, &[id as u64, 2, SETVAL as u64, 1]),
        Err(Errno::EINVAL)
    );
    let_go_undo(&world.kernel, &ctx.process);
    assert_eq!(val(&mut ctx, id, 0), 9);
    assert_eq!(val(&mut ctx, id, 1), 0);
    // SETALL and GETALL take unsigned shorts; a value above 32,767 answers ERANGE.
    space(&world, &ctx).poke(BUF, &[1, 0, 2, 0]);
    call(&mut ctx, semctl, &[id as u64, 0, SETALL as u64, BUF]).unwrap();
    space(&world, &ctx).poke(BUF, &[0, 0x80, 2, 0]);
    assert_eq!(
        call(&mut ctx, semctl, &[id as u64, 0, SETALL as u64, BUF]),
        Err(Errno::ERANGE)
    );
    call(&mut ctx, semctl, &[id as u64, 0, GETALL as u64, BUF + 8]).unwrap();
    let mut b = [0u8; 4];
    space(&world, &ctx).read(BUF + 8, &mut b).unwrap();
    assert_eq!(b, [1, 0, 2, 0]);
}

#[test]
fn a_change_of_ipc_namespace_applies_the_undo_record() {
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 1);
    semop_list(&world, &mut ctx, id, &[(0, 2, SEM_UNDO)]).unwrap();
    let first = crate::ipc::namespace(&ctx);
    // unshare(CLONE_NEWIPC) by a process of one thread: the record goes, then the namespace.
    let made = new_namespace(&world.kernel, 0).unwrap();
    let_go_undo(&world.kernel, &ctx.process);
    drop(set_namespace(&ctx.thread, made));
    let obj = first.sem.lock().by_id(id).unwrap();
    assert_eq!(obj.state.lock().inner.values(), vec![0]);
}

#[test]
fn ncnt_and_zcnt_count_blocked_operations_and_a_change_wakes_them() {
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 1);
    let mut waiter = context_of(&world, 0, 0);
    let thread = Arc::clone(&waiter.thread);
    let n = ops(&world, &waiter, &[(0, -1, 0)]);
    let handle = std::thread::spawn(move || call(&mut waiter, semop, &[id as u64, OPS, n]));
    while !thread.waiting() {
        // A wait that ended before it slept fails here instead of hanging the test.
        assert!(!handle.is_finished(), "the waiter answered before it slept");
        std::thread::yield_now();
    }
    assert_eq!(
        call(&mut ctx, semctl, &[id as u64, 0, GETNCNT as u64]),
        Ok(1)
    );
    assert_eq!(
        call(&mut ctx, semctl, &[id as u64, 0, GETZCNT as u64]),
        Ok(0)
    );
    semop_list(&world, &mut ctx, id, &[(0, 1, 0)]).unwrap();
    assert_eq!(handle.join().unwrap(), Ok(0));
    assert_eq!(val(&mut ctx, id, 0), 0);
    assert_eq!(
        call(&mut ctx, semctl, &[id as u64, 0, GETNCNT as u64]),
        Ok(0)
    );
}

#[test]
fn a_removal_wakes_a_wait_with_eidrm() {
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 1);
    let mut waiter = context_of(&world, 0, 0);
    let thread = Arc::clone(&waiter.thread);
    let n = ops(&world, &waiter, &[(0, -1, 0)]);
    let handle = std::thread::spawn(move || call(&mut waiter, semop, &[id as u64, OPS, n]));
    while !thread.waiting() {
        // A wait that ended before it slept fails here instead of hanging the test.
        assert!(!handle.is_finished(), "the waiter answered before it slept");
        std::thread::yield_now();
    }
    call(&mut ctx, semctl, &[id as u64, 0, IPC_RMID as u64]).unwrap();
    assert_eq!(handle.join().unwrap(), Err(Errno::EIDRM));
}

#[test]
fn semctl_stat_info_and_ownership() {
    let world = World::new();
    let mut ctx = world.context();
    let id = set(&mut ctx, 3);
    call(&mut ctx, semctl, &[id as u64, 0, IPC_STAT as u64, BUF]).unwrap();
    let mut ds = [0u8; DS_SIZE];
    space(&world, &ctx).read(BUF, &mut ds).unwrap();
    assert_eq!(crate::ipc::ns::get_u64(&ds, 80), 3);
    assert_eq!(
        call(&mut ctx, semctl, &[0, 0, SEM_STAT as u64, BUF]),
        Ok(id as u64)
    );
    assert_eq!(call(&mut ctx, semctl, &[0, 0, SEM_INFO as u64, BUF]), Ok(0));
    let mut info = [0u8; INFO_SIZE];
    space(&world, &ctx).read(BUF, &mut info).unwrap();
    assert_eq!(i32::from_le_bytes(info[28..32].try_into().unwrap()), 1);
    assert_eq!(i32::from_le_bytes(info[36..40].try_into().unwrap()), 3);
    let mut other = context_of(&world, 1000, 1000);
    assert_eq!(
        call(&mut other, semctl, &[id as u64, 0, IPC_STAT as u64, BUF]),
        Err(Errno::EACCES)
    );
    assert_eq!(
        call(&mut other, semctl, &[0, 0, SEM_STAT_ANY as u64, BUF]),
        Ok(id as u64)
    );
    assert_eq!(
        call(&mut other, semctl, &[id as u64, 0, IPC_RMID as u64]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        call(&mut ctx, semctl, &[id as u64, 0, 99]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, semctl, &[u64::MAX, 0, IPC_RMID as u64]),
        Err(Errno::EINVAL)
    );
}
