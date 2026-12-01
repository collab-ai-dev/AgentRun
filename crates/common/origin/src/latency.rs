//! An origin's recent times to the first byte, shared by every broker that reads it.
//!
//! 112 buckets, each a quarter of a power of two of microseconds wide: buckets 0 to 3 hold 0 to
//! 3 µs; bucket `b` from 8 on holds `[(4 + b % 4) << (b / 4 − 2), (5 + b % 4) << (b / 4 − 2))` µs, up
//! to 2^28 µs (buckets 4 to 7 hold nothing). Two halves of 1,024 samples take turns, so a quantile
//! reads the last 1,024 to 2,048 requests; it needs at least 64 samples and answers the upper end of
//! its bucket. Recording is one atomic add on the sample count and one on the bucket.

use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

/// The number of buckets.
pub const BUCKETS: usize = 112;
/// Samples in one half.
pub const HALF_SAMPLES: u64 = 1024;
/// The fewest samples a quantile answers from.
pub const MIN_SAMPLES: u64 = 64;
/// The largest time a bucket holds, in microseconds.
pub const MAX_MICROS: u64 = 1 << 28;

/// The bucket of `micros`.
pub fn bucket_of(micros: u64) -> usize {
    if micros < 4 {
        return micros as usize;
    }
    if micros >= MAX_MICROS {
        return BUCKETS - 1;
    }
    let msb = 63 - micros.leading_zeros() as usize;
    let shift = msb - 2;
    4 * (shift + 2) + ((micros >> shift) as usize - 4)
}

/// The upper end of bucket `b`, in microseconds (exclusive).
pub fn bucket_upper(b: usize) -> u64 {
    if b < 4 {
        return b as u64 + 1;
    }
    if b < 8 {
        // Empty buckets: their upper end is where bucket 8 starts.
        return 4;
    }
    (5 + (b % 4) as u64) << (b / 4 - 2)
}

/// The recent times to the first byte of one origin.
pub struct FirstByteTimes {
    halves: [[AtomicU32; BUCKETS]; 2],
    recorded: AtomicU64,
}

impl Default for FirstByteTimes {
    fn default() -> Self {
        FirstByteTimes::new()
    }
}

impl fmt::Debug for FirstByteTimes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FirstByteTimes")
            .field("recorded", &self.recorded())
            .field("samples", &self.samples())
            .finish()
    }
}

impl FirstByteTimes {
    /// No samples.
    pub const fn new() -> Self {
        FirstByteTimes {
            halves: [
                [const { AtomicU32::new(0) }; BUCKETS],
                [const { AtomicU32::new(0) }; BUCKETS],
            ],
            recorded: AtomicU64::new(0),
        }
    }

    /// Records one request's time to its first byte.
    pub fn record(&self, elapsed: Duration) {
        let micros = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        let n = self.recorded.fetch_add(1, Ordering::Relaxed);
        let half = ((n / HALF_SAMPLES) % 2) as usize;
        if n.is_multiple_of(HALF_SAMPLES) && n > 0 {
            // This half starts over: its samples are the oldest.
            for cell in &self.halves[half] {
                cell.store(0, Ordering::Relaxed);
            }
        }
        self.halves[half][bucket_of(micros)].fetch_add(1, Ordering::Relaxed);
    }

    /// Requests recorded since the origin was made.
    pub fn recorded(&self) -> u64 {
        self.recorded.load(Ordering::Relaxed)
    }

    /// The samples a quantile reads now.
    pub fn samples(&self) -> u64 {
        self.halves
            .iter()
            .flatten()
            .map(|c| u64::from(c.load(Ordering::Relaxed)))
            .sum()
    }

    /// The `q` quantile (0 to 1) of the recent samples, as the upper end of its bucket, or `None`
    /// with fewer than 64 samples.
    pub fn quantile(&self, q: f64) -> Option<Duration> {
        let mut counts = [0u64; BUCKETS];
        for half in &self.halves {
            for (count, cell) in counts.iter_mut().zip(half) {
                *count += u64::from(cell.load(Ordering::Relaxed));
            }
        }
        let total: u64 = counts.iter().sum();
        if total < MIN_SAMPLES {
            return None;
        }
        let rank = ((q.clamp(0.0, 1.0) * total as f64).ceil() as u64).max(1);
        let mut seen = 0;
        for (b, count) in counts.iter().enumerate() {
            seen += count;
            if seen >= rank {
                return Some(Duration::from_micros(bucket_upper(b)));
            }
        }
        Some(Duration::from_micros(MAX_MICROS))
    }
}

#[cfg(test)]
#[path = "latency.test.rs"]
mod tests;
