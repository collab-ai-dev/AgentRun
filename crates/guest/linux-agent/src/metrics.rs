//! The guest's metrics: uptime, processes, load, memory as the guest sees it, and its OOM kills.

use agentrun_guest_wire::operations::{MemoryMetricScope, MetricsResponse};
use serde::Serialize;

use crate::guard::GuardShared;
use crate::oom::OomRecord;

/// `MemTotal` and `MemAvailable` of `/proc/meminfo`, in bytes.
pub fn mem_info(text: &str) -> (u64, u64) {
    let field = |name: &str| -> u64 {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| {
                rest.trim()
                    .trim_end_matches("kB")
                    .trim()
                    .parse::<u64>()
                    .ok()
            })
            .map_or(0, |kib| kib * 1024)
    };
    (field("MemTotal:"), field("MemAvailable:"))
}

/// The one-minute load of `/proc/loadavg`, in thousandths.
pub fn load1_milli(text: &str) -> u64 {
    let Some(first) = text.split_whitespace().next() else {
        return 0;
    };
    let (whole, fraction) = first.split_once('.').unwrap_or((first, "0"));
    let whole: u64 = whole.parse().unwrap_or(0);
    let fraction: String = fraction
        .chars()
        .chain(std::iter::repeat('0'))
        .take(3)
        .collect();
    whole * 1000 + fraction.parse::<u64>().unwrap_or(0)
}

/// Microseconds of uptime from `/proc/uptime`.
pub fn uptime_from(text: &str) -> u64 {
    let Some(first) = text.split_whitespace().next() else {
        return 0;
    };
    let (whole, fraction) = first.split_once('.').unwrap_or((first, "0"));
    let whole: u64 = whole.parse().unwrap_or(0);
    let fraction: String = fraction
        .chars()
        .chain(std::iter::repeat('0'))
        .take(6)
        .collect();
    whole * 1_000_000 + fraction.parse::<u64>().unwrap_or(0)
}

/// The processes `/proc` lists.
pub fn process_count() -> u64 {
    std::fs::read_dir("/proc").map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.bytes().all(|b| b.is_ascii_digit()))
            })
            .count() as u64
    })
}

/// Collects what `get_metrics` answers of the system: who asks adds what is supervised and the
/// hooks that ran.
pub fn collect(uptime_us: u64, oom: &OomRecord) -> MetricsResponse {
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_default();
    let (mem_total_bytes, mem_available_bytes) = mem_info(&read("/proc/meminfo"));
    let (oom_kills, recent_oom_kills) = oom.snapshot();
    MetricsResponse {
        uptime_us,
        process_count: process_count(),
        load1_milli: load1_milli(&read("/proc/loadavg")),
        mem_total_bytes,
        mem_available_bytes,
        memory_scope: MemoryMetricScope::GuestVisibleNotHostResident,
        oom_kills,
        recent_oom_kills,
        supervised: Vec::new(),
        hooks: None,
    }
}

/// What the guard did, for diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct GuardReport {
    /// Processes it ended.
    pub early_kills: u64,
    /// Times it raised the limit.
    pub rescues: u64,
    /// Whether the limit is raised now.
    pub rescued: bool,
    /// Whether it ends processes.
    pub early_kill: bool,
}

impl GuardReport {
    /// The guard's counts now.
    pub fn of(shared: &GuardShared) -> GuardReport {
        use std::sync::atomic::Ordering;
        GuardReport {
            early_kills: shared.early_kills.load(Ordering::Acquire),
            rescues: shared.rescues.load(Ordering::Acquire),
            rescued: shared.rescued.load(Ordering::Acquire),
            early_kill: shared.early_kill.load(Ordering::Acquire),
        }
    }
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
