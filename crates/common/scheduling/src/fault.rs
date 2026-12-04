//! Fault scores: how much a node, or a subject at a node, has failed lately.
//!
//! A score is a level in [0, 1), held in units of 2^-16, with the instant it last changed, a
//! busy hold and a trip flag. The level decays with a half-life of 5 s, computed rather than
//! ticked: whole halvings are a shift, the rest is quantized to 1/64 of a half-life from a table,
//! 16 or more halvings give none, and a level below 1/64 reads as none. An instant before the
//! last change decays nothing.
//!
//! | Event | Level after, with d the level decayed to now |
//! |---|---|
//! | Fault | d + (1 - d) / 2 |
//! | Busy, with a retry-after | d + (1 - d) / 4; band at least 2 until the retry-after |
//! | Success | d / 8; a trip and a busy hold end |
//!
//! A fault or busy answer that leaves the level at 5/8 or more trips the score (two faults in a
//! row, or four busy answers, from clear). The trip ends at a success, or once the level decays
//! below 1/64. Only a node's own score trips and gates; a subject's score only ranks.

use std::fmt;

use crate::value::UnixMs;

/// The level 1, in units of 2^-16.
pub const LEVEL_ONE: u32 = 1 << 16;

/// The half-life of a level.
pub const HALF_LIFE_MS: u64 = 5_000;

/// A decayed level below this reads as none (1/64).
pub const NONE_BELOW: u32 = LEVEL_ONE / 64;

/// A fault or busy answer that leaves the level at this or more trips the score (5/8).
pub const TRIP_AT: u32 = LEVEL_ONE / 8 * 5;

/// The shortest busy hold.
pub const BUSY_HOLD_MIN_MS: u64 = 100;

/// The longest busy hold.
pub const BUSY_HOLD_MAX_MS: u64 = 5_000;

/// The lowest band while a busy hold lasts.
pub const BUSY_BAND_FLOOR: FaultBand = FaultBand(2);

/// The least time between two trials of a tripped node.
pub const TRIAL_SPACING_MS: u64 = 1_000;

/// 2^(-k/64) in units of 2^-16, for k in 0..64.
const DECAY: [u32; 64] = [
    65536, 64830, 64132, 63441, 62757, 62081, 61413, 60751, 60097, 59449, 58809, 58176, 57549,
    56929, 56316, 55709, 55109, 54515, 53928, 53347, 52773, 52204, 51642, 51085, 50535, 49991,
    49452, 48920, 48393, 47871, 47356, 46846, 46341, 45842, 45348, 44859, 44376, 43898, 43425,
    42958, 42495, 42037, 41584, 41136, 40693, 40255, 39821, 39392, 38968, 38548, 38133, 37722,
    37316, 36914, 36516, 36123, 35734, 35349, 34968, 34591, 34219, 33850, 33486, 33125,
];

/// A score's level in eighths, 0 to 7: lower ranks better.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FaultBand(u8);

impl FaultBand {
    /// The clear band.
    pub const CLEAR: FaultBand = FaultBand(0);

    /// The worst band.
    pub const WORST: FaultBand = FaultBand(7);

    /// The band of a level in units of 2^-16.
    pub const fn of_level(level: u32) -> Self {
        let band = level >> 13;
        FaultBand(if band > 7 { 7 } else { band as u8 })
    }

    /// The band's number, 0 to 7.
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl fmt::Display for FaultBand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/8", self.0)
    }
}

/// An answer weighed in a score.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaultEvent {
    /// A fault: no answer, an indeterminate outcome, a node fault, a host fault.
    Fault,
    /// A busy answer, with the retry-after it advised.
    Busy {
        /// The advised wait; held to 100 ms to 5 s.
        retry_after_ms: u64,
    },
    /// A success: the create was accepted or ready, or a take was taken.
    Success,
}

/// Whether a create may try a node now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gate {
    /// The node is not tripped.
    Open,
    /// The node is tripped and may take one trial create now.
    Trial,
    /// The node is tripped and takes no create: it counts as feasible but is no candidate.
    Shut,
}

