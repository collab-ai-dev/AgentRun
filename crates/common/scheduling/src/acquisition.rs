//! Acquisition: the pressure a request shape is under, from the signals of a census of nodes,
//! and the mechanism a grant uses to acquire a node (a direct attempt or wait tickets).
//!
//! Every signal is computed in parts per million, so every replica computes the same value:
//!
//! - **fit slots**: the sum over immediate nodes of whole copies of the request that fit in the
//!   node's free room;
//! - **demand**: the operations of the shape parked on tickets plus one; demand per slot is
//!   demand over fit slots;
//! - **coverage**: the nodes the census listed over the engine's membership;
//! - **capacity refusals**: an exponentially weighted average with weight 1/4, fed 1 at each
//!   `capacity_unavailable` and 0 at each successful placement;
//! - **immediate**: immediate candidates over feasible ones.
//!
//! An observation reads as danger (any danger signal holds), recovered (every recovery condition
//! holds) or between the two. Danger raises a shape to `high` at once. `high` falls to `suspect`
//! after 5 s in which every observation was recovered, and `suspect` to `low` after 1 s more.
//! One observation between the two stops that clock, and takes `low` back to `suspect`: a cell
//! that is not short of room but not free of doubt builds no stock. An untracked shape is
//! `suspect`. Pressure changes the mechanism only, never order or charge.

use crate::candidate::SAMPLE_IMMEDIATE;
use crate::fairness::PPM;
use crate::settings::PlacementSettings;
use crate::value::UnixMs;

/// How long every observation must be recovered before `high` falls to `suspect`.
pub const HIGH_HOLD_MS: u64 = 5_000;

/// How long every observation must be recovered before `suspect` falls to `low`.
pub const RECOVERY_HOLD_MS: u64 = 1_000;

/// How many observations of a shape recovery needs.
pub const RECOVERY_OBSERVATIONS: u32 = 2;

/// Demand per fit slot from which a shape is in danger, and up to which it recovers.
const DEMAND_PPM: (u64, u64) = (2_000_000, 500_000);

/// Capacity refusals from which a shape is in danger, and up to which it recovers.
const REFUSED_PPM: (u64, u64) = (300_000, 50_000);

/// Immediate over feasible candidates up to which a shape is in danger, and from which it
/// recovers.
const IMMEDIATE_PPM: (u64, u64) = (200_000, 600_000);

/// Coverage up to which a shape is in danger, and from which it recovers.
const COVERAGE_PPM: (u64, u64) = (500_000, 900_000);

// Danger starts beyond where recovery ends, or a shape would swing between the two.
const _: () = assert!(
    DEMAND_PPM.0 > DEMAND_PPM.1
        && REFUSED_PPM.0 > REFUSED_PPM.1
        && IMMEDIATE_PPM.0 < IMMEDIATE_PPM.1
        && COVERAGE_PPM.0 < COVERAGE_PPM.1
);

/// The most shapes a replica tracks.
pub const MAX_TRACKED_SHAPES: usize = 4_096;

/// How long an idle shape is kept.
pub const SHAPE_IDLE_MS: u64 = 600_000;

/// The most nodes a census lists.
pub const CENSUS_NODES: usize = 256;

/// A census lists every node where fewer than this many could host the shape.
pub const CENSUS_WHOLE_BELOW_FEASIBLE: usize = 16;

/// A census lists every node where fewer than this many could host the shape now.
pub const CENSUS_WHOLE_BELOW_IMMEDIATE: usize = 8;

/// The weight of a new capacity-refusal sample, in parts per million (1/4).
pub const REFUSAL_WEIGHT_PPM: u64 = 250_000;

/// The pressure a request shape is under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pressure {
    /// Creates find room.
    Low,
    /// Unknown, or recovering.
    Suspect,
    /// Room is scarce: creates wait on tickets.
    High,
}

impl Pressure {
    /// The pressure's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Pressure::Low => "low",
            Pressure::Suspect => "suspect",
            Pressure::High => "high",
        }
    }
}

/// What a census of nodes counted for one shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Census {
    /// Whole copies of the request that fit in the free room of the immediate nodes.
    pub fit_slots: u64,
    /// Operations of the shape parked on tickets.
    pub parked: u64,
    /// Nodes the census listed, scaled to the whole list when it sampled.
    pub listed: u64,
    /// Nodes in the engine's membership.
    pub membership: u64,
    /// Immediate candidates.
    pub immediate: u64,
    /// Feasible candidates.
    pub feasible: u64,
}

