//! Fairness values: exact ratios, weights and shares, a tenant's terms and standing, its fair
//! share, and the key the fair scheduler files tenants by.

use std::cmp::Ordering;
use std::fmt;

use agentrun_identity::TenantId;

use crate::error::{Result, invalid};
use crate::fair::EnqueueRefusal;
use crate::resource::ResourceVector;
use crate::value::UnixMs;

/// How many entries after a queue's head the scheduler scans for one that fits when the head
/// does not.
pub const FIT_SCAN_LIMIT: usize = 16;

/// Parts per million in a whole.
pub const PPM: u32 = 1_000_000;

/// A non-negative ratio, compared exactly by cross products in 256-bit integers, never by
/// division. Ratios of equal value compare equal (`1/2 == 2/4`).
#[derive(Clone, Copy)]
pub struct Ratio {
    num: u128,
    den: u128,
}

impl Ratio {
    /// Zero.
    pub const ZERO: Ratio = Ratio { num: 0, den: 1 };

    /// One.
    pub const ONE: Ratio = Ratio { num: 1, den: 1 };

    /// `num / den`; a zero denominator is refused.
    pub fn new(num: u128, den: u128) -> Result<Self> {
        if den == 0 {
            return invalid("ratio", "a zero denominator");
        }
        Ok(Ratio { num, den })
    }

    /// The ratio of parts per million.
    pub const fn from_ppm(ppm: u32) -> Self {
        Ratio {
            num: ppm as u128,
            den: PPM as u128,
        }
    }

    /// The numerator.
    pub const fn numerator(self) -> u128 {
        self.num
    }

    /// The denominator, never zero.
    pub const fn denominator(self) -> u128 {
        self.den
    }

    /// Whether the ratio is zero.
    pub const fn is_zero(self) -> bool {
        self.num == 0
    }
}

/// The 256-bit product of two 128-bit integers, as (high, low) halves.
fn mul_wide(a: u128, b: u128) -> (u128, u128) {
    const MASK: u128 = u64::MAX as u128;
    let (a1, a0) = (a >> 64, a & MASK);
    let (b1, b0) = (b >> 64, b & MASK);
    let low_low = a0 * b0;
    let low_high = a0 * b1;
    let high_low = a1 * b0;
    let high_high = a1 * b1;
    let middle = (low_low >> 64) + (low_high & MASK) + (high_low & MASK);
    let low = (low_low & MASK) | (middle << 64);
    let high = high_high + (low_high >> 64) + (high_low >> 64) + (middle >> 64);
    (high, low)
}

impl Ord for Ratio {
    fn cmp(&self, other: &Self) -> Ordering {
        mul_wide(self.num, other.den).cmp(&mul_wide(other.num, self.den))
    }
}

impl PartialOrd for Ratio {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Ratio {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Ratio {}

impl fmt::Debug for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.den)
    }
}

/// A tenant's scheduling weight: at least 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Weight(u32);

impl Weight {
    /// The weight of a tenant that configures none.
    pub const DEFAULT: Weight = Weight(1);

    /// The largest weight.
    pub const MAX: u32 = 1_000_000;

    /// A weight, 1 to [`Weight::MAX`].
    pub fn new(weight: u32) -> Result<Self> {
        if weight == 0 || weight > Self::MAX {
            return invalid("scheduling weight", "not 1 to 1,000,000");
        }
        Ok(Weight(weight))
    }

    /// The weight's value.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for Weight {
    fn default() -> Self {
        Weight::DEFAULT
    }
}

/// A share of capacity in parts per million, 0 to 1,000,000.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Share(u32);

impl Share {
    /// The whole capacity.
    pub const WHOLE: Share = Share(PPM);

    /// A share of `ppm` parts per million; above a million is refused.
    pub fn from_ppm(ppm: u32) -> Result<Self> {
        if ppm > PPM {
            return invalid("share", "above the whole");
        }
        Ok(Share(ppm))
    }

    /// The share in parts per million.
    pub const fn ppm(self) -> u32 {
        self.0
    }

    /// The share as a ratio.
    pub const fn ratio(self) -> Ratio {
        Ratio::from_ppm(self.0)
    }
}

/// A tenant's fair share of live capacity: its dominant share (the largest share of any
/// resource it uses, of what it runs, creates and has admitted) and that share over its weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FairShare {
    weighted: Ratio,
    dominant: Ratio,
}

impl FairShare {
    /// The fair share of `usage` over the live `capacity` at `weight`. A resource no live node
    /// has is skipped: no share of it can be fair or unfair.
    pub fn of(usage: &ResourceVector, capacity: &ResourceVector, weight: Weight) -> Self {
        let dominant = usage
            .iter()
            .filter_map(|(name, used)| {
                let total = capacity.quantity(name);
                (total > 0).then(|| Ratio {
                    num: u128::from(used),
                    den: u128::from(total),
                })
            })
            .max()
            .unwrap_or(Ratio::ZERO);
        // The dominant share's terms are at most 64 bits, so the weighted denominator fits.
        let weighted = Ratio {
            num: dominant.num,
            den: dominant.den * u128::from(weight.get()),
        };
        FairShare { weighted, dominant }
    }

    /// The dominant share.
    pub fn dominant(&self) -> Ratio {
        self.dominant
    }

    /// The weighted dominant share: the dominant share over the weight.
    pub fn weighted(&self) -> Ratio {
        self.weighted
    }

    /// How far the dominant share is below `guarantee`; `None` at or above it.
    pub fn deficit(&self, guarantee: Share) -> Option<Ratio> {
        // num and den come from 64-bit quantities: each product stays below 2^84, and the
        // denominator below 2^84.
        let guaranteed = u128::from(guarantee.ppm()) * self.dominant.den;
        let used = self.dominant.num * u128::from(PPM);
        (guaranteed > used).then(|| Ratio {
            num: guaranteed - used,
            den: self.dominant.den * u128::from(PPM),
        })
    }
}

