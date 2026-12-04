//! What a guest bench prints: one JSON line for each probe window, then the guest's report.

use std::time::Duration;

use serde::Serialize;

/// One window of a probe: its samples' latencies.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct ProbeWindow {
    /// The probe.
    pub probe: &'static str,
    /// The window's number, from 0.
    pub window: u32,
    /// Samples taken.
    pub samples: u64,
    /// Samples that failed.
    pub errors: u64,
    /// Latencies in microseconds.
    pub p50_us: f64,
    pub p90_us: f64,
    pub p99_us: f64,
    pub max_us: f64,
    pub mean_us: f64,
}

impl ProbeWindow {
    /// A window of `latencies` (unsorted) and `errors`.
    pub(crate) fn of(
        probe: &'static str,
        window: u32,
        mut latencies: Vec<Duration>,
        errors: u64,
    ) -> Self {
        latencies.sort_unstable();
        let micros = |d: Duration| d.as_secs_f64() * 1e6;
        let at = |q: f64| -> f64 {
            if latencies.is_empty() {
                return 0.0;
            }
            // The nearest-rank quantile.
            let rank = (q * latencies.len() as f64).ceil() as usize;
            micros(latencies[rank.clamp(1, latencies.len()) - 1])
        };
        let mean = if latencies.is_empty() {
            0.0
        } else {
            latencies.iter().map(|d| micros(*d)).sum::<f64>() / latencies.len() as f64
        };
        ProbeWindow {
            probe,
            window,
            samples: latencies.len() as u64,
            errors,
            p50_us: at(0.50),
            p90_us: at(0.90),
            p99_us: at(0.99),
            max_us: latencies.last().map(|d| micros(*d)).unwrap_or(0.0),
            mean_us: mean,
        }
    }
}

/// The guest's report at the end of a run.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct GuestReport {
    /// What ran.
    pub command: &'static str,
    /// The CPUs the guest sees.
    pub cpus: usize,
    /// Its windows, for a probe.
    pub windows: Vec<ProbeWindow>,
    /// Operations a load completed.
    pub operations: u64,
    /// Elapsed milliseconds.
    pub elapsed_ms: f64,
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
