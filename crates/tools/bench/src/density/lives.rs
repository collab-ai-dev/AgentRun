//! How long the sandboxes of a load live, and what the turnover of a window came to.
//!
//! - Lives are log-normal, from their median and their 99th percentile.
//! - A first sandbox takes what is left of a life: the population is old when the work begins, and
//!   of the sandboxes that are found alive at a random moment a long life is found in proportion
//!   to its length, and at any point of it. So as many end in the first minute as in any other.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::density::draw::Draws;
use crate::density::report::Spread;

/// The point of the normal distribution that 99 % lie below.
const NORMAL_P99: f64 = 2.326_347_874_040_841;

/// The lives of a run's sandboxes, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lives {
    mu: f64,
    sigma: f64,
}

impl Lives {
    /// Lives with `median` and `p99`, in seconds; refused where they make no distribution.
    pub fn new(median: f64, p99: f64) -> Result<Self, String> {
        if !(median.is_finite() && p99.is_finite() && median > 0.0 && p99 > median) {
            return Err(format!(
                "lives of a median of {median} s and a 99th percentile of {p99} s: the median is above 0 and below the percentile"
            ));
        }
        Ok(Lives {
            mu: median.ln(),
            sigma: (p99 / median).ln() / NORMAL_P99,
        })
    }

    /// The life of a sandbox that is created now.
    pub fn whole(&self, draws: &mut Draws) -> f64 {
        (self.mu + self.sigma * draws.normal()).exp()
    }

    /// What is left of the life of a sandbox that is found alive.
    pub fn rest(&self, draws: &mut Draws) -> f64 {
        let normal = draws.normal();
        draws.unit() * (self.mu + self.sigma * self.sigma + self.sigma * normal).exp()
    }
}

/// One sandbox's end and the start of the one that takes its place: the time of each phase that was
/// reached, in microseconds, and what failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Replacement {
    pub delete_us: Option<u64>,
    pub create_us: Option<u64>,
    pub ready_us: Option<u64>,
    pub usable_us: Option<u64>,
    /// The phases that failed and how, a delete's failure beside a create's.
    pub failures: Vec<String>,
}

/// What the turnover of a window came to.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Turnover {
    pub ended: usize,
    pub replaced: usize,
    pub delete_us: Option<Spread>,
    pub create_us: Option<Spread>,
    pub ready_us: Option<Spread>,
    pub usable_us: Option<Spread>,
    pub failures: BTreeMap<String, u64>,
}

impl Turnover {
    /// The turnover of `replacements`.
    pub fn of(replacements: &[Replacement]) -> Self {
        let spread = |phase: fn(&Replacement) -> Option<u64>| {
            Spread::of(replacements.iter().filter_map(phase).collect())
        };
        let mut failures = BTreeMap::new();
        for failure in replacements.iter().flat_map(|one| &one.failures) {
            *failures.entry(failure.clone()).or_default() += 1;
        }
        Turnover {
            ended: replacements.len(),
            replaced: (replacements.iter())
                .filter(|one| one.usable_us.is_some())
                .count(),
            delete_us: spread(|one| one.delete_us),
            create_us: spread(|one| one.create_us),
            ready_us: spread(|one| one.ready_us),
            usable_us: spread(|one| one.usable_us),
            failures,
        }
    }
}

#[cfg(test)]
#[path = "lives.test.rs"]
mod tests;