/// A fault score.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FaultScore {
    level: u16,
    changed_at: UnixMs,
    busy_until: Option<UnixMs>,
    tripped: bool,
}

impl FaultScore {
    /// A clear score.
    pub const fn clear() -> Self {
        FaultScore {
            level: 0,
            changed_at: UnixMs(0),
            busy_until: None,
            tripped: false,
        }
    }

    /// The level decayed to `now`, in units of 2^-16.
    pub fn level_at(&self, now: UnixMs) -> u32 {
        let elapsed = now.since(self.changed_at);
        let halvings = elapsed / HALF_LIFE_MS;
        if halvings >= 16 {
            return 0;
        }
        // `elapsed % HALF_LIFE_MS` is below the half-life, so the step is below 64.
        let step = ((elapsed % HALF_LIFE_MS) * 64 / HALF_LIFE_MS) as usize;
        let factor = DECAY.get(step).copied().unwrap_or(0);
        // `halvings` is below 16 here.
        let level = (u64::from(self.level) * u64::from(factor)) >> (16 + halvings as u32);
        // The product is below 2^32 before the shift.
        let level = level as u32;
        if level < NONE_BELOW { 0 } else { level }
    }

    /// The band at `now`: the level in eighths, at least 2 while a busy hold lasts.
    pub fn band_at(&self, now: UnixMs) -> FaultBand {
        let band = FaultBand::of_level(self.level_at(now));
        if self.is_busy_at(now) {
            band.max(BUSY_BAND_FLOOR)
        } else {
            band
        }
    }

    /// Whether a busy hold lasts at `now`.
    pub fn is_busy_at(&self, now: UnixMs) -> bool {
        self.busy_until.is_some_and(|until| now < until)
    }

    /// Whether the score is tripped at `now`: a trip ends once the level decays below 1/64.
    pub fn is_tripped_at(&self, now: UnixMs) -> bool {
        self.tripped && self.level_at(now) > 0
    }

    /// Whether the score is clear at `now` (no level, no hold, no trip): an entry holding only
    /// clear scores may be dropped.
    pub fn is_clear_at(&self, now: UnixMs) -> bool {
        self.level_at(now) == 0 && !self.is_busy_at(now)
    }

    /// Weighs `event` at `now`.
    pub fn record(&mut self, event: FaultEvent, now: UnixMs) {
        let decayed = self.level_at(now);
        if decayed == 0 {
            self.tripped = false;
        }
        let level = match event {
            FaultEvent::Fault => decayed + (LEVEL_ONE - decayed) / 2,
            FaultEvent::Busy { retry_after_ms } => {
                let hold = retry_after_ms.clamp(BUSY_HOLD_MIN_MS, BUSY_HOLD_MAX_MS);
                let until = now.plus(hold);
                self.busy_until = Some(self.busy_until.map_or(until, |held| held.max(until)));
                decayed + (LEVEL_ONE - decayed) / 4
            }
            FaultEvent::Success => {
                self.tripped = false;
                self.busy_until = None;
                decayed / 8
            }
        };
        if !matches!(event, FaultEvent::Success) && level >= TRIP_AT {
            self.tripped = true;
        }
        // Every level above stays below 2^16.
        self.level = u16::try_from(level).unwrap_or(u16::MAX);
        self.changed_at = self.changed_at.max(now);
    }

    /// The gate of a node whose own score this is, at `now`: a tripped node takes a trial where
    /// none is out, a second has passed since the last and its busy hold is over; it is shut
    /// otherwise.
    pub fn gate_at(&self, now: UnixMs, trial_out: bool, last_trial: Option<UnixMs>) -> Gate {
        if !self.is_tripped_at(now) {
            return Gate::Open;
        }
        let spaced = last_trial.is_none_or(|last| now.since(last) >= TRIAL_SPACING_MS);
        if !trial_out && spaced && !self.is_busy_at(now) {
            Gate::Trial
        } else {
            Gate::Shut
        }
    }
}

#[cfg(test)]
#[path = "fault.test.rs"]
mod tests;
