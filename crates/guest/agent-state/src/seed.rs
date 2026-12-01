//! The restore seed: on a restore, the host's hello carries a fresh machine ID (which also names
//! the restore) and its wall clock. The guest takes the seed before it answers: it releases a
//! reclaim a capture held stopped, thaws what a capture froze, sets the clock unless a hello of
//! the same restore set a later one, writes the machine ID once for each seed, and writes the
//! reclaim age where the hello carries one. A hello retried on a fresh connection carries the
//! same seed, so the ledger answers what is still owed.

use agentrun_guest_wire::RestoreSeed;
use snafu::ensure;

use crate::error::{Error, MachineIdSnafu};

/// What taking one seed asks of the guest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeedPlan {
    /// The restore the seed names: its machine ID.
    pub restore: String,
    /// The machine ID to write, where this seed's was not written yet.
    pub write_machine_id: Option<String>,
    /// The realtime clock to set, in nanoseconds since the Unix epoch.
    pub set_clock_unix_nanos: Option<u64>,
    /// The reclaim age to write, in milliseconds.
    pub reclaim_min_age_ms: Option<u64>,
}

/// The seeds the guest took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeedLedger {
    restore: Option<String>,
    clock_set: u64,
    seeds: u64,
}

impl SeedLedger {
    /// A guest that took no seed: a cold boot.
    pub fn new() -> SeedLedger {
        SeedLedger::default()
    }

    /// The restore the guest runs in, or `None` on its cold boot.
    pub fn restore(&self) -> Option<&str> {
        self.restore.as_deref()
    }

    /// Restores taken.
    pub fn seeds(&self) -> u64 {
        self.seeds
    }

    /// What taking `seed` asks, with the hello's reclaim age. A machine ID is 32 lowercase hex
    /// digits, not all zero.
    pub fn plan(
        &self,
        seed: &RestoreSeed,
        reclaim_min_age_ms: Option<u64>,
    ) -> Result<SeedPlan, Error> {
        let id = &seed.machine_id;
        ensure!(
            id.len() == 32
                && id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && id.bytes().any(|b| b != b'0'),
            MachineIdSnafu
        );
        let same = self.restore.as_deref() == Some(id.as_str());
        Ok(SeedPlan {
            restore: id.clone(),
            write_machine_id: (!same).then(|| id.clone()),
            set_clock_unix_nanos: (!same || seed.wall_clock_unix_nanos > self.clock_set)
                .then_some(seed.wall_clock_unix_nanos),
            reclaim_min_age_ms,
        })
    }

    /// The guest carried out `plan`.
    pub fn commit(&mut self, plan: &SeedPlan) {
        if self.restore.as_deref() != Some(plan.restore.as_str()) {
            self.restore = Some(plan.restore.clone());
            self.clock_set = 0;
            self.seeds += 1;
        }
        if let Some(clock) = plan.set_clock_unix_nanos {
            self.clock_set = self.clock_set.max(clock);
        }
    }
}

#[cfg(test)]
#[path = "seed.test.rs"]
mod tests;
