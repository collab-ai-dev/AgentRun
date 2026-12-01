use super::*;

#[test]
fn the_mmap_base_for_three_stack_limits() {
    // 8 MiB, not randomized: the gap is the limit plus the guard, clamped up to 128 MiB.
    assert_eq!(mmap_top(8 << 20, 0, false), USER_TOP - MIN_GAP);
    // Randomized, the pad holds the stack's random range: 8 MiB + 16 GiB + 1 MiB.
    let pad = STACK_RANDOM_PAGES * PAGE + STACK_GUARD_PAGES * PAGE;
    assert_eq!(mmap_top(8 << 20, 0, true), USER_TOP - (8 << 20) - pad);
    // 1 TiB.
    assert_eq!(
        mmap_top(1 << 40, 0, false),
        USER_TOP - (1 << 40) - (1 << 20)
    );
    // Infinite: the sum overflows, the limit alone counts, clamped to five sixths.
    assert_eq!(
        mmap_top(u64::MAX, 0, true),
        page_up(USER_TOP - MAX_GAP).unwrap_or(0)
    );
    // The random pages come off the top.
    assert_eq!(mmap_top(8 << 20, 3, false), USER_TOP - MIN_GAP - 3 * PAGE);
}

#[test]
fn randomization_extremes() {
    let zero = layout(Some(&[0; 32]), 8 << 20);
    assert_eq!(zero.pie_base, PIE_BASE);
    assert_eq!(zero.stack_ceiling, STACK_TOP);
    assert_eq!(zero.brk_gap, 0);
    let ones = layout(Some(&[0xff; 32]), 8 << 20);
    assert_eq!(ones.pie_base, PIE_BASE + ((1 << 28) - 1) * PAGE);
    assert_eq!(ones.stack_ceiling, STACK_TOP - ((1 << 22) - 1) * PAGE);
    assert_eq!(ones.brk_gap, 8191 * PAGE);
    assert!(ones.mmap_top < zero.mmap_top);
    assert_eq!(zero.mmap_top - ones.mmap_top, ((1 << 28) - 1) * PAGE);
    // Off: the fixed places.
    let off = layout(None, 8 << 20);
    assert_eq!(
        (off.pie_base, off.stack_ceiling, off.brk_gap),
        (PIE_BASE, STACK_TOP, 0)
    );
    assert_eq!(off.mmap_top, USER_TOP - MIN_GAP);
}
