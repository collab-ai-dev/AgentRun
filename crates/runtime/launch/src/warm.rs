//! The warm ceiling: idle and building warm stock may hold at most a share of the vCPUs and
//! memory the node's capacity ledger sells, fixed at start and rounded down.

use crate::charge::{Charge, Resource};
use crate::error::{Result, invalid};
use crate::refusal::{Refusal, RefusalCode};

/// The scale of the warm fraction: millionths.
const PPM: u64 = 1_000_000;

/// The warm ceiling.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WarmCeiling {
    vcpu_millicores: u64,
    memory_mib: u64,
}

impl WarmCeiling {
    /// The ceiling of `warm.max_fraction`, in (0, 1], of what the ledger sells.
    pub fn new(sellable: &Charge, max_fraction: f64) -> Result<Self> {
        if !max_fraction.is_finite() || max_fraction <= 0.0 || max_fraction > 1.0 {
            return invalid("warm.max_fraction", "in (0, 1]");
        }
        // In (0, 1e6], so the cast is exact.
        let ppm = (max_fraction * PPM as f64).round().max(1.0) as u64;
        Ok(WarmCeiling::of_ppm(sellable, ppm.min(PPM)))
    }

    fn of_ppm(sellable: &Charge, ppm: u64) -> Self {
        let share = |quantity: u64| {
            let share = u128::from(quantity) * u128::from(ppm) / u128::from(PPM);
            // At most `quantity`.
            u64::try_from(share).unwrap_or(quantity)
        };
        WarmCeiling {
            vcpu_millicores: share(sellable.vcpu_millicores()),
            memory_mib: share(sellable.memory_mib()),
        }
    }

    /// The vCPU millicores stock may hold.
    pub const fn vcpu_millicores(&self) -> u64 {
        self.vcpu_millicores
    }

    /// The memory stock may hold, in MiB.
    pub const fn memory_mib(&self) -> u64 {
        self.memory_mib
    }

    /// Whether a warm create of `demand` fits beside the idle and building stock's `stock`
    /// charge; a create past the ceiling is refused `warm_ceiling`.
    pub fn admit(&self, stock: &Charge, demand: &Charge) -> std::result::Result<(), Refusal> {
        for (resource, ceiling) in [
            (Resource::Vcpu, self.vcpu_millicores),
            (Resource::Memory, self.memory_mib),
        ] {
            let held = stock.get(resource);
            let asked = demand.get(resource);
            if held.checked_add(asked).is_none_or(|sum| sum > ceiling) {
                return Err(Refusal::new(
                    RefusalCode::WarmCeiling,
                    format!(
                        "warm stock holds {held}{unit} of {resource}, the ceiling is {ceiling}{unit}, \
                         the create asks {asked}{unit}",
                        unit = resource.unit()
                    ),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "warm.test.rs"]
mod tests;
