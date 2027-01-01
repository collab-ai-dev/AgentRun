//! Where the time of a publication's step goes: each phase into its histogram, and all of them in
//! one line of the log as the step ends.

use std::fmt;
use std::time::{Duration, Instant};

use crate::metrics::{METRICS, PublicationPhase};

/// The phases of one step, in the order they ended.
#[derive(Debug)]
pub(crate) struct Phases {
    began: Instant,
    last: Instant,
    took: Vec<(PublicationPhase, Duration)>,
}

impl Phases {
    /// The step begins.
    pub(crate) fn begin() -> Self {
        let now = Instant::now();
        Phases {
            began: now,
            last: now,
            took: Vec::with_capacity(5),
        }
    }

    /// What ran since the last phase was `phase`.
    pub(crate) fn ended(&mut self, phase: PublicationPhase) {
        let now = Instant::now();
        let took = now - self.last;
        METRICS.phase_seconds.with(phase).observe_duration(took);
        self.took.push((phase, took));
        self.last = now;
    }

    /// From the step's begin to the end of its last phase, in milliseconds.
    pub(crate) fn total_ms(&self) -> u64 {
        u64::try_from((self.last - self.began).as_millis()).unwrap_or(u64::MAX)
    }
}

impl fmt::Display for Phases {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (n, (phase, took)) in self.took.iter().enumerate() {
            let between = if n == 0 { "" } else { ", " };
            write!(f, "{between}{} {} ms", phase.as_str(), took.as_millis())?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "phases.test.rs"]
mod tests;
