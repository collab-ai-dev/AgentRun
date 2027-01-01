//! When a resting guest gives back what its kernel caches for the workload, as a create asks it.

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, Result, invalid};

/// The longest rest an ask names, in seconds: a day.
const AFTER_SECS_MAX: u32 = 86_400;

/// The most growth an ask names, in MiB: 1 TiB.
const MIN_GROWTH_MIB_MAX: u32 = 1 << 20;

/// The most CPU that an ask still counts as rest, in thousandths of a CPU.
const MAX_CPU_MILLICORES_MAX: u32 = 1_000_000;

/// A guest's reclaim of its idle caches, with every figure in its range: only [`Self::checked`]
/// makes one. A record holds what the guest was told, so another default later changes no
/// sandbox that exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct IdleReclaimAsk {
    after_secs: u32,
    min_growth_mib: u32,
    max_cpu_millicores: u32,
}

/// The three figures as a record holds them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Unchecked {
    after_secs: u32,
    min_growth_mib: u32,
    max_cpu_millicores: u32,
}

impl IdleReclaimAsk {
    /// The growth of an ask that names none, in MiB: a guest that walked nothing caches less.
    pub const MIN_GROWTH_MIB: u32 = 32;

    /// The CPU of an ask that names none, in thousandths of a CPU: a server that waits uses
    /// less.
    pub const MAX_CPU_MILLICORES: u32 = 50;

    /// The ask of the figures that a request names; none where it asks for nothing, which 0
    /// seconds is, whatever the other two are.
    pub fn checked(
        after_secs: u32,
        min_growth_mib: Option<u32>,
        max_cpu_millicores: Option<u32>,
    ) -> Result<Option<Self>> {
        if after_secs == 0 {
            return Ok(None);
        }
        let min_growth_mib = min_growth_mib.unwrap_or(Self::MIN_GROWTH_MIB);
        let max_cpu_millicores = max_cpu_millicores.unwrap_or(Self::MAX_CPU_MILLICORES);
        if after_secs > AFTER_SECS_MAX
            || !(1..=MIN_GROWTH_MIB_MAX).contains(&min_growth_mib)
            || !(1..=MAX_CPU_MILLICORES_MAX).contains(&max_cpu_millicores)
        {
            return invalid(
                "idle_reclaim",
                "after_secs is at most 86,400, min_growth_mib 1 to 1,048,576 and \
                 max_cpu_millicores 1 to 1,000,000",
            );
        }
        Ok(Some(IdleReclaimAsk {
            after_secs,
            min_growth_mib,
            max_cpu_millicores,
        }))
    }

    /// How long the workload rests before its caches go, in seconds: 1 or more.
    pub fn after_secs(self) -> u32 {
        self.after_secs
    }

    /// How far the caches must have grown, in MiB.
    pub fn min_growth_mib(self) -> u32 {
        self.min_growth_mib
    }

    /// The most CPU that a resting workload uses, in thousandths of a CPU.
    pub fn max_cpu_millicores(self) -> u32 {
        self.max_cpu_millicores
    }
}

impl TryFrom<Unchecked> for IdleReclaimAsk {
    type Error = DomainError;

    fn try_from(held: Unchecked) -> Result<Self> {
        match Self::checked(
            held.after_secs,
            Some(held.min_growth_mib),
            Some(held.max_cpu_millicores),
        )? {
            Some(ask) => Ok(ask),
            None => invalid(
                "idle_reclaim",
                "a record holds no ask that asks for nothing",
            ),
        }
    }
}

#[cfg(test)]
#[path = "idle_reclaim.test.rs"]
mod tests;
