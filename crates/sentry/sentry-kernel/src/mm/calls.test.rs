use std::sync::Arc;

use super::*;
use crate::mm::record::{LOWEST, Named, PROT_NONE};
use crate::platform::SpaceCore;
use crate::sys::Handler;
use crate::task::rlimit::RLIMIT_DATA;
use crate::testhost::mm::MmOp;
use crate::testhost::{TestSpace, World};

const RW: u64 = (PROT_READ | PROT_WRITE) as u64;
const R: u64 = PROT_READ as u64;
const ANON: u64 = (MAP_PRIVATE | MAP_ANONYMOUS) as u64;

fn sys(ctx: &mut ThreadContext, f: Handler, args: [u64; 6]) -> SysResult<u64> {
    ctx.regs.set_args(args);
    f(ctx)
}

fn ok(r: SysResult<u64>) -> u64 {
    r.unwrap_or_else(|e| panic!("{e}"))
}

/// The record and the space hold the same pages with the same protections.
fn agree(ctx: &ThreadContext, space: &TestSpace) {
    let map = ctx.process.mm.map.get();
    let m = map.lock();
    let mut pages = std::collections::BTreeMap::new();
    for r in m.iter() {
        let mut a = r.start;
        while a < r.end {
            pages.insert(a, r.prot);
            a += PAGE;
        }
    }
    if let Err(e) = m.check() {
        panic!("{e}");
    }
    assert_eq!(pages, space.pages());
}

/// Sets `RLIMIT_DATA` (soft and hard) and publishes it, as `setrlimit` does.
fn set_data_limit(ctx: &ThreadContext, bytes: u64) {
    let mut s = ctx.process.state.lock();
    ok(s.rlimits.set(RLIMIT_DATA, bytes, bytes).map(|()| 0));
    ctx.process.publish_limits(&s.rlimits);
}

fn setup() -> (World, ThreadContext, Arc<TestSpace>) {
    let world = World::new();
    let ctx = world.context();
    let space = world.space_of(&ctx);
    (world, ctx, space)
}

#[test]
fn mmap_places_top_down_and_records() {
    let (_w, mut ctx, space) = setup();
    let top = ctx.process.mm.map.get().lock().layout.mmap_top;
    let a = ok(sys(&mut ctx, mmap, [0, 3 * PAGE, RW, ANON, u64::MAX, 0]));
    assert_eq!(a, top - 3 * PAGE);
    let b = ok(sys(&mut ctx, mmap, [0, 100, R, ANON, u64::MAX, 0]));
    assert_eq!(b, a - PAGE);
    agree(&ctx, &space);
    // A free hint is taken, rounded down.
    let h = ok(sys(
        &mut ctx,
        mmap,
        [0x1000_0123, PAGE, R, ANON, u64::MAX, 0],
    ));
    assert_eq!(h, 0x1000_0000);
    // A hint below the lowest placed address is not.
    let low = ok(sys(&mut ctx, mmap, [0x1000, PAGE, R, ANON, u64::MAX, 0]));
    assert!(low > LOWEST);
    agree(&ctx, &space);
}

