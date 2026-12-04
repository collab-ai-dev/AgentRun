//! The tally of calls: totals and, for each number, whether it was made and whether it ever
//! answered without an error. It is all atomics, so a zeroed shared mapping is a tally that every
//! child adds to, and the counts outlive the child that made them.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::mix::CALL_RANGE;

const NUMBERS: usize = CALL_RANGE as usize;

/// Numbers a `fuzz-never-ok` line holds.
pub const NEVER_OK_PER_LINE: usize = 30;

/// The counts of every call the children made.
#[derive(Debug)]
#[repr(C)]
pub struct Tally {
    pub calls: AtomicU64,
    pub ok: AtomicU64,
    made: [AtomicU64; NUMBERS],
    succeeded: [AtomicU64; NUMBERS],
}

impl Default for Tally {
    fn default() -> Tally {
        Tally {
            calls: AtomicU64::new(0),
            ok: AtomicU64::new(0),
            made: std::array::from_fn(|_| AtomicU64::new(0)),
            succeeded: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }
}

/// Whether a raw answer is an error: -4,095 to -1.
pub const fn is_error(result: i64) -> bool {
    result < 0 && result >= -4095
}

impl Tally {
    /// Adds one call of `nr` that answered `result`. Takes no lock and allocates nothing.
    pub fn record(&self, nr: u32, result: i64) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let i = nr as usize;
        if let Some(m) = self.made.get(i) {
            m.fetch_add(1, Ordering::Relaxed);
        }
        if !is_error(result) {
            self.ok.fetch_add(1, Ordering::Relaxed);
            if let Some(s) = self.succeeded.get(i) {
                s.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// The numbers made at least once that never answered without an error, rising.
    pub fn never_ok(&self) -> Vec<u32> {
        (0..NUMBERS)
            .filter(|&i| {
                self.made[i].load(Ordering::Relaxed) > 0
                    && self.succeeded[i].load(Ordering::Relaxed) == 0
            })
            .map(|i| i as u32)
            .collect()
    }

    /// The `fuzz-never-ok: <numbers>` lines, 30 numbers a line.
    pub fn never_ok_lines(&self) -> Vec<String> {
        self.never_ok()
            .chunks(NEVER_OK_PER_LINE)
            .map(|chunk| {
                let list: Vec<String> = chunk.iter().map(u32::to_string).collect();
                format!("fuzz-never-ok: {}", list.join(" "))
            })
            .collect()
    }
}

/// The children's ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ends {
    /// Children that ended before their kill.
    pub finished: u64,
    /// Children killed at their time, or at once when they stopped.
    pub timed_out: u64,
    /// Children that timed out with every thread asleep.
    pub asleep: u64,
}

/// The last line: `fuzz: finished=N timed_out=N asleep=N calls=N ok=N`.
pub fn summary(ends: &Ends, tally: &Tally) -> String {
    format!(
        "fuzz: finished={} timed_out={} asleep={} calls={} ok={}",
        ends.finished,
        ends.timed_out,
        ends.asleep,
        tally.calls.load(Ordering::Relaxed),
        tally.ok.load(Ordering::Relaxed)
    )
}

#[cfg(test)]
#[path = "tally.test.rs"]
mod tests;
