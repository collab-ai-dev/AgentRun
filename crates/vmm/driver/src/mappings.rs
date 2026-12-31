//! What a guest's memory costs of the host's `vm.max_map_count`, and what the count decides: the
//! order of the free blocks a guest reports, and the largest guest a node maps to its end.
//!
//! A VMM holds some mappings of its own and two for each run that a layered restore may map. A
//! restored Firecracker guest takes one more for each block that it gives back. Finer blocks give
//! back more: much of what a busy guest frees lies in pieces below 256 KiB. So a guest reports
//! the finest block whose number, for all of its memory, stays within half of the count. The
//! other half is for the hosts that restore it: a snapshot keeps its guest's order.

/// The fewest runs a cap allows: every memory up to 4 GiB.
pub const RUN_CAP_FLOOR: u64 = 1024;
/// The guest memory one run more of the cap stands for: 256 runs a GiB above 4 GiB.
pub const RUN_CAP_BYTES: u64 = 4 << 20;
/// The mappings a VMM has beside its guest's memory: its program, stacks, rings and devices.
pub const VMM_MAPPINGS: u64 = 1024;

/// The finest order that a guest's size may pick: blocks of 16 KiB.
const FINEST: u32 = 2;
/// The coarsest, and the one where none fits or the host's count is unknown: blocks of 256 KiB.
const COARSEST: u32 = 6;

/// The run cap of a memory of `bytes` bytes: `max(1024, bytes / 4 MiB)`.
pub fn run_cap(bytes: u64) -> u64 {
    (bytes / RUN_CAP_BYTES).max(RUN_CAP_FLOOR)
}

/// The mappings of a VMM whose guest of `bytes` bytes gave nothing back.
fn reserved(bytes: u64) -> u64 {
    VMM_MAPPINGS.saturating_add(run_cap(bytes).saturating_mul(2))
}

/// The blocks of `4096 << order` bytes in `bytes` bytes.
fn blocks(bytes: u64, order: u32) -> u64 {
    bytes.div_ceil(4096 << order)
}

/// How the order of the free blocks that a cold-booted guest reports is picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageReporting {
    /// The node file's order, for every guest.
    Fixed(u32),
    /// By the guest's size and the host's `vm.max_map_count`; `None` where that is unknown.
    BySize(Option<u64>),
}

impl Default for PageReporting {
    fn default() -> Self {
        PageReporting::BySize(None)
    }
}

impl PageReporting {
    /// The order of a guest that may have `bytes` bytes of memory.
    pub fn order(self, bytes: u64) -> u32 {
        let count = match self {
            PageReporting::Fixed(order) => return order,
            PageReporting::BySize(None) => return COARSEST,
            PageReporting::BySize(Some(count)) => count,
        };
        (FINEST..COARSEST)
            .find(|order| {
                let blocks = blocks(bytes, *order);
                blocks <= count / 2 && reserved(bytes).saturating_add(blocks) <= count
            })
            .unwrap_or(COARSEST)
    }

    /// The order of the largest guest: a size that fits at a finer one fits at this one too.
    fn coarsest(self) -> u32 {
        match self {
            PageReporting::Fixed(order) => order,
            PageReporting::BySize(_) => COARSEST,
        }
    }
}

/// The largest guest, in MiB, that a host whose processes may hold `count` mappings maps to its
/// end: the VMM's own, two for each run of the guest's run cap, and one for each block the guest
/// `reports`, where the VMM puts a mapping of its own in the place of what a guest gives back.
pub fn mapping_bound_mib(count: u64, reports: Option<PageReporting>) -> u64 {
    let need = |mib: u64| {
        let bytes = mib.saturating_mul(1 << 20);
        let given_back = reports.map_or(0, |policy| blocks(bytes, policy.coarsest()));
        reserved(bytes).saturating_add(given_back)
    };
    // The largest size that fits: `need` never falls as a guest grows.
    let (mut fits, mut past) = (0, 1 << 32);
    while past - fits > 1 {
        let middle = fits + (past - fits) / 2;
        if need(middle) <= count {
            fits = middle;
        } else {
            past = middle;
        }
    }
    fits
}

#[cfg(test)]
#[path = "mappings.test.rs"]
mod tests;
