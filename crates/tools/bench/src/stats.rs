//! Order statistics of a cell's samples.

use serde::Serialize;

/// The spread of a cell's samples.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub min: f64,
    pub p50: f64,
    pub p90: f64,
    pub p99: f64,
    pub max: f64,
    pub mean: f64,
}

impl Summary {
    /// The summary of `samples`, or `None` when there are none. Percentiles are nearest-rank: the
    /// p99 of 30 samples is the slowest sample.
    pub fn of(samples: &[f64]) -> Option<Self> {
        let mut sorted = samples.to_vec();
        sorted.sort_by(f64::total_cmp);
        let (min, max) = (*sorted.first()?, *sorted.last()?);
        let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
        Some(Self {
            min,
            p50: nearest_rank(&sorted, 50),
            p90: nearest_rank(&sorted, 90),
            p99: nearest_rank(&sorted, 99),
            max,
            mean,
        })
    }
}

/// The median of the samples there are, by nearest rank.
pub fn median(samples: impl IntoIterator<Item = f64>) -> Option<f64> {
    let samples: Vec<f64> = samples.into_iter().collect();
    Summary::of(&samples).map(|summary| summary.p50)
}

/// The nearest-rank percentile of sorted, non-empty samples.
fn nearest_rank(sorted: &[f64], percent: usize) -> f64 {
    let rank = (percent * sorted.len()).div_ceil(100).max(1);
    sorted
        .get(rank - 1)
        .or(sorted.last())
        .copied()
        .unwrap_or(f64::NAN)
}

#[cfg(test)]
#[path = "stats.test.rs"]
mod tests;
