//! Callers that repeat one step for a time, and what each call of the step came to.

use std::collections::BTreeMap;
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_cp_store::backend::{Access, Tx};
use agentrun_cp_store::error::Result;
use agentrun_cp_store::metrics::{METRICS, RerunCause};
use serde::Serialize;

use super::cell::Cell;

/// The most messages of failed calls a record keeps.
const FAILURES: usize = 8;

/// One call of a step.
#[derive(Clone, Copy, Debug)]
struct Sample {
    call: &'static str,
    took: Duration,
    statements: u64,
}

/// The calls one caller made.
#[derive(Debug, Default)]
pub struct Samples {
    made: Vec<Sample>,
    failures: Vec<String>,
    failed: u64,
}

impl Samples {
    /// Runs one call and times it; `None` where it failed.
    pub fn call<T>(
        &mut self,
        cell: &Cell,
        call: &'static str,
        access: Access,
        body: impl Fn(&mut dyn Tx) -> Result<T>,
    ) -> Option<T> {
        let began = Instant::now();
        let answer = cell.store.call_blocking(access, &|tx| {
            let answer = body(tx)?;
            Ok((answer, tx.statements()))
        });
        let took = began.elapsed();
        match answer {
            Ok((answer, statements)) => {
                self.made.push(Sample {
                    call,
                    took,
                    statements,
                });
                Some(answer)
            }
            Err(error) => {
                self.fail(call, &error);
                None
            }
        }
    }

    /// Counts a call that failed.
    pub fn fail(&mut self, call: &'static str, error: &dyn std::fmt::Display) {
        self.failed += 1;
        if self.failures.len() < FAILURES {
            self.failures.push(format!("{call}: {error}"));
        }
    }
}

/// What one round of a case came to.
#[derive(Debug, Default)]
pub struct Round {
    samples: Samples,
    wall: Duration,
    contended: u64,
    unavailable: u64,
}

/// Runs `step` on `callers` threads for `time`. A step that has begun is ended.
pub fn drive(callers: usize, time: Duration, step: impl Fn(usize, &mut Samples) + Sync) -> Round {
    let stop = AtomicBool::new(false);
    let start = Barrier::new(callers + 1);
    let reruns = |cause| METRICS.reruns_total.get(cause);
    let before = [RerunCause::Contended, RerunCause::Unavailable].map(reruns);
    let mut round = Round::default();
    std::thread::scope(|scope| {
        let running: Vec<_> = (0..callers)
            .map(|caller| {
                let (stop, start, step) = (&stop, &start, &step);
                scope.spawn(move || {
                    let mut samples = Samples::default();
                    start.wait();
                    while !stop.load(Ordering::Relaxed) {
                        step(caller, &mut samples);
                    }
                    samples
                })
            })
            .collect();
        start.wait();
        let began = Instant::now();
        std::thread::sleep(time);
        stop.store(true, Ordering::Relaxed);
        for thread in running {
            match thread.join() {
                Ok(samples) => {
                    round.samples.made.extend(samples.made);
                    round.samples.failures.extend(samples.failures);
                    round.samples.failed += samples.failed;
                }
                Err(_) => round.samples.failed += 1,
            }
        }
        round.wall = began.elapsed();
    });
    let after = [RerunCause::Contended, RerunCause::Unavailable].map(reruns);
    round.contended = after[0].saturating_sub(before[0]);
    round.unavailable = after[1].saturating_sub(before[1]);
    round
}

/// The calls of one name in a case, over all rounds.
#[derive(Clone, Debug, Serialize)]
pub struct Call {
    call: &'static str,
    count: usize,
    per_second: f64,
    p50_us: f64,
    p99_us: f64,
    p999_us: f64,
    max_us: f64,
    /// The fewest and the most statements one transaction sent.
    statements: [u64; 2],
}