/// The signals of one observation, in parts per million.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Signals {
    /// Whole copies of the request that fit now.
    pub fit_slots: u64,
    /// Operations parked on tickets.
    pub parked: u64,
    /// Demand per fit slot; `u64::MAX` with no slot.
    pub demand_per_slot_ppm: u64,
    /// Coverage of the membership.
    pub coverage_ppm: u64,
    /// The average of capacity refusals.
    pub refusals_ppm: u64,
    /// Immediate over feasible; 0 with nothing feasible.
    pub immediate_ppm: u64,
}

fn ratio_ppm(num: u64, den: u64) -> u64 {
    if den == 0 {
        return if num == 0 { 0 } else { u64::MAX };
    }
    let value = u128::from(num) * u128::from(PPM) / u128::from(den);
    u64::try_from(value).unwrap_or(u64::MAX)
}

impl Signals {
    /// The signals of `census` with the capacity refusal average `refusals_ppm`.
    pub fn of(census: &Census, refusals_ppm: u64) -> Self {
        Signals {
            fit_slots: census.fit_slots,
            parked: census.parked,
            demand_per_slot_ppm: ratio_ppm(census.parked.saturating_add(1), census.fit_slots),
            coverage_ppm: ratio_ppm(census.listed, census.membership).min(u64::from(PPM)),
            refusals_ppm,
            immediate_ppm: if census.feasible == 0 {
                0
            } else {
                ratio_ppm(census.immediate, census.feasible)
            },
        }
    }

    /// Whether any danger signal holds: no slot with waiters, demand per slot at least 2,
    /// capacity refusals at least 30 %, immediate candidates at most 20 % of feasible, coverage
    /// at most 50 %.
    pub fn danger(&self) -> bool {
        (self.fit_slots == 0 && self.parked > 0)
            || self.demand_per_slot_ppm >= DEMAND_PPM.0
            || self.refusals_ppm >= REFUSED_PPM.0
            || self.immediate_ppm <= IMMEDIATE_PPM.0
            || self.coverage_ppm <= COVERAGE_PPM.0
    }

    /// Whether every recovery condition holds: a fit slot, demand per slot at most 0.5,
    /// refusals at most 5 %, immediate at least 60 %, coverage at least 90 %.
    pub fn recovered(&self) -> bool {
        self.fit_slots >= 1
            && self.demand_per_slot_ppm <= DEMAND_PPM.1
            && self.refusals_ppm <= REFUSED_PPM.1
            && self.immediate_ppm >= IMMEDIATE_PPM.1
            && self.coverage_ppm >= COVERAGE_PPM.1
    }
}

/// The pressure of one shape over time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShapePressure {
    pressure: Pressure,
    /// Since when every observation was recovered, in the present pressure.
    recovering_since: Option<UnixMs>,
    observations: u32,
    refusals_ppm: u64,
    last_seen: UnixMs,
    /// An observation fell short of recovery, and the shape was not `low` since.
    strained: bool,
}

impl ShapePressure {
    /// A shape first seen at `now`: `suspect`.
    pub const fn new(now: UnixMs) -> Self {
        ShapePressure {
            pressure: Pressure::Suspect,
            recovering_since: None,
            observations: 0,
            refusals_ppm: 0,
            last_seen: now,
            strained: false,
        }
    }

    /// The pressure now.
    pub const fn pressure(&self) -> Pressure {
        self.pressure
    }

    /// Whether nothing says that room is scarce: the pressure is `low`, or the shape was observed
    /// and no observation since it is known fell short of recovery. Stock is built only then.
    pub const fn is_calm(&self) -> bool {
        match self.pressure {
            Pressure::Low => true,
            Pressure::Suspect => self.observations > 0 && !self.strained,
            Pressure::High => false,
        }
    }

    /// The capacity refusal average.
    pub const fn refusals_ppm(&self) -> u64 {
        self.refusals_ppm
    }

    /// When the shape was last observed or fed.
    pub const fn last_seen(&self) -> UnixMs {
        self.last_seen
    }

    /// Feeds the refusal average: 1 at a `capacity_unavailable`, 0 at a successful placement.
    pub fn feed(&mut self, capacity_refused: bool, now: UnixMs) {
        let sample = if capacity_refused { u64::from(PPM) } else { 0 };
        let keep = u64::from(PPM) - REFUSAL_WEIGHT_PPM;
        self.refusals_ppm =
            (self.refusals_ppm * keep + sample * REFUSAL_WEIGHT_PPM) / u64::from(PPM);
        self.last_seen = self.last_seen.max(now);
    }

