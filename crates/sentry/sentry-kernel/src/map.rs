//! The hash maps a call looks up (the table's processes and threads, the PID namespaces' IDs, and
//! the subsystems' sharded tables): `ahash` with fixed seeds. Their keys are IDs and addresses the
//! sentry chooses or bounds, so no tenant can aim collisions at them, and a fixed seed needs no
//! random bytes from the guest kernel at the first map.

use std::collections::HashMap;

use ahash::RandomState;

/// A hash map with the fast hasher.
pub type FastMap<K, V> = HashMap<K, V, RandomState>;

const SEEDS: [u64; 4] = [
    0x243f_6a88_85a3_08d3,
    0x1319_8a2e_0370_7344,
    0xa409_3822_299f_31d0,
    0x082e_fa98_ec4e_6c89,
];

/// An empty fast map.
pub fn fast_map<K, V>() -> FastMap<K, V> {
    HashMap::with_hasher(RandomState::with_seeds(
        SEEDS[0], SEEDS[1], SEEDS[2], SEEDS[3],
    ))
}
