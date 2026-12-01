//! The gate of a drive's updates: one atomic word that holds the count of engines attached
//! (bits 0 to 19), the count of engines joined to an update (bits 20 to 39), and the flags
//! applying, mutated and superseded above them.
//!
//! Creating an engine attaches it and dropping it detaches it. An update begins only when every
//! attached engine has joined; the last engine to join applies it. An engine that leaves an
//! update before it applied supersedes it: no engine joins it any more until every joined engine
//! has left.

use std::sync::atomic::{AtomicU64, Ordering};

use snafu::ensure;

use super::error::{Result, UpdateSnafu};

const COUNT: u64 = (1 << 20) - 1;
const JOINED_SHIFT: u32 = 20;
const JOINED_ONE: u64 = 1 << JOINED_SHIFT;
const APPLYING: u64 = 1 << 40;
const MUTATED: u64 = 1 << 41;
const SUPERSEDED: u64 = 1 << 42;

/// The most engines one image serves: a block counts at most 31 shared holds.
pub(crate) const MAX_ENGINES: u64 = 31;

/// What a join found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Joined {
    /// Other attached engines have not joined yet.
    Waiting,
    /// Every attached engine has joined: this one applies the update.
    Last,
}

/// The gate word.
#[derive(Debug)]
pub(crate) struct Gate(AtomicU64);

fn attached(word: u64) -> u64 {
    word & COUNT
}

fn joined(word: u64) -> u64 {
    (word >> JOINED_SHIFT) & COUNT
}

impl Gate {
    /// A gate with one engine attached.
    pub(crate) fn new() -> Self {
        Gate(AtomicU64::new(1))
    }

    /// The engines attached.
    pub(crate) fn attached(&self) -> u64 {
        attached(self.0.load(Ordering::Acquire))
    }

    /// Whether an engine changed the writer since the last seal.
    pub(crate) fn mutated(&self) -> bool {
        self.0.load(Ordering::Acquire) & MUTATED != 0
    }

    /// Attaches one more engine. Refused past [`MAX_ENGINES`] and while an update is joined.
    pub(crate) fn attach(&self) -> Result<()> {
        self.0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
                (attached(word) < MAX_ENGINES && joined(word) == 0).then_some(word + 1)
            })
            .map(drop)
            .or_else(|word| {
                UpdateSnafu {
                    reason: if attached(word) >= MAX_ENGINES {
                        "an image serves at most 31 engines"
                    } else {
                        "an engine cannot attach while an update is joined"
                    },
                }
                .fail()
            })
    }

    /// Detaches an engine that is not joined.
    pub(crate) fn detach(&self) {
        let _ = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
                Some(word - u64::from(attached(word) > 0))
            });
    }

    /// Marks the writer changed since the last seal.
    pub(crate) fn mark_mutated(&self) {
        if self.0.load(Ordering::Relaxed) & MUTATED == 0 {
            self.0.fetch_or(MUTATED, Ordering::AcqRel);
        }
    }

    /// Joins the update; the last engine to join starts applying it.
    pub(crate) fn join(&self) -> Result<Joined> {
        let mut last = false;
        let result = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
                if word & (SUPERSEDED | APPLYING) != 0 || joined(word) >= attached(word) {
                    return None;
                }
                let word = word + JOINED_ONE;
                last = joined(word) == attached(word);
                Some(if last { word | APPLYING } else { word })
            });
        match result {
            Ok(_) if last => Ok(Joined::Last),
            Ok(_) => Ok(Joined::Waiting),
            Err(word) => UpdateSnafu {
                reason: if word & SUPERSEDED != 0 {
                    "the update was superseded: an engine left it before it applied"
                } else if word & APPLYING != 0 {
                    "an update is being applied"
                } else {
                    "every attached engine has joined already"
                },
            }
            .fail(),
        }
    }

    /// Ends the application of an update. One that sealed the writer clears mutated; one that
    /// failed keeps it, so the next seal writes again.
    pub(crate) fn applied(&self, sealed: bool) {
        let clear = APPLYING | if sealed { MUTATED } else { 0 };
        self.0.fetch_and(!clear, Ordering::AcqRel);
    }

    /// Leaves the update. Leaving one that has not applied supersedes it; the last engine to
    /// leave clears that.
    pub(crate) fn leave(&self, applied: bool) {
        let _ = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |word| {
                if joined(word) == 0 {
                    return None;
                }
                let mut word = word - JOINED_ONE;
                if joined(word) == 0 {
                    word &= !SUPERSEDED;
                } else if !applied {
                    word |= SUPERSEDED;
                }
                Some(word)
            });
    }

    /// Refuses an update a lone engine applies while other engines are attached.
    pub(crate) fn check_alone(&self) -> Result<()> {
        ensure!(
            self.attached() == 1,
            UpdateSnafu {
                reason: "a lone engine that is not the drive's only engine refuses the update",
            }
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "gate.test.rs"]
mod tests;