    /// Observes `census` at `now`; answers the pressure after it.
    pub fn observe(&mut self, census: &Census, now: UnixMs) -> Pressure {
        self.last_seen = self.last_seen.max(now);
        self.observations = self.observations.saturating_add(1);
        let signals = Signals::of(census, self.refusals_ppm);
        let recovered = signals.recovered();
        self.strained |= !recovered;
        if signals.danger() {
            self.pressure = Pressure::High;
            self.recovering_since = None;
            return self.pressure;
        }
        if self.observations < RECOVERY_OBSERVATIONS || !recovered {
            self.recovering_since = None;
            if self.pressure == Pressure::Low {
                self.pressure = Pressure::Suspect;
            }
            return self.pressure;
        }
        let held = now.since(*self.recovering_since.get_or_insert(now));
        match self.pressure {
            Pressure::High if held >= HIGH_HOLD_MS => {
                self.pressure = Pressure::Suspect;
                // The second window starts here.
                self.recovering_since = Some(now);
            }
            Pressure::Suspect if held >= RECOVERY_HOLD_MS => {
                self.pressure = Pressure::Low;
                self.strained = false;
            }
            _ => {}
        }
        self.pressure
    }
}

/// How a grant acquires a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mechanism {
    /// A direct attempt at the best immediate candidate.
    Direct,
    /// Wait tickets to the best `fanout` feasible candidates; a large create puts the nodes with
    /// room first.
    Tickets {
        /// How many tickets.
        fanout: u32,
        /// Whether nodes with room go first.
        room_first: bool,
    },
    /// None now: no node is known to have room, and with no offers to wait for one the create
    /// waits in the queue.
    AwaitCapacity,
    /// None: stock is built from room nobody waits for, and there is none to be sure of.
    Declined,
}

/// What decides a grant's mechanism.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MechanismInput {
    /// The shape's pressure.
    pub pressure: Pressure,
    /// Immediate candidates found.
    pub immediate: usize,
    /// The create's vCPUs.
    pub vcpus: u32,
    /// The create's memory, in MiB.
    pub memory_mib: u64,
    /// The create builds warm stock.
    pub stock_build: bool,
    /// Nothing says that room for the shape is scarce ([`ShapePressure::is_calm`]).
    pub calm: bool,
}

/// The mechanism of a grant.
pub fn mechanism(input: &MechanismInput, settings: &PlacementSettings) -> Mechanism {
    if input.stock_build {
        return if input.calm && input.immediate > 0 {
            Mechanism::Direct
        } else {
            Mechanism::Declined
        };
    }
    if !settings.offers_enabled {
        return if input.immediate > 0 {
            Mechanism::Direct
        } else {
            Mechanism::AwaitCapacity
        };
    }
    if settings.is_large(input.vcpus, input.memory_mib) {
        return Mechanism::Tickets {
            fanout: settings.large_ticket_fanout,
            room_first: true,
        };
    }
    match input.pressure {
        Pressure::High => Mechanism::Tickets {
            fanout: settings.ticket_fanout,
            room_first: false,
        },
        Pressure::Low | Pressure::Suspect if input.immediate > 0 => Mechanism::Direct,
        Pressure::Low | Pressure::Suspect => Mechanism::Tickets {
            fanout: 1,
            room_first: false,
        },
    }
}

/// How many nodes a large create's walk looks at before nodes without room are enough for it.
pub const LARGE_WITHIN: usize = 256;

/// How many nodes the walk of a create under high pressure looks at before nodes without room are
/// enough for it: a ticket where there is room is an offer at once, and a full cell costs each
/// create no more than this.
pub const TICKETS_WITHIN: usize = 64;

/// How many holders of a template a create that needs room now looks at before it goes on to the
/// whole list.
pub const HOLDERS_WITHIN: usize = 256;

/// What a create looks for in the node list, by what it can use there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Need {
    /// Nodes with room for it now.
    Immediate,
    /// Nodes with room for it now, or any that could ever hold it once the walk looked at so many.
    ImmediateWithin(usize),
}

/// How far a create's walk of the node list goes: until it found `count` nodes of its need.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Reach {
    /// What it looks for.
    pub need: Need,
    /// How many of them.
    pub count: usize,
}

/// How far the walk of a create goes that asks for `vcpus` and `memory_mib` under `pressure`: as
/// far as the [`mechanism`] that follows has a use for.
pub fn reach(
    pressure: Pressure,
    vcpus: u32,
    memory_mib: u64,
    settings: &PlacementSettings,
) -> Reach {
    let of = |need, asked: u32| Reach {
        need,
        count: SAMPLE_IMMEDIATE.max(asked as usize),
    };
    if !settings.offers_enabled {
        of(Need::Immediate, 1)
    } else if settings.is_large(vcpus, memory_mib) {
        of(
            Need::ImmediateWithin(LARGE_WITHIN),
            settings.large_ticket_fanout,
        )
    } else if pressure == Pressure::High {
        of(
            Need::ImmediateWithin(TICKETS_WITHIN),
            settings.ticket_fanout,
        )
    } else {
        of(Need::Immediate, 1)
    }
}

#[cfg(test)]
#[path = "acquisition.test.rs"]
mod tests;
