//! The steps of a start inside a driver, timed for the node's phases.
//!
//! A start ([`crate::StartRequest`]) may carry a [`StartSteps`]: the driver adds each step's time
//! to it, and the node records the steps as phases nested in its own `boot` or `restore` phase.
//! A start that carries none reads no clock for its steps.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// A step of a start inside a driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartStep {
    /// Checks, plans and paths: everything before a process is taken.
    Prepare,
    /// The VMM process taken or spawned, and claimed.
    Claim,
    /// The start's files staged where the VMM reads them.
    Stage,
    /// The VMM's load of the checkpoint.
    Load,
    /// The VMM's configuration and boot calls.
    Configure,
    /// What the driver keeps after the VMM answered: its files, sockets and state.
    Settle,
}

impl StartStep {
    /// Every step, in the order a start runs them.
    pub const ALL: [StartStep; 6] = [
        StartStep::Prepare,
        StartStep::Claim,
        StartStep::Stage,
        StartStep::Load,
        StartStep::Configure,
        StartStep::Settle,
    ];

    const fn index(self) -> usize {
        match self {
            StartStep::Prepare => 0,
            StartStep::Claim => 1,
            StartStep::Stage => 2,
            StartStep::Load => 3,
            StartStep::Configure => 4,
            StartStep::Settle => 5,
        }
    }
}

/// The time each step of one start took, in nanoseconds.
#[derive(Debug, Default)]
pub struct StartSteps {
    nanos: [AtomicU64; 6],
}

impl StartSteps {
    /// No step timed yet.
    pub fn new() -> Self {
        StartSteps::default()
    }

    /// Adds `took` to a step.
    pub fn add(&self, step: StartStep, took: Duration) {
        let nanos = u64::try_from(took.as_nanos()).unwrap_or(u64::MAX);
        self.nanos[step.index()].fetch_add(nanos, Ordering::Relaxed);
    }

    /// The time a step took so far.
    pub fn took(&self, step: StartStep) -> Duration {
        Duration::from_nanos(self.nanos[step.index()].load(Ordering::Relaxed))
    }

    /// The steps that took any time, in [`StartStep::ALL`]'s order.
    pub fn timed(&self) -> impl Iterator<Item = (StartStep, Duration)> + '_ {
        StartStep::ALL
            .into_iter()
            .map(|step| (step, self.took(step)))
            .filter(|(_, took)| !took.is_zero())
    }
}

/// The laps of one start: each lap adds the time since the last to its step.
#[derive(Debug)]
pub struct StepLaps<'a> {
    steps: Option<&'a StartSteps>,
    mark: Option<Instant>,
}

impl<'a> StepLaps<'a> {
    /// Starts the laps of a start: one clock read where there are steps to fill, none otherwise.
    pub fn start(steps: Option<&'a StartSteps>) -> Self {
        StepLaps {
            steps,
            mark: steps.map(|_| Instant::now()),
        }
    }

    /// Ends `step`, which began at the last lap, and marks now.
    pub fn lap(&mut self, step: StartStep) {
        let (Some(steps), Some(mark)) = (self.steps, self.mark) else {
            return;
        };
        let now = Instant::now();
        steps.add(step, now.saturating_duration_since(mark));
        self.mark = Some(now);
    }
}

#[cfg(test)]
#[path = "steps.test.rs"]
mod tests;
