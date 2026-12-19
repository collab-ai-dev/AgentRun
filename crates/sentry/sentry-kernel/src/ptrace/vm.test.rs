use std::sync::Arc;

use super::*;
use crate::platform::SpaceCore;
use crate::serve::serve;
use crate::sys::nr;
use crate::testhost::{TestSpace, World};

/// The local vectors.
const LV: u64 = 0x1000;
/// The remote vectors.
const RV: u64 = 0x8000;
/// The local bytes.
const LOCAL: u64 = 0x10_0000;
/// The remote bytes.
const REMOTE: u64 = 0x2000_0000;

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

/// A context whose thread runs in its space (the target of a copy into its own process).
fn running(world: &World) -> (ThreadContext, Arc<TestSpace>) {
    let ctx = world.context();
    ctx.thread.set_space(Some(Arc::clone(&ctx.space)));
    let space = world.space_of(&ctx);
    (ctx, space)
}

fn put_vectors(space: &TestSpace, at: u64, v: &[(u64, u64)]) {
    let bytes: Vec<u8> = v
        .iter()
        .flat_map(|&(base, len)| [base.to_ne_bytes(), len.to_ne_bytes()])
        .flatten()
        .collect();
    space.poke(at, &bytes);
}

/// `process_vm_writev` into the caller's own process, of `local` to `remote`.
fn writev(
    ctx: &mut ThreadContext,
    space: &TestSpace,
    local: &[(u64, u64)],
    remote: &[(u64, u64)],
) -> i64 {
    put_vectors(space, LV, local);
    put_vectors(space, RV, remote);
    let pid = ctx.process.id() as u64;
    sys(
        ctx,
        nr::PROCESS_VM_WRITEV,
        &[pid, LV, local.len() as u64, RV, remote.len() as u64, 0],
    )
}

#[test]
fn a_step_ends_at_the_end_of_either_range_and_of_either_page() {
    assert_eq!(step(0x1000, 100, 0x8000, 60), 60);
    assert_eq!(step(0x1000, 100_000, 0x8000, 100_000), 4096);
    assert_eq!(step(0x1ffa, 100, 0x8000, 100), 6);
    assert_eq!(step(0x1000, 100, 0x8ff0, 100), 16);
    // The caller's range the shorter, and both near their page ends: the nearer end wins.
    let far = 1u64 << 40;
    assert_eq!(step(0x1000, 60, 0x8000, 100), 60);
    assert_eq!(step(0x1ffa, far, 0x8ff0, far), 6);
    assert_eq!(step(0x1000, far, 0x8000, far), 4096);
    assert_eq!(step(0x1ffa, far, 0x8000, far), 6);
    assert_eq!(step(0x1000, far, 0x8ff0, far), 16);
    let lengths = [1, 4095, 4096, 4097, i64::MAX as u64, u64::MAX];
    for addr in [0, 1, 4095, 4096, u64::MAX - 4096, u64::MAX] {
        let remote = addr ^ 0x555;
        for ll in lengths {
            for rl in lengths {
                let n = step(addr, ll, remote, rl);
                assert!(
                    (1..=4096).contains(&n),
                    "{addr:#x} {ll:#x} {remote:#x} {rl:#x}: {n}"
                );
            }
        }
    }
    for local in [0, 1, 0xfff, 0x1000, u64::MAX - 4096, u64::MAX] {
        for remote in [0, 7, 0xffe, u64::MAX - 1, u64::MAX] {
            for (ll, rl) in [(1, 1), (u64::MAX, 1), (1, u64::MAX), (u64::MAX, u64::MAX)] {
                let n = step(local, ll, remote, rl);
                assert!((1..=4096).contains(&n), "{local:#x} {remote:#x}: {n}");
            }
        }
    }
}