/// A tenant's scheduling terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TenantTerms {
    /// The weight its dominant share is divided by.
    pub weight: Weight,
    /// The most operations it may have queued; past it a create answers `429`.
    pub max_queued_operations: u32,
    /// The most operations it may have admitted and not settled.
    pub max_admitted_operations: u32,
    /// The most sandboxes it may run, counting the creates this replica has under way; at it,
    /// queued creates end `quota_exceeded`.
    pub max_running_sandboxes: u32,
    /// A share below which it goes first, largest deficit first; it orders, never filters.
    pub guaranteed_share: Option<Share>,
    /// The most of each resource it may hold.
    pub max_share: Share,
}

impl Default for TenantTerms {
    fn default() -> Self {
        TenantTerms {
            weight: Weight::DEFAULT,
            max_queued_operations: 1_000,
            max_admitted_operations: 1_024,
            max_running_sandboxes: 10_000,
            guaranteed_share: None,
            max_share: Share::WHOLE,
        }
    }
}

/// Where a tenant's load stands against its terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TenantStanding {
    /// The tenant may be admitted: it is filed.
    Open,
    /// At its admitted limit: not filed until an admission settles.
    AtAdmittedLimit,
    /// At its running limit: its queued creates end `quota_exceeded` at once.
    AtRunningLimit,
}

/// A tenant's counts of operations and sandboxes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TenantLoad {
    /// Operations queued.
    pub queued: u32,
    /// Sandboxes the live reports show.
    pub running: u32,
    /// Creates this replica admitted or a node accepted that no report shows yet, less those
    /// whose outcome is unknown. Each may become a running sandbox.
    pub under_way: u32,
}

impl TenantTerms {
    /// Checks the terms: limits above zero, a nonzero maximum share, and a guarantee within it.
    pub fn validate(self) -> Result<Self> {
        if self.max_queued_operations == 0
            || self.max_admitted_operations == 0
            || self.max_running_sandboxes == 0
        {
            return invalid("tenant terms", "a limit of zero");
        }
        if self.max_share.ppm() == 0 {
            return invalid("tenant terms", "a maximum share of zero");
        }
        if self
            .guaranteed_share
            .is_some_and(|guarantee| guarantee > self.max_share)
        {
            return invalid("tenant terms", "a guarantee above the maximum share");
        }
        Ok(self)
    }

    /// Whether a create may be queued behind `queued` operations.
    pub const fn accepts_queued(&self, queued: u32) -> bool {
        queued < self.max_queued_operations
    }

    /// Where `load` stands against the terms. The creates under way count against both limits: as
    /// running, so a burst admitted in one round stays within the running limit, and as admitted
    /// until a report shows them.
    pub const fn standing(&self, load: TenantLoad) -> TenantStanding {
        if load.running.saturating_add(load.under_way) >= self.max_running_sandboxes {
            TenantStanding::AtRunningLimit
        } else if load.under_way >= self.max_admitted_operations {
            TenantStanding::AtAdmittedLimit
        } else {
            TenantStanding::Open
        }
    }

    /// Whether one more create of a tenant with `load` may be queued.
    pub const fn admits(&self, load: TenantLoad) -> std::result::Result<(), EnqueueRefusal> {
        if !self.accepts_queued(load.queued) {
            Err(EnqueueRefusal::QueueFull)
        } else if matches!(self.standing(load), TenantStanding::AtRunningLimit) {
            Err(EnqueueRefusal::RunningLimit)
        } else {
            Ok(())
        }
    }

    /// Whether holding `usage` keeps every resource within the maximum share of `capacity`.
    pub fn within_max_share(&self, usage: &ResourceVector, capacity: &ResourceVector) -> bool {
        usage.iter().all(|(name, used)| {
            let total = capacity.quantity(name);
            total == 0
                || u128::from(used) * u128::from(PPM)
                    <= u128::from(self.max_share.ppm()) * u128::from(total)
        })
    }
}

/// The key the fair scheduler files a tenant by. Tenants below their guarantee come first,
/// largest deficit first; then the lowest weighted dominant share; ties by the earliest arrival
/// a decision may admit, then by tenant ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FairKey {
    /// The deficit below the guarantee, where the tenant is below one.
    pub deficit: Option<Ratio>,
    /// The weighted dominant share.
    pub weighted: Ratio,
    /// The earliest arrival among the entries a decision may admit.
    pub earliest_arrival: UnixMs,
    /// The tenant.
    pub tenant: TenantId,
}

impl FairKey {
    /// The key of a tenant with `share`, its terms' guarantee and its earliest admissible
    /// arrival.
    pub fn new(
        share: &FairShare,
        guarantee: Option<Share>,
        earliest_arrival: UnixMs,
        tenant: TenantId,
    ) -> Self {
        FairKey {
            deficit: guarantee.and_then(|guarantee| share.deficit(guarantee)),
            weighted: share.weighted(),
            earliest_arrival,
            tenant,
        }
    }
}

impl Ord for FairKey {
    fn cmp(&self, other: &Self) -> Ordering {
        let deficit = match (self.deficit, other.deficit) {
            (Some(mine), Some(theirs)) => theirs.cmp(&mine),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        deficit
            .then_with(|| self.weighted.cmp(&other.weighted))
            .then_with(|| self.earliest_arrival.cmp(&other.earliest_arrival))
            .then_with(|| self.tenant.cmp(&other.tenant))
    }
}

impl PartialOrd for FairKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
#[path = "fairness.test.rs"]
mod tests;