#[test]
fn mmap_refusals_in_order() {
    let (world, mut ctx, _space) = setup();
    // An unaligned offset; a protection bit outside RWX.
    assert_eq!(
        sys(&mut ctx, mmap, [0, PAGE, R, ANON, 0, 1]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mmap, [0, PAGE, 8, ANON, 0, 0]),
        Err(Errno::EINVAL)
    );
    // The type.
    assert_eq!(
        sys(&mut ctx, mmap, [0, PAGE, R, u64::from(MAP_ANONYMOUS), 0, 0]),
        Err(Errno::EINVAL)
    );
    // Huge pages: refused and counted.
    let huge = ANON | u64::from(MAP_HUGETLB);
    assert_eq!(
        sys(&mut ctx, mmap, [0, PAGE, R, huge, 0, 0]),
        Err(Errno::ENOMEM)
    );
    assert_eq!(
        sys(&mut ctx, mmap, [0, 0, R, huge, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(world.kernel.stats.refusals.kind(RefusalKind::HugeMap), 2);
    // Anonymous shared-validate.
    let sv = u64::from(MAP_SHARED_VALIDATE | MAP_ANONYMOUS);
    assert_eq!(
        sys(&mut ctx, mmap, [0, PAGE, R, sv, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A length of 0; one past the top.
    assert_eq!(
        sys(&mut ctx, mmap, [0, 0, R, ANON, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mmap, [0, u64::MAX, R, ANON, 0, 0]),
        Err(Errno::ENOMEM)
    );
    // Fixed: unaligned, past the top, no-replace over a mapping, a reserved range.
    let fixed = ANON | u64::from(MAP_FIXED);
    assert_eq!(
        sys(&mut ctx, mmap, [0x1000_0010, PAGE, R, fixed, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mmap, [USER_TOP, PAGE, R, fixed, 0, 0]),
        Err(Errno::ENOMEM)
    );
    ok(sys(&mut ctx, mmap, [0x1000_0000, PAGE, R, fixed, 0, 0]));
    let noreplace = ANON | u64::from(MAP_FIXED_NOREPLACE);
    assert_eq!(
        sys(&mut ctx, mmap, [0x1000_0000, PAGE, R, noreplace, 0, 0]),
        Err(Errno::EEXIST)
    );
    let reserved = crate::testhost::RESERVED.0;
    assert_eq!(
        sys(&mut ctx, mmap, [reserved, PAGE, R, fixed, 0, 0]),
        Err(Errno::ENOMEM)
    );
    // A file mapping waits for the descriptor table's lookup.
    assert_eq!(
        sys(&mut ctx, mmap, [0, PAGE, R, u64::from(MAP_PRIVATE), 3, 0]),
        Err(Errno::EBADF)
    );
}

#[test]
fn a_fixed_map_replaces_and_splits_and_counts_once_against_rlimit_as() {
    let (_w, mut ctx, space) = setup();
    let fixed = ANON | u64::from(MAP_FIXED);
    let base = 0x2000_0000;
    ok(sys(&mut ctx, mmap, [base, 4 * PAGE, R, fixed, 0, 0]));
    ok(sys(&mut ctx, mmap, [base + PAGE, PAGE, RW, fixed, 0, 0]));
    let m = ctx.process.mm.map.get();
    assert_eq!(m.lock().count(), 3);
    assert_eq!(m.lock().mapped(), 4 * PAGE);
    agree(&ctx, &space);
    // RLIMIT_AS: the replaced range counts once.
    ok(ctx
        .process
        .state
        .lock()
        .rlimits
        .set(RLIMIT_AS, 4 * PAGE, 4 * PAGE)
        .map(|()| 0));
    ok(sys(&mut ctx, mmap, [base, 4 * PAGE, R, fixed, 0, 0]));
    assert_eq!(
        sys(&mut ctx, mmap, [0, PAGE, R, ANON, 0, 0]),
        Err(Errno::ENOMEM)
    );
}

#[test]
fn a_map_the_guest_refuses_records_nothing() {
    let (_w, mut ctx, space) = setup();
    space.fail_next(MmOp::Map, Errno::ENOMEM);
    assert_eq!(
        sys(&mut ctx, mmap, [0, PAGE, R, ANON, 0, 0]),
        Err(Errno::ENOMEM)
    );
    assert_eq!(ctx.process.mm.map.get().lock().count(), 0);
}

#[test]
fn the_limit_of_data_holds_each_private_writable_mapping() {
    let (_w, mut ctx, _space) = setup();
    set_data_limit(&ctx, 2 * PAGE);
    ok(sys(&mut ctx, mmap, [0, 2 * PAGE, RW, ANON, 0, 0]));
    assert_eq!(
        sys(&mut ctx, mmap, [0, PAGE, RW, ANON, 0, 0]),
        Err(Errno::ENOMEM)
    );
    // Read-only and shared mappings are no data.
    ok(sys(&mut ctx, mmap, [0, PAGE, R, ANON, 0, 0]));
    let shared = u64::from(MAP_SHARED | MAP_ANONYMOUS);
    let s = ok(sys(&mut ctx, mmap, [0, PAGE, RW, shared, 0, 0]));
    // mprotect that adds write to a private mapping counts too.
    let ro = ok(sys(&mut ctx, mmap, [0, PAGE, R, ANON, 0, 0]));
    assert_eq!(
        sys(&mut ctx, mprotect, [ro, PAGE, RW, 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    assert_eq!(sys(&mut ctx, mprotect, [s, PAGE, R, 0, 0, 0]), Ok(0));
}

#[test]
fn munmap_rules() {
    let (_w, mut ctx, space) = setup();
    let a = ok(sys(&mut ctx, mmap, [0, 3 * PAGE, RW, ANON, 0, 0]));
    assert_eq!(
        sys(&mut ctx, munmap, [a + 1, PAGE, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, munmap, [a, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, munmap, [a, u64::MAX, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, munmap, [USER_TOP - PAGE, 2 * PAGE, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    ok(sys(&mut ctx, munmap, [a + PAGE, 1, 0, 0, 0, 0]));
    assert_eq!(ctx.process.mm.map.get().lock().mapped(), 2 * PAGE);
    agree(&ctx, &space);
}

#[test]
fn mprotect_splits_the_middle_and_changes_a_whole_mapping_in_place() {
    let (_w, mut ctx, space) = setup();
    let a = ok(sys(&mut ctx, mmap, [0, 3 * PAGE, RW, ANON, 0, 0]));
    ok(sys(&mut ctx, mprotect, [a + PAGE, PAGE, R, 0, 0, 0]));
    assert_eq!(ctx.process.mm.map.get().lock().count(), 3);
    agree(&ctx, &space);
    ok(sys(&mut ctx, mprotect, [a + PAGE, PAGE, RW, 0, 0, 0]));
    // Split records stay split; the kernel's count joins them.
    let map = ctx.process.mm.map.get();
    assert_eq!(map.lock().count(), 3);
    assert_eq!(map.lock().joined_count(), 1);
    let b = ok(sys(&mut ctx, mmap, [0, 2 * PAGE, RW, ANON, 0, 0]));
    ok(sys(&mut ctx, mprotect, [b, 2 * PAGE, R, 0, 0, 0]));
    assert_eq!(
        map.lock().find(b).map(|r| (r.start, r.end)),
        Some((b, b + 2 * PAGE))
    );
    // Checks before the range: a length of 0 answers 0 whatever the bits.
    assert_eq!(sys(&mut ctx, mprotect, [b, 0, 0xff, 0, 0, 0]), Ok(0));
    assert_eq!(
        sys(&mut ctx, mprotect, [b, PAGE, 0x10, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mprotect, [b + 1, PAGE, R, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // PROT_SEM means nothing.
    assert_eq!(
        sys(&mut ctx, mprotect, [b, PAGE, R | PROT_SEM, 0, 0, 0]),
        Ok(0)
    );
    // pkey_mprotect: a key other than 0 or -1.
    assert_eq!(
        sys(&mut ctx, pkey_mprotect, [b, PAGE, R, 1, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, pkey_mprotect, [b, PAGE, R, u64::MAX, 0, 0]),
        Ok(0)
    );
    agree(&ctx, &space);
}

#[test]
fn mprotect_across_a_hole_changes_the_part_before_it() {
    let (_w, mut ctx, space) = setup();
    let fixed = ANON | u64::from(MAP_FIXED);
    let base = 0x3000_0000;
    ok(sys(&mut ctx, mmap, [base, 2 * PAGE, R, fixed, 0, 0]));
    ok(sys(&mut ctx, mmap, [base + 3 * PAGE, PAGE, R, fixed, 0, 0]));
    assert_eq!(
        sys(&mut ctx, mprotect, [base, 4 * PAGE, RW, 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    let map = ctx.process.mm.map.get();
    assert_eq!(
        map.lock().find(base).map(|r| r.prot),
        Some(PROT_READ | PROT_WRITE)
    );
    assert_eq!(
        map.lock().find(base + 3 * PAGE).map(|r| r.prot),
        Some(PROT_READ)
    );
    agree(&ctx, &space);
    // Growth flags: up never grows; down needs the stack.
    assert_eq!(
        sys(&mut ctx, mprotect, [base, PAGE, R | PROT_GROWSUP, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            mprotect,
            [base, PAGE, R | PROT_GROWSDOWN, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            mprotect,
            [base, PAGE, R | PROT_GROWSDOWN | PROT_GROWSUP, 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
}

#[test]
fn brk_grows_shrinks_and_refuses() {
    let (_w, mut ctx, space) = setup();
    let map = ctx.process.mm.map.get();
    {
        let mut m = map.lock();
        m.brk_start = 0x60_0000;
        m.brk_end = 0x60_0000;
    }
    assert_eq!(sys(&mut ctx, brk, [0, 0, 0, 0, 0, 0]), Ok(0x60_0000));
    // Below the start: the old end.
    assert_eq!(
        sys(&mut ctx, brk, [0x50_0000, 0, 0, 0, 0, 0]),
        Ok(0x60_0000)
    );
    assert_eq!(
        sys(&mut ctx, brk, [0x60_0010, 0, 0, 0, 0, 0]),
        Ok(0x60_0010)
    );
    assert_eq!(
        sys(&mut ctx, brk, [0x60_3000, 0, 0, 0, 0, 0]),
        Ok(0x60_3000)
    );
    // One heap record, extended.
    {
        let m = map.lock();
        let heaps: Vec<_> = m
            .iter()
            .filter(|r| r.named_as() == Some(Named::Heap))
            .collect();
        assert_eq!(heaps.len(), 1);
        assert_eq!((heaps[0].start, heaps[0].end), (0x60_0000, 0x60_3000));
    }
    agree(&ctx, &space);
    // Shrink.
    assert_eq!(
        sys(&mut ctx, brk, [0x60_1000, 0, 0, 0, 0, 0]),
        Ok(0x60_1000)
    );
    assert_eq!(map.lock().mapped(), PAGE);
    agree(&ctx, &space);
    // A neighbour stops the growth.
    let fixed = ANON | u64::from(MAP_FIXED);
    ok(sys(&mut ctx, mmap, [0x60_4000, PAGE, R, fixed, 0, 0]));
    assert_eq!(
        sys(&mut ctx, brk, [0x60_8000, 0, 0, 0, 0, 0]),
        Ok(0x60_1000)
    );
    // The limit of data.
    set_data_limit(&ctx, 2 * PAGE);
    assert_eq!(
        sys(&mut ctx, brk, [0x60_3000, 0, 0, 0, 0, 0]),
        Ok(0x60_1000)
    );
    assert_eq!(
        sys(&mut ctx, brk, [0x60_2000, 0, 0, 0, 0, 0]),
        Ok(0x60_2000)
    );
}

#[test]
fn mremap_shrinks_grows_in_place_and_moves() {
    let (_w, mut ctx, space) = setup();
    let fixed = ANON | u64::from(MAP_FIXED);
    let base = 0x4000_0000;
    ok(sys(&mut ctx, mmap, [base, 4 * PAGE, RW, fixed, 0, 0]));
    // Shrink.
    assert_eq!(
        sys(&mut ctx, mremap, [base, 4 * PAGE, 2 * PAGE, 0, 0, 0]),
        Ok(base)
    );
    agree(&ctx, &space);
    // Grow in place.
    assert_eq!(
        sys(&mut ctx, mremap, [base, 2 * PAGE, 3 * PAGE, 0, 0, 0]),
        Ok(base)
    );
    agree(&ctx, &space);
    // A neighbour: no growth without may-move.
    ok(sys(&mut ctx, mmap, [base + 3 * PAGE, PAGE, R, fixed, 0, 0]));
    assert_eq!(
        sys(&mut ctx, mremap, [base, 3 * PAGE, 4 * PAGE, 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    let to = ok(sys(
        &mut ctx,
        mremap,
        [base, 3 * PAGE, 4 * PAGE, u64::from(MREMAP_MAYMOVE), 0, 0],
    ));
    assert_ne!(to, base);
    let map = ctx.process.mm.map.get();
    assert_eq!(map.lock().find(to).map(|r| r.len()), Some(4 * PAGE));
    assert!(map.lock().find(base).is_none());
    agree(&ctx, &space);
    // Refusals.
    assert_eq!(
        sys(
            &mut ctx,
            mremap,
            [to, PAGE, PAGE, u64::from(MREMAP_DONTUNMAP), 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(
            &mut ctx,
            mremap,
            [to, PAGE, PAGE, u64::from(MREMAP_FIXED), 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mremap, [to, PAGE, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mremap, [base, PAGE, PAGE, 0, 0, 0]),
        Err(Errno::EFAULT)
    );
    let both = u64::from(MREMAP_FIXED | MREMAP_MAYMOVE);
    // A fixed place that overlaps the old range, or past the top.
    assert_eq!(
        sys(&mut ctx, mremap, [to, PAGE, PAGE, both, to, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mremap, [to, PAGE, PAGE, both, USER_TOP, 0]),
        Err(Errno::EINVAL)
    );
    // An old length of 0 on a private mapping.
    assert_eq!(
        sys(
            &mut ctx,
            mremap,
            [to, 0, PAGE, u64::from(MREMAP_MAYMOVE), 0, 0]
        ),
        Err(Errno::EINVAL)
    );
}

#[test]
fn mremap_takes_agreeing_records_as_one_and_moves_each_of_a_fixed_move() {
    let (_w, mut ctx, space) = setup();
    let fixed = ANON | u64::from(MAP_FIXED);
    let base = 0x5000_0000;
    ok(sys(&mut ctx, mmap, [base, 4 * PAGE, RW, fixed, 0, 0]));
    // A protection change split and made whole again: two records the kernel holds as one.
    ok(sys(
        &mut ctx,
        mprotect,
        [base + 2 * PAGE, 2 * PAGE, R, 0, 0, 0],
    ));
    ok(sys(
        &mut ctx,
        mprotect,
        [base + 2 * PAGE, 2 * PAGE, RW, 0, 0, 0],
    ));
    let map = ctx.process.mm.map.get();
    assert_eq!(map.lock().count(), 2);
    let to = ok(sys(
        &mut ctx,
        mremap,
        [base, 4 * PAGE, 8 * PAGE, u64::from(MREMAP_MAYMOVE), 0, 0],
    ));
    assert_eq!(map.lock().find(to).map(|r| r.len()), Some(8 * PAGE));
    agree(&ctx, &space);
    // Records that do not agree: a fixed move of the same length moves each.
    let other = 0x6000_0000;
    ok(sys(&mut ctx, mmap, [other, 2 * PAGE, RW, fixed, 0, 0]));
    ok(sys(&mut ctx, mprotect, [other + PAGE, PAGE, R, 0, 0, 0]));
    let both = u64::from(MREMAP_FIXED | MREMAP_MAYMOVE);
    let dest = 0x7000_0000;
    assert_eq!(
        sys(&mut ctx, mremap, [other, 2 * PAGE, 2 * PAGE, both, dest, 0]),
        Ok(dest)
    );
    assert_eq!(
        map.lock().find(dest).map(|r| r.prot),
        Some(PROT_READ | PROT_WRITE)
    );
    assert_eq!(
        map.lock().find(dest + PAGE).map(|r| r.prot),
        Some(PROT_READ)
    );
    agree(&ctx, &space);
    // Not fixed: records that do not agree answer EFAULT.
    assert_eq!(
        sys(
            &mut ctx,
            mremap,
            [dest, 2 * PAGE, 4 * PAGE, u64::from(MREMAP_MAYMOVE), 0, 0]
        ),
        Err(Errno::EFAULT)
    );
}

#[test]
fn mremap_drops_the_place_when_the_guest_refuses_after_its_unmap() {
    let (_w, mut ctx, space) = setup();
    let fixed = ANON | u64::from(MAP_FIXED);
    ok(sys(&mut ctx, mmap, [0x5000_0000, PAGE, RW, fixed, 0, 0]));
    ok(sys(&mut ctx, mmap, [0x5100_0000, PAGE, RW, fixed, 0, 0]));
    space.fail_next(MmOp::Remap, Errno::ENOMEM);
    let both = u64::from(MREMAP_FIXED | MREMAP_MAYMOVE);
    assert_eq!(
        sys(
            &mut ctx,
            mremap,
            [0x5000_0000, PAGE, PAGE, both, 0x5100_0000, 0]
        ),
        Err(Errno::ENOMEM)
    );
    let map = ctx.process.mm.map.get();
    assert!(map.lock().find(0x5100_0000).is_none());
    assert!(map.lock().find(0x5000_0000).is_some());
    // EAGAIN keeps the record.
    ok(sys(&mut ctx, mmap, [0x5100_0000, PAGE, RW, fixed, 0, 0]));
    space.fail_next(MmOp::Remap, Errno::EAGAIN);
    assert_eq!(
        sys(
            &mut ctx,
            mremap,
            [0x5000_0000, PAGE, PAGE, both, 0x5100_0000, 0]
        ),
        Err(Errno::EAGAIN)
    );
    assert!(map.lock().find(0x5100_0000).is_some());
}

#[test]
fn madvise_rules_and_marks() {
    let (_w, mut ctx, _space) = setup();
    let a = ok(sys(&mut ctx, mmap, [0, 2 * PAGE, RW, ANON, 0, 0]));
    // An unknown advice answers EINVAL for a length of 0 too.
    assert_eq!(
        sys(&mut ctx, madvise, [a, 0, 100, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, madvise, [a, 0, 4, 0, 0, 0]), Ok(0));
    assert_eq!(
        sys(&mut ctx, madvise, [a + 1, PAGE, 4, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // The switcher's list answers the rest.
    assert_eq!(
        sys(&mut ctx, madvise, [a, PAGE, 9, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, madvise, [a, PAGE, 4, 0, 0, 0]), Ok(0));
    // The don't-fork mark on part of a mapping.
    ok(sys(
        &mut ctx,
        madvise,
        [a, PAGE, MADV_DONTFORK as u64, 0, 0, 0],
    ));
    let map = ctx.process.mm.map.get();
    assert_eq!(map.lock().find(a).map(|r| r.dont_fork), Some(true));
    assert_eq!(map.lock().find(a + PAGE).map(|r| r.dont_fork), Some(false));
    // Over a locked page, DONTNEED is refused.
    ok(sys(&mut ctx, mlock, [a, PAGE, 0, 0, 0, 0]));
    assert_eq!(
        sys(&mut ctx, madvise, [a, PAGE, 4, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    // A populate in pieces.
    ok(sys(
        &mut ctx,
        madvise,
        [a, 2 * PAGE, MADV_POPULATE_WRITE as u64, 0, 0, 0],
    ));
}

#[test]
fn locks_are_marks_within_the_room() {
    let (_w, mut ctx, _space) = setup();
    let a = ok(sys(&mut ctx, mmap, [0, 4 * PAGE, RW, ANON, 0, 0]));
    // Root has CAP_IPC_LOCK: no bound.
    ok(sys(&mut ctx, mlock, [a + 10, PAGE, 0, 0, 0, 0]));
    let map = ctx.process.mm.map.get();
    assert_eq!(map.lock().locked_pages(), 2);
    assert_eq!(
        sys(&mut ctx, mlock2, [a, PAGE, 2, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    ok(sys(&mut ctx, munlock, [a, 4 * PAGE, 0, 0, 0, 0]));
    assert_eq!(map.lock().locked_pages(), 0);
    // A hole.
    assert_eq!(
        sys(&mut ctx, mlock, [a, 8 * PAGE, 0, 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    // mlockall.
    assert_eq!(
        sys(&mut ctx, mlockall, [0, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mlockall, [u64::from(MCL_ONFAULT), 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    ok(sys(
        &mut ctx,
        mlockall,
        [u64::from(MCL_CURRENT | MCL_FUTURE), 0, 0, 0, 0, 0],
    ));
    assert_eq!(map.lock().locked_pages(), 4);
    let b = ok(sys(&mut ctx, mmap, [0, PAGE, RW, ANON, 0, 0]));
    assert_eq!(map.lock().find(b).map(|r| r.locked), Some(true));
    ok(sys(&mut ctx, munlockall, [0; 6]));
    assert_eq!(map.lock().locked_pages(), 0);
    assert!(!map.lock().mcl_future);
    // A page with no read protection fails the populate of a lock.
    let none = ok(sys(
        &mut ctx,
        mmap,
        [0, PAGE, u64::from(PROT_NONE), ANON, 0, 0],
    ));
    assert_eq!(
        sys(&mut ctx, mlock, [none, PAGE, 0, 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    assert_eq!(
        sys(
            &mut ctx,
            mlock2,
            [none, PAGE, u64::from(MLOCK_ONFAULT), 0, 0, 0]
        ),
        Ok(0)
    );
}

#[test]
fn mincore_and_msync() {
    let (_w, mut ctx, space) = setup();
    let a = ok(sys(&mut ctx, mmap, [0, 3 * PAGE, RW, ANON, 0, 0]));
    ok(sys(&mut ctx, mincore, [a, 3 * PAGE, 0x9000, 0, 0, 0]));
    let mut v = [0u8; 3];
    ok(space.read(0x9000, &mut v).map(|()| 0));
    assert_eq!(v, [1, 1, 1]);
    assert_eq!(
        sys(&mut ctx, mincore, [a + 1, PAGE, 0x9000, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, mincore, [a, 4 * PAGE, 0x9000, 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    assert_eq!(
        sys(&mut ctx, mincore, [a, PAGE, USER_TOP, 0, 0, 0]),
        Err(Errno::EFAULT)
    );
    // msync.
    assert_eq!(
        sys(
            &mut ctx,
            msync,
            [a, PAGE, u64::from(MS_ASYNC | MS_SYNC), 0, 0, 0]
        ),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, msync, [a, PAGE, 8, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, msync, [a, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(
        sys(&mut ctx, msync, [a, 4 * PAGE, u64::from(MS_ASYNC), 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    assert_eq!(
        sys(&mut ctx, msync, [a, 4 * PAGE, u64::from(MS_SYNC), 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    assert_eq!(
        sys(&mut ctx, msync, [a, 3 * PAGE, u64::from(MS_SYNC), 0, 0, 0]),
        Ok(0)
    );
}

#[test]
fn membarrier_commands() {
    let (world, mut ctx, _space) = setup();
    assert_eq!(sys(&mut ctx, membarrier, [0, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(
        sys(&mut ctx, membarrier, [0, 1, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        sys(&mut ctx, membarrier, [8, 0, 0, 0, 0, 0]),
        Err(Errno::EPERM)
    );
    assert_eq!(sys(&mut ctx, membarrier, [16, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(sys(&mut ctx, membarrier, [512, 0, 0, 0, 0, 0]), Ok(16));
    assert_eq!(sys(&mut ctx, membarrier, [8, 0, 0, 0, 0, 0]), Ok(0));
    assert_eq!(
        sys(&mut ctx, membarrier, [1 << 5, 0, 0, 0, 0, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        world
            .host
            .mm
            .barriers
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
}

#[test]
fn mprotect_inside_one_mapping_holds_the_count_of_mappings() {
    // Three pages mapped at a fixed place before the limit is set.
    {
        let (world, mut ctx, space) = setup();
        let a = 0x6000_0000;
        let fixed = ANON | u64::from(MAP_FIXED);
        assert_eq!(
            sys(&mut ctx, mmap, [a, 3 * PAGE, RW, fixed, u64::MAX, 0]),
            Ok(a)
        );
        world
            .kernel
            .mm
            .max_map_count
            .store(2, std::sync::atomic::Ordering::SeqCst);
        let map = ctx.process.mm.map.get();
        assert_eq!(
            sys(&mut ctx, mprotect, [a + PAGE, PAGE, R, 0, 0, 0]),
            Err(Errno::ENOMEM)
        );
        assert_eq!(map.lock().count(), 1);
        assert_eq!(map.lock().find(a + PAGE).map(|r| r.prot), Some(3));
        ok(sys(&mut ctx, mprotect, [a, PAGE, R, 0, 0, 0]));
        assert_eq!(map.lock().count(), 2);
        ok(sys(&mut ctx, mprotect, [a, PAGE, RW, 0, 0, 0]));
        assert_eq!(map.lock().count(), 2);
        assert_eq!(
            map.lock().find(a).map(|r| (r.start, r.end, r.prot)),
            Some((a, a + PAGE, 3))
        );
        agree(&ctx, &space);
    }
    let (world, mut ctx, space) = setup();
    world
        .kernel
        .mm
        .max_map_count
        .store(2, std::sync::atomic::Ordering::SeqCst);
    let a = ok(sys(&mut ctx, mmap, [0, 4 * PAGE, RW, ANON, 0, 0]));
    let map = ctx.process.mm.map.get();
    // A split in the middle makes three: refused, and nothing changes.
    assert_eq!(
        sys(&mut ctx, mprotect, [a + PAGE, PAGE, R, 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    assert_eq!(map.lock().count(), 1);
    assert_eq!(map.lock().find(a + PAGE).map(|r| r.prot), Some(3));
    // A split at an edge makes two: at the limit.
    ok(sys(&mut ctx, mprotect, [a, PAGE, R, 0, 0, 0]));
    assert_eq!(map.lock().count(), 2);
    assert_eq!(
        map.lock().find(a).map(|r| (r.end, r.prot)),
        Some((a + PAGE, 1))
    );
    // A whole record changes in place at the limit.
    ok(sys(&mut ctx, mprotect, [a + PAGE, 3 * PAGE, 0, 0, 0, 0]));
    assert_eq!(map.lock().count(), 2);
    assert_eq!(
        map.lock().find(a + PAGE).map(|r| (r.start, r.end, r.prot)),
        Some((a + PAGE, a + 4 * PAGE, 0))
    );
    agree(&ctx, &space);
}

#[test]
fn the_count_of_mappings_joins_before_it_refuses() {
    let (world, mut ctx, _space) = setup();
    world
        .kernel
        .mm
        .max_map_count
        .store(3, std::sync::atomic::Ordering::SeqCst);
    let fixed = ANON | u64::from(MAP_FIXED);
    let a = ok(sys(
        &mut ctx,
        mmap,
        [0x6000_0000, 4 * PAGE, RW, fixed, 0, 0],
    ));
    // A guard page set and cleared: three records, the kernel's one mapping.
    ok(sys(&mut ctx, mprotect, [a + PAGE, PAGE, 0, 0, 0, 0]));
    ok(sys(&mut ctx, mprotect, [a + PAGE, PAGE, RW, 0, 0, 0]));
    let map = ctx.process.mm.map.get();
    assert_eq!(map.lock().count(), 3);
    // The count is not above the limit: no join.
    ok(sys(&mut ctx, mmap, [0x7000_0000, PAGE, R, fixed, 0, 0]));
    assert_eq!(map.lock().count(), 4);
    // Above it: the records join, and the call goes on.
    ok(sys(&mut ctx, mmap, [0x7100_0000, PAGE, R, fixed, 0, 0]));
    assert_eq!(map.lock().count(), 3);
    ok(sys(&mut ctx, mmap, [0x7200_0000, PAGE, R, fixed, 0, 0]));
    // Nothing joins now.
    assert_eq!(
        sys(&mut ctx, mmap, [0x7300_0000, PAGE, R, fixed, 0, 0]),
        Err(Errno::ENOMEM)
    );
    assert_eq!(
        sys(&mut ctx, mprotect, [a + PAGE, PAGE, R, 0, 0, 0]),
        Err(Errno::ENOMEM)
    );
    // munmap checks no count.
    assert_eq!(sys(&mut ctx, munmap, [a + PAGE, PAGE, 0, 0, 0, 0]), Ok(0));
}

#[test]
fn the_refused_calls() {
    let world = World::new();
    let mut ctx = world.context();
    for (n, e) in [
        (nr::PKEY_ALLOC, Errno::ENOSPC),
        (nr::PKEY_FREE, Errno::EINVAL),
        (nr::RSEQ, Errno::ENOSYS),
    ] {
        crate::serve::serve(&mut ctx, u64::from(n));
        assert_eq!(ctx.regs.rax, e.to_rax());
    }
}