#[test]
fn a_range_far_longer_than_any_memory_moves_what_the_other_side_holds() {
    let world = World::new();
    let (mut ctx, space) = running(&world);
    space.poke(LOCAL, b"hello, world");
    assert_eq!(
        writev(
            &mut ctx,
            &space,
            &[(LOCAL, 12)],
            &[(REMOTE, i64::MAX as u64)]
        ),
        12
    );
    let mut got = [0u8; 12];
    SpaceCore::read(&*space, REMOTE, &mut got).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(&got, b"hello, world");
    let many = vec![(REMOTE, i64::MAX as u64); 25];
    assert_eq!(writev(&mut ctx, &space, &[(LOCAL, 12)], &many), 12);
    // Both sides far past memory: the copy stops at the first page that faults.
    let huge = 1u64 << 40;
    space.fault_at(LOCAL + 3 * 4096 + 5);
    assert_eq!(
        writev(&mut ctx, &space, &[(LOCAL, huge)], &[(REMOTE, huge)]),
        3 * 4096
    );
    space.clear_fault();
    space.fault_at(REMOTE + 2 * 4096);
    assert_eq!(
        writev(&mut ctx, &space, &[(LOCAL, huge)], &[(REMOTE, huge)]),
        2 * 4096
    );
    space.clear_fault();
    space.fault_at(REMOTE + 100);
    assert_eq!(
        writev(&mut ctx, &space, &[(LOCAL, huge)], &[(REMOTE, huge)]),
        err(Errno::EFAULT)
    );
}

#[test]
fn a_fault_costs_the_bytes_of_its_own_page_alone() {
    let world = World::new();
    let (mut ctx, space) = running(&world);
    space.fault_at(LOCAL + 4096);
    assert_eq!(
        writev(&mut ctx, &space, &[(LOCAL + 4090, 100)], &[(REMOTE, 100)]),
        6
    );
    space.clear_fault();
    space.fault_at(REMOTE + 4096);
    assert_eq!(
        writev(&mut ctx, &space, &[(LOCAL, 100)], &[(REMOTE + 4080, 100)]),
        16
    );
}

#[test]
fn vectors_are_refused_as_the_kernel_refuses_them() {
    let world = World::new();
    let (mut ctx, space) = running(&world);
    assert_eq!(
        writev(&mut ctx, &space, &[(LOCAL, 1 << 63)], &[(REMOTE, 8)]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        writev(&mut ctx, &space, &[(LOCAL, 8)], &[(REMOTE, u64::MAX)]),
        err(Errno::EINVAL)
    );
    // Every local range is checked, even one the copy would never reach.
    assert_eq!(
        writev(
            &mut ctx,
            &space,
            &[(LOCAL, 8), (u64::MAX - 4096, 8)],
            &[(REMOTE, 8)]
        ),
        err(Errno::EFAULT)
    );
    // Empty ranges are passed on both sides.
    assert_eq!(
        writev(
            &mut ctx,
            &space,
            &[(LOCAL, 0), (LOCAL, 4), (LOCAL + 8, 0), (LOCAL + 4, 4)],
            &[(REMOTE, 0), (REMOTE, 8)]
        ),
        8
    );
    // An empty local side answers before the remote vectors are read; an empty remote side
    // answers 0.
    assert_eq!(
        writev(&mut ctx, &space, &[(LOCAL, 0)], &[(REMOTE, u64::MAX)]),
        0
    );
    assert_eq!(writev(&mut ctx, &space, &[(LOCAL, 8)], &[(REMOTE, 0)]), 0);
    let lots = vec![(LOCAL, 1); 1025];
    assert_eq!(
        writev(&mut ctx, &space, &lots, &[(REMOTE, 8)]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        writev(&mut ctx, &space, &[(LOCAL, 8)], &lots),
        err(Errno::EINVAL)
    );
    // Empty ranges on the remote side are stepped over too, one at address 0 among them.
    const L: u64 = 0x20_0000;
    const R: u64 = 0x40_0000;
    space.poke(L, &[7u8; 64]);
    assert_eq!(
        writev(
            &mut ctx,
            &space,
            &[(L, 0), (L, 5), (L, 0), (L + 5, 3)],
            &[(R, 0), (R, 2), (0, 0), (R + 2, 100)]
        ),
        8
    );
    // A count past IOV_MAX is refused before its array is read.
    put_vectors(&space, LV, &[(L, 8)]);
    put_vectors(&space, RV, &[(R, 8)]);
    let pid = ctx.process.id() as u64;
    for (lcount, rcount) in [(1025, 1), (1, 1025)] {
        assert_eq!(
            sys(
                &mut ctx,
                nr::PROCESS_VM_WRITEV,
                &[pid, LV, lcount, RV, rcount, 0]
            ),
            err(Errno::EINVAL),
            "{lcount} {rcount}"
        );
    }
}
