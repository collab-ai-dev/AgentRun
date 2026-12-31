//! The calls of one create, in runs of consecutive calls of one step that ended alike: a create
//! that came late shows which step held it, and for how long.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Serialize;

/// The runs that are kept of a create. Past them a call is counted only where it extends the last
/// run.
const KEPT: usize = 128;

/// Consecutive calls of one step that ended alike. The times count from the create's request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Run {
    pub step: &'static str,
    /// `ok`, or the class of the failure.
    pub ended: String,
    pub calls: u32,
    pub from_us: u64,
    pub to_us: u64,
    pub longest_us: u64,
}

/// The runs of one create.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Runs(Vec<Run>);

impl Runs {
    /// Keeps a call of `step` that began at `began` and ended at `ended_at` as `ended` says.
    pub fn record(&mut self, step: &'static str, ended: &str, began: Duration, ended_at: Duration) {
        let took = micros(ended_at.saturating_sub(began));
        if let Some(last) = self.0.last_mut()
            && last.step == step
            && last.ended == ended
        {
            last.calls += 1;
            last.to_us = micros(ended_at);
            last.longest_us = last.longest_us.max(took);
        } else if self.0.len() < KEPT {
            self.0.push(Run {
                step,
                ended: ended.to_owned(),
                calls: 1,
                from_us: micros(began),
                to_us: micros(ended_at),
                longest_us: took,
            });
        }
    }

    /// The calls of each step.
    pub fn calls_by_step(&self) -> BTreeMap<&'static str, u32> {
        let mut calls = BTreeMap::new();
        for run in &self.0 {
            *calls.entry(run.step).or_default() += run.calls;
        }
        calls
    }

    /// The runs, in order.
    pub fn as_slice(&self) -> &[Run] {
        &self.0
    }
}

/// A time in whole microseconds.
pub fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "calls.test.rs"]
mod tests;
