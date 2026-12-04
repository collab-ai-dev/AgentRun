//! The per-image places: randomization at each exec and the kernel's `mmap_base` rule.

use super::record::{Layout, PAGE, USER_TOP, page_up};

/// The PIE base before randomization.
pub const PIE_BASE: u64 = 0x5555_5555_4000;
/// The stack top before randomization.
pub const STACK_TOP: u64 = 0x7fff_fff0_0000;
/// The least gap below the top for the mmap top.
pub const MIN_GAP: u64 = 128 << 20;
/// The largest gap: five sixths of user space.
pub const MAX_GAP: u64 = USER_TOP / 6 * 5;
/// The stack's random range, in pages.
pub const STACK_RANDOM_PAGES: u64 = (1 << 22) - 1;
/// The guard of the stack the gap leaves, in pages.
pub const STACK_GUARD_PAGES: u64 = 256;
/// `MAP_32BIT`'s window.
pub const WINDOW_32BIT: (u64, u64) = (0x4000_0000, 0x8000_0000);

/// The mmap top: the gap is the stack limit plus a pad (the stack's random range when
/// randomized, plus a 256-page guard), the limit alone when the sum overflows, clamped to
/// [`MIN_GAP`] and [`MAX_GAP`]; the top is user space less the gap less the random pages,
/// rounded up to a page.
pub fn mmap_top(stack_limit: u64, random_pages: u64, randomized: bool) -> u64 {
    let pad = if randomized {
        STACK_RANDOM_PAGES * PAGE
    } else {
        0
    } + STACK_GUARD_PAGES * PAGE;
    let gap = stack_limit.checked_add(pad).unwrap_or(stack_limit);
    let gap = gap.clamp(MIN_GAP, MAX_GAP);
    let rnd = random_pages.saturating_mul(PAGE);
    let top = USER_TOP.saturating_sub(gap).saturating_sub(rnd);
    page_up(top).unwrap_or(top)
}

/// The places of an image. `seed` is the exec's 32 random bytes, `None` when randomization is
/// off: of bytes 16 to 31, word `a` gives the PIE base and the mmap top's random pages, word `b`
/// the stack ceiling and the `brk` gap.
pub fn layout(seed: Option<&[u8; 32]>, stack_limit: u64) -> Layout {
    let Some(seed) = seed else {
        return Layout {
            mmap_top: mmap_top(stack_limit, 0, false),
            pie_base: PIE_BASE,
            stack_ceiling: STACK_TOP,
            brk_gap: 0,
        };
    };
    let word = |i: usize| {
        let mut w = [0u8; 8];
        w.copy_from_slice(&seed[i..i + 8]);
        u64::from_le_bytes(w)
    };
    let a = word(16);
    let b = word(24);
    let mask28 = (1u64 << 28) - 1;
    Layout {
        mmap_top: mmap_top(stack_limit, (a >> 28) & mask28, true),
        pie_base: PIE_BASE + (a & mask28) * PAGE,
        stack_ceiling: STACK_TOP - (b & ((1 << 22) - 1)) * PAGE,
        brk_gap: ((b >> 22) & 8191) * PAGE,
    }
}

#[cfg(test)]
#[path = "place.test.rs"]
mod tests;
