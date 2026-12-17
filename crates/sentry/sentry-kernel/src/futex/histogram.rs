//! The record of when a queued waiter's wake arrived, measured from the start of its look: 128
//! buckets of 125 ns (the first 16 µs), the arrivals past them, and the looks that ended unwoken.
//! The record is process-wide; only a build with the `futex-histogram` feature writes it.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};

/// The width of a bucket.
pub const WIDTH_NS: u64 = 125;
/// The buckets.
pub const BUCKETS: usize = 128;

static CAUGHT: [AtomicU64; BUCKETS] = [const { AtomicU64::new(0) }; BUCKETS];
static OVER: AtomicU64 = AtomicU64::new(0);
static MISSED: AtomicU64 = AtomicU64::new(0);
static LOOK_NS: AtomicU64 = AtomicU64::new(0);

/// The marks the report gives the running share of.
const MARKS: [u64; 7] = [500, 1_000, 2_000, 3_000, 5_000, 10_000, 16_000];

/// Records the length of the look the waiters take.
pub fn set_look(ns: u64) {
    LOOK_NS.store(ns, Ordering::Relaxed);
}

/// A wake that arrived `ns` into the look.
pub fn caught(ns: u64) {
    let bucket = usize::try_from(ns / WIDTH_NS).unwrap_or(usize::MAX);
    match CAUGHT.get(bucket) {
        Some(count) => count.fetch_add(1, Ordering::Relaxed),
        None => OVER.fetch_add(1, Ordering::Relaxed),
    };
}

/// A look that ended with no wake.
pub fn missed() {
    MISSED.fetch_add(1, Ordering::Relaxed);
}

/// The buckets' counts, the arrivals past them, and the looks that ended unwoken.
pub fn counts() -> (Vec<u64>, u64, u64) {
    let buckets = CAUGHT.iter().map(|c| c.load(Ordering::Relaxed)).collect();
    (
        buckets,
        OVER.load(Ordering::Relaxed),
        MISSED.load(Ordering::Relaxed),
    )
}

/// The record as lines: a header, the running share of all waits by each mark, the share
/// missed, then one line per bucket that holds something.
pub fn report() -> String {
    let (buckets, over, missed) = counts();
    let in_buckets: u64 = buckets.iter().sum();
    let waits = in_buckets + over + missed;
    let share = |n: u64| {
        if waits == 0 {
            0.0
        } else {
            n as f64 * 100.0 / waits as f64
        }
    };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "FUTEXWAKE look_ns={} width_ns={WIDTH_NS} waits={waits} caught={} over={over} missed={missed}",
        LOOK_NS.load(Ordering::Relaxed),
        waits - over - missed,
    );
    let last_start = WIDTH_NS * (BUCKETS as u64 - 1);
    for mark in MARKS {
        let by: u64 = buckets
            .iter()
            .enumerate()
            .filter(|(i, _)| (*i as u64) * WIDTH_NS < mark)
            .map(|(_, n)| n)
            .sum();
        let past = if mark > last_start {
            " (past the look)"
        } else {
            ""
        };
        let _ = writeln!(out, "FUTEXWAKE by_{mark}ns {:.3}%{past}", share(by));
    }
    let _ = writeln!(out, "FUTEXWAKE missed {:.3}%", share(missed));
    for (i, n) in buckets.iter().enumerate().filter(|(_, n)| **n > 0) {
        let low = i as u64 * WIDTH_NS;
        let _ = writeln!(out, "FUTEXWAKE bucket {low} {} {n}", low + WIDTH_NS);
    }
    out
}

#[cfg(test)]
#[path = "histogram.test.rs"]
mod tests;