/// A case at a number of callers.
#[derive(Debug, Serialize)]
pub struct Measured {
    case: &'static str,
    callers: usize,
    /// Steps' calls a second, by round: how far the rounds lie apart.
    round_per_second: Vec<f64>,
    calls: Vec<Call>,
    /// Transactions run again inside their call.
    reruns_contended: u64,
    reruns_unavailable: u64,
    failed: u64,
    failures: Vec<String>,
    #[serde(skip)]
    rounds: Vec<Round>,
}

impl Measured {
    pub fn new(case: &'static str, callers: usize) -> Self {
        Measured {
            case,
            callers,
            round_per_second: Vec::new(),
            calls: Vec::new(),
            reruns_contended: 0,
            reruns_unavailable: 0,
            failed: 0,
            failures: Vec::new(),
            rounds: Vec::new(),
        }
    }

    pub fn callers(&self) -> usize {
        self.callers
    }

    pub fn add(&mut self, round: Round) {
        self.rounds.push(round);
    }

    /// What is wrong with the case: calls that failed, or none that was made.
    pub fn unsound(&self) -> Option<String> {
        let place = format!("{} of {} callers", self.case, self.callers);
        if self.failed > 0 {
            let first = self.failures.first().map_or("", String::as_str);
            return Some(format!("{place}: {} calls failed: {first}", self.failed));
        }
        self.calls
            .is_empty()
            .then(|| format!("{place} made no call"))
    }

    /// The case in lines of text.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for call in &self.calls {
            text += &format!(
                "\n{:<14}{:<24}{:>7}{:>9}{:>11.0}{:>11.0}{:>11.0}{:>7} to {}",
                self.case,
                call.call,
                self.callers,
                call.count,
                call.p50_us,
                call.p99_us,
                call.per_second,
                call.statements[0],
                call.statements[1],
            );
        }
        text
    }

    /// Sums its rounds up.
    pub fn summed(mut self) -> Self {
        let mut by_call: BTreeMap<&'static str, Vec<Sample>> = BTreeMap::new();
        let mut wall = Duration::ZERO;
        for round in std::mem::take(&mut self.rounds) {
            let made = round.samples.made.len() as f64;
            self.round_per_second.push(made / round.wall.as_secs_f64());
            wall += round.wall;
            self.reruns_contended += round.contended;
            self.reruns_unavailable += round.unavailable;
            self.failed += round.samples.failed;
            self.failures.extend(round.samples.failures);
            for sample in round.samples.made {
                by_call.entry(sample.call).or_default().push(sample);
            }
        }
        self.failures.truncate(FAILURES);
        self.calls = by_call
            .into_iter()
            .map(|(call, samples)| summary(call, samples, wall))
            .collect();
        self
    }
}

impl Figures for Measured {
    fn figures(&self, metrics: &mut Metrics) {
        for call in &self.calls {
            let name =
                |figure: &str| format!("{}/{}/{}/{figure}", self.case, call.call, self.callers);
            metrics.lower(name("p50"), Some(call.p50_us), "us");
            metrics.lower(name("p99"), Some(call.p99_us), "us");
            metrics.higher(name("rate"), Some(call.per_second), "1/s");
            let most = Some(call.statements[1] as f64);
            metrics.lower(name("statements"), most, "statements");
        }
    }
}

fn summary(call: &'static str, mut samples: Vec<Sample>, wall: Duration) -> Call {
    samples.sort_by_key(|sample| sample.took);
    // Nearest rank: the p99 of 30 samples is the slowest one.
    let at = |per_mille: usize| {
        let rank = (per_mille * samples.len()).div_ceil(1000).max(1);
        samples
            .get(rank - 1)
            .map_or(f64::NAN, |sample| sample.took.as_secs_f64() * 1e6)
    };
    let statements = samples.iter().map(|sample| sample.statements);
    Call {
        call,
        count: samples.len(),
        per_second: samples.len() as f64 / wall.as_secs_f64(),
        p50_us: at(500),
        p99_us: at(990),
        p999_us: at(999),
        max_us: at(1000),
        statements: [
            statements.clone().min().unwrap_or(0),
            statements.max().unwrap_or(0),
        ],
    }
}

#[cfg(test)]
#[path = "drive.test.rs"]
mod tests;
