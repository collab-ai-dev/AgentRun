//! The figures of one step of a part.

use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::levels::error::{NodeSnafu, Result};
use agentrun_bench::stats::Summary;
use serde::Serialize;

/// One step of a part, done many times by some threads at once.
#[derive(Clone, Debug, Serialize)]
pub struct Cell {
    /// The step.
    pub step: String,
    /// The threads that did it at once.
    pub at_once: usize,
    /// How many times it was done.
    pub done: usize,
    /// How long one took, in microseconds.
    pub micros: Option<Summary>,
    /// How many were done in a second, all threads together.
    pub per_second: Option<f64>,
    /// The bytes of one, where it moves any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The requests that all of them together sent to an origin, where they have one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requests: Option<u64>,
}

impl Cell {
    /// The cell of `step`, done by `at_once` threads in `all`, each taking a time of `each`.
    pub fn of(step: impl Into<String>, at_once: usize, each: &[Duration], all: Duration) -> Self {
        let micros: Vec<f64> = each.iter().map(|one| one.as_secs_f64() * 1e6).collect();
        Cell {
            step: step.into(),
            at_once,
            done: each.len(),
            micros: Summary::of(&micros),
            per_second: (!all.is_zero()).then(|| each.len() as f64 / all.as_secs_f64()),
            bytes: None,
            requests: None,
        }
    }

    /// The same cell, each of whose steps moves `bytes`.
    pub fn moving(mut self, bytes: u64) -> Self {
        self.bytes = Some(bytes);
        self
    }

    /// The same cell, whose steps together sent `requests` to their origin.
    pub fn asking(mut self, requests: u64) -> Self {
        self.requests = Some(requests);
        self
    }
}

impl Figures for Cell {
    fn figures(&self, metrics: &mut Metrics) {
        let name = format!("{}/{}", self.step, self.at_once);
        metrics.lower(
            format!("{name}/p50"),
            self.micros.map(|micros| micros.p50),
            "us",
        );
        metrics.lower(
            format!("{name}/p90"),
            self.micros.map(|micros| micros.p90),
            "us",
        );
        // Of fewer, the 99th of a hundred is the slowest of all.
        if self.done > 100 {
            metrics.lower(
                format!("{name}/p99"),
                self.micros.map(|micros| micros.p99),
                "us",
            );
        }
        if let Some(requests) = self.requests {
            metrics.lower(format!("{name}/requests"), Some(requests as f64), "");
        }
        match self.bytes {
            Some(bytes) => metrics.higher(
                format!("{name}/rate"),
                self.per_second
                    .map(|rate| rate * bytes as f64 / f64::from(1 << 20)),
                "MiB/s",
            ),
            None => metrics.higher(format!("{name}/rate"), self.per_second, "1/s"),
        }
    }
}

/// Has `threads` threads do `step` for each of `count` numbers, each taking the next one. Answers
/// how long each took and how long all took; the first that fails ends the run.
pub fn together(
    threads: usize,
    count: usize,
    step: impl Fn(usize) -> Result<()> + Sync,
) -> Result<(Vec<Duration>, Duration)> {
    let next = AtomicUsize::new(0);
    let begun = Instant::now();
    let mine = || -> Result<Vec<Duration>> {
        let mut took = Vec::new();
        loop {
            let number = next.fetch_add(1, Ordering::Relaxed);
            if number >= count {
                return Ok(took);
            }
            let started = Instant::now();
            step(number)?;
            took.push(started.elapsed());
        }
    };
    let each = std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads.max(1)).map(|_| scope.spawn(mine)).collect();
        running
            .into_iter()
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|_| fail("a thread", "it panicked"))
            })
            .collect::<Result<Vec<_>>>()
    })?;
    Ok((each.concat(), begun.elapsed()))
}

/// The error of `what`, for `reason`.
pub fn fail<T>(what: &str, reason: impl Display) -> Result<T> {
    NodeSnafu {
        what,
        reason: reason.to_string(),
    }
    .fail()
}

/// Names what failed.
pub trait Named<T> {
    fn named(self, what: &str) -> Result<T>;
}

impl<T, E: std::error::Error> Named<T> for std::result::Result<T, E> {
    fn named(self, what: &str) -> Result<T> {
        self.or_else(|error| {
            let mut reason = error.to_string();
            let mut source = error.source();
            while let Some(cause) = source {
                reason = format!("{reason}: {cause}");
                source = cause.source();
            }
            fail(what, reason)
        })
    }
}

#[cfg(test)]
#[path = "cell.test.rs"]
mod tests;
