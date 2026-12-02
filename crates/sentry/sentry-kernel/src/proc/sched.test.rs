use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::platform::SpaceCore;
use crate::sys::Handler;
use crate::task::rlimit::RLIMIT_NICE;
use crate::testhost::{TestSpace, World};

fn sys(ctx: &mut ThreadContext, f: Handler, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    f(ctx)
}

fn ok(r: SysResult<u64>) -> u64 {
    r.unwrap_or_else(|e| panic!("{e}"))
}

fn read(space: &TestSpace, at: u64, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    space.read(at, &mut b).unwrap_or_else(|e| panic!("{e}"));
    b
}

fn poke(space: &TestSpace, at: u64, b: &[u8]) {
    space.write(at, b).unwrap_or_else(|e| panic!("{e}"));
}

const NEG: u64 = u64::MAX;

#[test]
fn the_word_round_trips() {
    let s = Sched {
        policy: SCHED_IDLE,
        priority: 0,
        nice: -7,
        reset_on_fork: true,
        ioprio: 0x4003,
    };
    assert_eq!(Sched::from_word(s.word()), s);
    assert_eq!(s.guest_nice(), 0);
    assert_eq!(Sched { nice: 9, ..s }.guest_nice(), 9);
}

#[test]
fn nice_is_stored_and_the_sentry_thread_never_goes_below_zero() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(ok(sys(&mut ctx, getpriority, [0, 0, 0, 0, 0, 0])), 20);
    ok(sys(&mut ctx, setpriority, [0, 0, 5, 0, 0, 0]));
    assert_eq!(ok(sys(&mut ctx, getpriority, [0, 0, 0, 0, 0, 0])), 15);
    assert_eq!(
        world
            .host
            .mm
            .nice
            .lock()
            .map(|m| m.get(&4242).copied())
            .ok()
            .flatten(),
        Some(5)
    );
    // A value past 19 is clamped.
    ok(sys(&mut ctx, setpriority, [0, 0, 100, 0, 0, 0]));
    assert_eq!(Sched::of(&ctx.thread).nice, 19);
    // RLIMIT_NICE of 0: lowering the nice answers EACCES, for root too.
    assert_eq!(
        sys(&mut ctx, setpriority, [0, 0, 3, 0, 0, 0]),
        Err(Errno::EACCES)
    );
    // With room in the limit the nice goes down, past 0 too; the sentry thread stays at 0.
    ctx.process
        .state
        .lock()
        .rlimits
        .set(RLIMIT_NICE, 40, 40)
        .unwrap_or_else(|e| panic!("{e}"));
    ok(sys(&mut ctx, setpriority, [0, 0, (-5i64) as u64, 0, 0, 0]));
    assert_eq!(ok(sys(&mut ctx, getpriority, [0, 0, 0, 0, 0, 0])), 25);
    assert_eq!(
        world
            .host
            .mm
            .nice
            .lock()
            .map(|m| m.get(&4242).copied())
            .ok()
            .flatten(),
        Some(0)
    );
    // Bad `which`, no such process.
    assert_eq!(
        sys(&mut ctx, getpriority, [3, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, setpriority, [NEG, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, getpriority, [0, 77_777, 0, 0, 0, 0]),
        Err(Errno::ESRCH)
    );
    // The caller's group and user.
    assert_eq!(ok(sys(&mut ctx, getpriority, [1, 0, 0, 0, 0, 0])), 25);
    assert_eq!(ok(sys(&mut ctx, getpriority, [2, 0, 0, 0, 0, 0])), 25);
    assert_eq!(
        sys(&mut ctx, getpriority, [2, 4321, 0, 0, 0, 0]),
        Err(Errno::ESRCH)
    );
}

#[test]
fn another_owner_answers_eperm() {
    let world = World::new();
    let mut ctx = world.context();
    let other = world.context();
    let mut c = (*other.thread.creds.get()).clone();
    (c.ruid, c.euid, c.suid, c.fsuid) = (1000, 1000, 1000, 1000);
    drop(other.thread.creds.commit(Arc::new(c)));
    let mut me = (*ctx.thread.creds.get()).clone();
    (me.ruid, me.euid, me.suid, me.fsuid) = (2000, 2000, 2000, 2000);
    drop(ctx.thread.creds.commit(Arc::new(me)));
    let pid = other.thread.id() as u64;
    world.space_of(&ctx).fault_at(0x9_0000_0000);
    assert_eq!(
        sys(&mut ctx, setpriority, [0, pid, 3, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        sys(
            &mut ctx,
            sched_setscheduler,
            [pid, 0, 0x9_0000_0000, 0, 0, 0]
        )
        .err(),
        Some(Errno::EFAULT)
    );
    poke(&world.space_of(&ctx), 0x6000, &0i32.to_le_bytes());
    assert_eq!(
        sys(
            &mut ctx,
            sched_setscheduler,
            [pid, SCHED_BATCH as u64, 0x6000, 0, 0, 0]
        ),
        Err(Errno::EPERM)
    );
}

#[test]
fn policies_are_checked_and_real_time_is_refused() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fault_at(0x9_0000_0000);
    poke(&space, 0x6000, &0i32.to_le_bytes());
    poke(&space, 0x6004, &50i32.to_le_bytes());
    let set = |ctx: &mut ThreadContext, pid: u64, policy: u64, param: u64| {
        sys(ctx, sched_setscheduler, [pid, policy, param, 0, 0, 0])
    };
    assert_eq!(set(&mut ctx, 0, NEG, 0x6000), Err(Errno::EINVAL));
    assert_eq!(set(&mut ctx, 0, 0, 0), Err(Errno::EINVAL));
    assert_eq!(set(&mut ctx, NEG, 0, 0x6000), Err(Errno::EINVAL));
    assert_eq!(set(&mut ctx, 0, 0, 0x9_0000_0000), Err(Errno::EFAULT));
    assert_eq!(set(&mut ctx, 77_777, 0, 0x6000), Err(Errno::ESRCH));
    // A priority for a normal policy, none for a real-time one, an unknown policy, SCHED_EXT.
    assert_eq!(set(&mut ctx, 0, 0, 0x6004), Err(Errno::EINVAL));
    assert_eq!(set(&mut ctx, 0, 1, 0x6000), Err(Errno::EINVAL));
    assert_eq!(set(&mut ctx, 0, 4, 0x6000), Err(Errno::EINVAL));
    assert_eq!(set(&mut ctx, 0, 7, 0x6000), Err(Errno::EINVAL));
    // A deadline with zero parameters is a bad triple.
    assert_eq!(set(&mut ctx, 0, 6, 0x6000), Err(Errno::EINVAL));
    // Real-time with a valid priority: EPERM, even root.
    assert_eq!(set(&mut ctx, 0, 1, 0x6004), Err(Errno::EPERM));
    assert_eq!(set(&mut ctx, 0, 2, 0x6004), Err(Errno::EPERM));
    // Batch with reset-on-fork is stored.
    ok(set(
        &mut ctx,
        0,
        u64::from(SCHED_BATCH | SCHED_RESET_ON_FORK),
        0x6000,
    ));
    assert_eq!(
        ok(sys(&mut ctx, sched_getscheduler, [0, 0, 0, 0, 0, 0])),
        u64::from(SCHED_BATCH | SCHED_RESET_ON_FORK)
    );
    // Clearing reset-on-fork is refused without CAP_SYS_NICE.
    assert_eq!(
        set(&mut ctx, 0, u64::from(SCHED_BATCH), 0x6000),
        Err(Errno::EPERM)
    );
    // `sched_setparam` keeps the policy.
    ok(sys(&mut ctx, sched_setparam, [0, 0x6000, 0, 0, 0, 0]));
    assert_eq!(Sched::of(&ctx.thread).policy, SCHED_BATCH);
    ok(sys(&mut ctx, sched_getparam, [0, 0x6100, 0, 0, 0, 0]));
    assert_eq!(read(&space, 0x6100, 4), 0u32.to_le_bytes());
    assert_eq!(
        sys(&mut ctx, sched_getparam, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // Idle, then back to normal: no room in RLIMIT_NICE, EPERM.
    ok(set(
        &mut ctx,
        0,
        u64::from(SCHED_IDLE | SCHED_RESET_ON_FORK),
        0x6000,
    ));
    assert_eq!(
        set(
            &mut ctx,
            0,
            u64::from(SCHED_NORMAL | SCHED_RESET_ON_FORK),
            0x6000
        ),
        Err(Errno::EPERM)
    );
}

#[test]
fn priority_bounds() {
    let world = World::new();
    let mut ctx = world.context();
    for (policy, max, min) in [
        (0, 0, 0),
        (1, 99, 1),
        (2, 99, 1),
        (3, 0, 0),
        (5, 0, 0),
        (6, 0, 0),
        (7, 0, 0),
    ] {
        assert_eq!(
            ok(sys(
                &mut ctx,
                sched_get_priority_max,
                [policy, 0, 0, 0, 0, 0]
            )),
            max
        );
        assert_eq!(
            ok(sys(
                &mut ctx,
                sched_get_priority_min,
                [policy, 0, 0, 0, 0, 0]
            )),
            min
        );
    }
    assert_eq!(
        sys(&mut ctx, sched_get_priority_max, [4, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, sched_get_priority_min, [NEG, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn attributes_follow_the_size_rules() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fault_at(0x9_0000_0000);
    let attr = |size: u32, policy: u32, flags: u64, nice: i32| {
        let mut b = vec![0u8; 64];
        b[0..4].copy_from_slice(&size.to_le_bytes());
        b[4..8].copy_from_slice(&policy.to_le_bytes());
        b[8..16].copy_from_slice(&flags.to_le_bytes());
        b[16..20].copy_from_slice(&nice.to_le_bytes());
        b
    };
    // A flag of the call, a null structure, a negative PID.
    poke(&space, 0x7000, &attr(56, 0, 0, 0));
    assert_eq!(
        sys(&mut ctx, sched_setattr, [0, 0x7000, 1, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, sched_setattr, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A size below 48 writes 56 back and answers E2BIG.
    poke(&space, 0x7000, &attr(40, 0, 0, 0));
    assert_eq!(
        sys(&mut ctx, sched_setattr, [0, 0x7000, 0, 0, 0, 0]),
        Err(Errno::E2BIG)
    );
    assert_eq!(read(&space, 0x7000, 4), 56u32.to_le_bytes());
    // A nonzero tail past 56 answers E2BIG; a zero tail passes.
    let mut big = attr(64, 0, 0, 0);
    big[60] = 1;
    poke(&space, 0x7000, &big);
    assert_eq!(
        sys(&mut ctx, sched_setattr, [0, 0x7000, 0, 0, 0, 0]),
        Err(Errno::E2BIG)
    );
    poke(&space, 0x7000, &attr(64, 0, 0, 3));
    ok(sys(&mut ctx, sched_setattr, [0, 0x7000, 0, 0, 0, 0]));
    assert_eq!(Sched::of(&ctx.thread).nice, 3);
    // Size 0 means 48; utilization clamps with a size below 56 EINVAL.
    poke(&space, 0x7000, &attr(0, 0, SCHED_FLAG_UTIL_CLAMP_MIN, 3));
    assert_eq!(
        sys(&mut ctx, sched_setattr, [0, 0x7000, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // An unknown flag; a negative policy.
    poke(&space, 0x7000, &attr(56, 0, 0x80, 3));
    assert_eq!(
        sys(&mut ctx, sched_setattr, [0, 0x7000, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    poke(&space, 0x7000, &attr(56, u32::MAX, 0, 3));
    assert_eq!(
        sys(&mut ctx, sched_setattr, [0, 0x7000, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // KEEP_POLICY with a batch policy keeps normal; KEEP_PARAMS keeps the nice.
    poke(
        &space,
        0x7000,
        &attr(56, SCHED_BATCH, SCHED_FLAG_KEEP_POLICY, 4),
    );
    ok(sys(&mut ctx, sched_setattr, [0, 0x7000, 0, 0, 0, 0]));
    assert_eq!(Sched::of(&ctx.thread).policy, SCHED_NORMAL);
    assert_eq!(Sched::of(&ctx.thread).nice, 4);
    poke(
        &space,
        0x7000,
        &attr(56, SCHED_BATCH, SCHED_FLAG_KEEP_PARAMS, 9),
    );
    ok(sys(&mut ctx, sched_setattr, [0, 0x7000, 0, 0, 0, 0]));
    assert_eq!(Sched::of(&ctx.thread).nice, 4);
    // A valid deadline triple: EPERM, even root.
    let mut dl = attr(56, SCHED_DEADLINE, 0, 0);
    dl[24..32].copy_from_slice(&1_000_000u64.to_le_bytes());
    dl[32..40].copy_from_slice(&2_000_000u64.to_le_bytes());
    dl[40..48].copy_from_slice(&4_000_000u64.to_le_bytes());
    poke(&space, 0x7000, &dl);
    assert_eq!(
        sys(&mut ctx, sched_setattr, [0, 0x7000, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    // `sched_getattr`: the size rule, the flag, then the structure and the zeros past it.
    assert_eq!(
        sys(&mut ctx, sched_getattr, [0, 0x8000, 47, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, sched_getattr, [0, 0x8000, 4097, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, sched_getattr, [0, 0x8000, 56, 1, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, sched_getattr, [NEG, 0x8000, 56, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    poke(&space, 0x8000, &[0xaa; 80]);
    ok(sys(
        &mut ctx,
        sched_getattr,
        [0, 0x8000, (1u64 << 32) | 64, 0, 0, 0],
    ));
    let got = read(&space, 0x8000, 80);
    assert_eq!(got[0..4], 56u32.to_le_bytes());
    assert_eq!(got[16..20], 4i32.to_le_bytes());
    assert_eq!(got[52..56], 1024u32.to_le_bytes());
    assert!(got[56..64].iter().all(|&b| b == 0));
    assert!(got[64..80].iter().all(|&b| b == 0xaa));
    ok(sys(&mut ctx, sched_getattr, [0, 0x9000, 48, 0, 0, 0]));
    assert_eq!(read(&space, 0x9000, 4), 48u32.to_le_bytes());
}

#[test]
fn affinity_reaches_the_sentry_thread() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fault_at(0x9_0000_0000);
    // The size rules come before the lookup.
    assert_eq!(
        sys(
            &mut ctx,
            sched_getaffinity,
            [999_999, 1025, 0x6000, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            sched_getaffinity,
            [0, (1 << 32) | 1025, 0x6000, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, sched_getaffinity, [0, 0, 0x6000, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, sched_getaffinity, [999_999, 128, 0x6000, 0, 0, 0]),
        Err(Errno::ESRCH)
    );
    assert_eq!(
        ok(sys(&mut ctx, sched_getaffinity, [0, 128, 0x6000, 0, 0, 0])),
        8
    );
    assert_eq!(read(&space, 0x6000, 1), [0x0f]);
    // A set reads the mask first (EFAULT before ESRCH), cut to the guest's size.
    assert_eq!(
        sys(
            &mut ctx,
            sched_setaffinity,
            [999_999, 8, 0x9_0000_0000, 0, 0, 0]
        ),
        Err(Errno::EFAULT)
    );
    poke(&space, 0x6100, &[0x02, 0, 0, 0, 0, 0, 0, 0, 0xff]);
    assert_eq!(
        sys(&mut ctx, sched_setaffinity, [999_999, 9, 0x6100, 0, 0, 0]),
        Err(Errno::ESRCH)
    );
    ok(sys(&mut ctx, sched_setaffinity, [0, 1024, 0x6100, 0, 0, 0]));
    let set = world
        .host
        .mm
        .affinity
        .lock()
        .map(|m| m.get(&4242).cloned())
        .ok()
        .flatten();
    assert_eq!(set.map(|m| m.len()), Some(8));
    assert_eq!(
        ok(sys(&mut ctx, sched_getaffinity, [0, 8, 0x6200, 0, 0, 0])),
        8
    );
    assert_eq!(read(&space, 0x6200, 1), [0x02]);
    // A mask of no CPU of the guest: the guest's EINVAL.
    poke(&space, 0x6300, &[0x10]);
    assert_eq!(
        sys(&mut ctx, sched_setaffinity, [0, 1, 0x6300, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn rr_interval_checks_only_the_target() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fault_at(0x9_0000_0000);
    assert_eq!(
        sys(&mut ctx, sched_rr_get_interval, [NEG, 0x6000, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            sched_rr_get_interval,
            [77_777, 0x6000, 0, 0, 0, 0]
        ),
        Err(Errno::ESRCH)
    );
    ok(sys(
        &mut ctx,
        sched_rr_get_interval,
        [0, 0x6000, 0, 0, 0, 0],
    ));
    assert_eq!(read(&space, 0x6008, 8), 100_000_000i64.to_le_bytes());
}

#[test]
fn io_priorities_are_stored() {
    let world = World::new();
    let mut ctx = world.context();
    // The default reads as best effort at the nice's level.
    assert_eq!(
        ok(sys(&mut ctx, ioprio_get, [1, 0, 0, 0, 0, 0])),
        (2 << 13) | 4
    );
    ok(sys(&mut ctx, ioprio_set, [1, 0, (3 << 13) as u64, 0, 0, 0]));
    assert_eq!(ok(sys(&mut ctx, ioprio_get, [1, 0, 0, 0, 0, 0])), 3 << 13);
    // Real time: root holds CAP_SYS_ADMIN.
    ok(sys(
        &mut ctx,
        ioprio_set,
        [1, 0, ((1 << 13) | 2) as u64, 0, 0, 0],
    ));
    // Class none with a level, an invalid class, an unknown `which`.
    assert_eq!(
        sys(&mut ctx, ioprio_set, [1, 0, 3, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, ioprio_set, [1, 0, (5 << 13) as u64, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, ioprio_set, [4, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, ioprio_get, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, ioprio_get, [1, 77_777, 0, 0, 0, 0]),
        Err(Errno::ESRCH)
    );
    // A user without CAP_SYS_ADMIN may not take the real-time class.
    let mut c = (*ctx.thread.creds.get()).clone();
    c.caps.effective = 0;
    drop(ctx.thread.creds.commit(Arc::new(c)));
    assert_eq!(
        sys(&mut ctx, ioprio_set, [1, 0, (1 << 13) as u64, 0, 0, 0]),
        Err(Errno::EPERM)
    );
}

#[test]
fn getcpu_answers_cpu_and_node_zero() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fault_at(0x9_0000_0000);
    poke(&space, 0x6000, &[0xff; 8]);
    ok(sys(&mut ctx, getcpu, [0x6000, 0x6004, 0, 0, 0, 0]));
    assert_eq!(read(&space, 0x6000, 8), [0; 8]);
    ok(sys(&mut ctx, getcpu, [0, 0, 0, 0, 0, 0]));
    assert_eq!(
        sys(&mut ctx, getcpu, [0x9_0000_0000, 0x6000, 0, 0, 0, 0]),
        Err(Errno::EFAULT)
    );
}

#[test]
fn yield_publishes_its_answer() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.fault_at(0x9_0000_0000);
    let before = world.host.mm.yields.load(Ordering::SeqCst);
    ok(sys(&mut ctx, sched_yield, [0; 6]));
    assert_eq!(world.host.mm.yields.load(Ordering::SeqCst), before + 1);
    let published = space.published();
    if !published.is_empty() {
        assert_eq!(published.get(&24), Some(&crate::platform::Answer::Yield));
    }
}

#[test]
fn a_new_task_resets_on_fork_and_copies_its_policy_and_keyring() {
    let world = World::new();
    world.host.set_spawn(crate::testhost::SpawnMode::Answer(0));
    let mut ctx = world.context();
    let s = Sched {
        policy: SCHED_BATCH,
        priority: 0,
        nice: -3,
        reset_on_fork: true,
        ioprio: 0x4001,
    };
    ctx.thread.sched.store(s.word(), Ordering::Relaxed);
    ctx.thread.mm.policy.store(2, Ordering::Relaxed);
    ok(sys(
        &mut ctx,
        crate::proc::keys::keyctl,
        [0, (-3i64) as u64, 0, 0, 0, 0],
    ));
    let pid = ok(crate::proc::clone::fork(&mut ctx)) as i32;
    let child = world.kernel.table.lock().thread(pid).cloned();
    let child = child.unwrap_or_else(|| panic!("no child thread"));
    let c = Sched::of(&child);
    assert_eq!(c.policy, SCHED_NORMAL);
    assert_eq!(c.nice, 0);
    assert!(!c.reset_on_fork);
    assert_eq!(c.ioprio, 0x4001);
    assert_eq!(child.mm.policy.load(Ordering::Relaxed), 2);
    let mine = ctx
        .thread
        .proc
        .keys
        .session
        .lock()
        .as_ref()
        .map(|k| k.serial());
    let theirs = child.proc.keys.session.lock().as_ref().map(|k| k.serial());
    assert!(mine.is_some());
    assert_eq!(mine, theirs);
}

#[test]
fn proc_stat_reads_the_scheduling_word() {
    let world = World::new();
    world.host.set_cpu(4242, 0, 0);
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    ok(sys(&mut ctx, setpriority, [0, 0, 5, 0, 0, 0]));
    poke(&space, 0x6000, &0i32.to_le_bytes());
    ok(sys(
        &mut ctx,
        sched_setscheduler,
        [0, u64::from(SCHED_BATCH), 0x6000, 0, 0, 0],
    ));
    let process = Arc::clone(&ctx.process);
    let text = crate::pseudo::proc::stat(&ctx, &process, None).unwrap_or_else(|e| panic!("{e}"));
    let text = String::from_utf8(text).unwrap_or_default();
    let rest = text.split_once(") ").map_or("", |(_, r)| r);
    let f: Vec<&str> = rest.split_whitespace().collect();
    assert_eq!(f[18 - 3..20 - 3], ["25", "5"]);
    assert_eq!(f[40 - 3..42 - 3], ["0", "3"]);
}
