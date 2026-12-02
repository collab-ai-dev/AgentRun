use std::sync::atomic::Ordering;

use super::*;
use crate::mm::record::{Mapping, PROT_READ};
use crate::platform::SpaceCore;
use crate::sys::Handler;
use crate::testhost::{TestSpace, World};

fn sys(ctx: &mut ThreadContext, f: Handler, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    f(ctx)
}

fn ok(r: SysResult<u64>) -> u64 {
    r.unwrap_or_else(|e| panic!("{e}"))
}

fn poke(space: &TestSpace, at: u64, b: &[u8]) {
    space.write(at, b).unwrap_or_else(|e| panic!("{e}"));
}

fn read(space: &TestSpace, at: u64, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    space.read(at, &mut b).unwrap_or_else(|e| panic!("{e}"));
    b
}

const BASE: u64 = 0x10_0000;

fn mapped(ctx: &ThreadContext) {
    let map = ctx.process.mm.map.get();
    let mut m = map.lock();
    m.insert(Mapping::anon(BASE, BASE + 4 * PAGE, PROT_READ));
}

#[test]
fn set_mempolicy_takes_node_zero_only() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    poke(&space, 0x6000, &1u64.to_le_bytes());
    poke(&space, 0x6008, &2u64.to_le_bytes());
    poke(&space, 0x6010, &0u64.to_le_bytes());
    // Bind to node 0.
    ok(sys(
        &mut ctx,
        set_mempolicy,
        [u64::from(MPOL_BIND), 0x6000, 65, 0, 0, 0],
    ));
    assert_eq!(ctx.thread.mm.policy.load(Ordering::Relaxed), MPOL_BIND);
    // Node 1: EINVAL; an empty mask for bind: EINVAL; the default with a node: EINVAL.
    assert_eq!(
        sys(&mut ctx, set_mempolicy, [2, 0x6008, 65, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, set_mempolicy, [2, 0x6010, 65, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, set_mempolicy, [0, 0x6000, 65, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A mode past the last; both node flags; balancing with interleave.
    assert_eq!(
        sys(&mut ctx, set_mempolicy, [7, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    let both = u64::from(MPOL_BIND | MPOL_F_STATIC_NODES | MPOL_F_RELATIVE_NODES);
    assert_eq!(
        sys(&mut ctx, set_mempolicy, [both, 0x6000, 65, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    let bal = u64::from(MPOL_INTERLEAVE | MPOL_F_NUMA_BALANCING);
    assert_eq!(
        sys(&mut ctx, set_mempolicy, [bal, 0x6000, 65, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A mask past one page of bits.
    assert_eq!(
        sys(
            &mut ctx,
            set_mempolicy,
            [2, 0x6000, MAX_NODE_BITS + 2, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    // Preferred with no node is local; with a node flag it is refused.
    ok(sys(&mut ctx, set_mempolicy, [1, 0, 0, 0, 0, 0]));
    assert_eq!(ctx.thread.mm.policy.load(Ordering::Relaxed), MPOL_LOCAL);
    let pref = u64::from(MPOL_PREFERRED | MPOL_F_STATIC_NODES);
    assert_eq!(
        sys(&mut ctx, set_mempolicy, [pref, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // The default.
    ok(sys(&mut ctx, set_mempolicy, [0, 0, 0, 0, 0, 0]));
    assert_eq!(ctx.thread.mm.policy.load(Ordering::Relaxed), 0);
}

#[test]
fn get_mempolicy_reads_the_thread_or_the_mapping() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    mapped(&ctx);
    poke(&space, 0x6000, &1u64.to_le_bytes());
    ok(sys(
        &mut ctx,
        set_mempolicy,
        [u64::from(MPOL_INTERLEAVE), 0x6000, 2, 0, 0, 0],
    ));
    poke(&space, 0x7000, &[0xff; 24]);
    ok(sys(&mut ctx, get_mempolicy, [0x7000, 0x7008, 129, 0, 0, 0]));
    assert_eq!(
        read(&space, 0x7000, 4),
        (MPOL_INTERLEAVE as i32).to_le_bytes()
    );
    assert_eq!(
        read(&space, 0x7008, 16),
        [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    // The node of an interleave: 0.
    ok(sys(
        &mut ctx,
        get_mempolicy,
        [0x7000, 0, 0, 0, MPOL_F_NODE, 0],
    ));
    assert_eq!(read(&space, 0x7000, 4), 0i32.to_le_bytes());
    // An address without MPOL_F_ADDR; the allowed mask with another flag; a mask of maxnode 0.
    assert_eq!(
        sys(&mut ctx, get_mempolicy, [0x7000, 0, 0, BASE, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            get_mempolicy,
            [0x7000, 0, 0, 0, MPOL_F_MEMS_ALLOWED | MPOL_F_NODE, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, get_mempolicy, [0x7000, 0x7008, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A mapping with no policy reads the default, not the thread's; an unmapped address EFAULT.
    ok(sys(
        &mut ctx,
        get_mempolicy,
        [0x7000, 0, 0, BASE, MPOL_F_ADDR, 0],
    ));
    assert_eq!(read(&space, 0x7000, 4), 0i32.to_le_bytes());
    assert_eq!(
        sys(
            &mut ctx,
            get_mempolicy,
            [0x7000, 0, 0, BASE + 64 * PAGE, MPOL_F_ADDR, 0]
        ),
        Err(Errno::EFAULT)
    );
    // A maxnode within a word of the top writes no byte and answers 0.
    poke(&space, 0x7100, &[0xee; 8]);
    ok(sys(
        &mut ctx,
        get_mempolicy,
        [0, 0x7100, u64::MAX - 10, 0, 0, 0],
    ));
    assert_eq!(read(&space, 0x7100, 8), [0xee; 8]);
    // A copy past one page EINVAL.
    assert_eq!(
        sys(&mut ctx, get_mempolicy, [0, 0x7100, 40_000, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn mbind_records_on_each_mapping() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    mapped(&ctx);
    poke(&space, 0x6000, &1u64.to_le_bytes());
    // Bind the second and third pages: the record splits, the policy reads back by address.
    ok(sys(
        &mut ctx,
        mbind,
        [BASE + PAGE, 2 * PAGE, 2, 0x6000, 2, 0],
    ));
    ok(sys(
        &mut ctx,
        get_mempolicy,
        [0x7000, 0, 0, BASE + PAGE, MPOL_F_ADDR, 0],
    ));
    assert_eq!(read(&space, 0x7000, 4), 2i32.to_le_bytes());
    ok(sys(
        &mut ctx,
        get_mempolicy,
        [0x7000, 0, 0, BASE, MPOL_F_ADDR, 0],
    ));
    assert_eq!(read(&space, 0x7000, 4), 0i32.to_le_bytes());
    assert_eq!(ctx.process.mm.map.get().lock().count(), 3);
    // Flags, MOVE_ALL, alignment, a wrapping end, a length of 0.
    assert_eq!(
        sys(&mut ctx, mbind, [BASE, PAGE, 2, 0x6000, 2, 8]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mbind, [BASE, PAGE, 2, 0x6000, 2, 4]),
        Err(Errno::EPERM)
    );
    assert_eq!(
        sys(&mut ctx, mbind, [BASE + 1, PAGE, 2, 0x6000, 2, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            mbind,
            [u64::MAX - PAGE + 1, 2 * PAGE, 2, 0x6000, 2, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(ok(sys(&mut ctx, mbind, [BASE, 0, 2, 0x6000, 2, 0])), 0);
    // A hole: EFAULT for a policy, none for the default.
    assert_eq!(
        sys(&mut ctx, mbind, [BASE, 8 * PAGE, 2, 0x6000, 2, 0]),
        Err(Errno::EFAULT)
    );
    ok(sys(&mut ctx, mbind, [BASE, 8 * PAGE, 0, 0, 0, 0]));
    ok(sys(
        &mut ctx,
        get_mempolicy,
        [0x7000, 0, 0, BASE + PAGE, MPOL_F_ADDR, 0],
    ));
    assert_eq!(read(&space, 0x7000, 4), 0i32.to_le_bytes());
    // The splits past the count of mappings.
    ctx.kernel.mm.max_map_count.store(1, Ordering::Relaxed);
    assert_eq!(
        sys(&mut ctx, mbind, [BASE + PAGE, PAGE, 2, 0x6000, 2, 0]),
        Err(Errno::ENOMEM)
    );
}
