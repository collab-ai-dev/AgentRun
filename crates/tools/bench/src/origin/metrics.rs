//! Which Prometheus families the bench reads from which of the consumer's processes, and how
//! each is reduced over the burst.

use std::collections::BTreeMap;

use crate::levels::metrics::{Scrape, family};

/// The process a family is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Process {
    /// The consumer's control process (`/metrics` under the control bearer).
    Control,
    /// The consumer's remote process (`remote.metrics_listen`).
    Remote,
}

/// How a family is reduced from the scrape before the burst and the one after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reduce {
    /// The growth of the sum of its series.
    Delta,
    /// The sum of its series after.
    After,
}

/// One column of the report.
#[derive(Debug)]
pub struct Column {
    pub column: &'static str,
    pub process: Process,
    pub family: &'static str,
    /// A label value every series counted must carry, `name=value`.
    pub only: Option<(&'static str, &'static str)>,
    pub reduce: Reduce,
}

const fn delta(column: &'static str, process: Process, family: &'static str) -> Column {
    Column {
        column,
        process,
        family,
        only: None,
        reduce: Reduce::Delta,
    }
}

/// Every column, in report order. `bytes_fetched`, `requests` and `joined` are the three the
/// report's headline names: bytes fetched from the origin, requests made of it, and reads that
/// joined a fetch already in flight.
pub const COLUMNS: &[Column] = &[
    delta(
        "bytes_fetched",
        Process::Remote,
        "agentrun_remote_fetched_bytes_total",
    ),
    delta(
        "requests",
        Process::Remote,
        "agentrun_remote_source_attempts_total",
    ),
    delta(
        "joined",
        Process::Remote,
        "agentrun_remote_single_flight_waits_total",
    ),
    delta("flights", Process::Remote, "agentrun_remote_flights_total"),
    delta(
        "faulted_bytes",
        Process::Remote,
        "agentrun_remote_read_faulted_bytes_total",
    ),
    delta(
        "local_reads",
        Process::Remote,
        "agentrun_remote_local_reads_total",
    ),
    delta(
        "cache_hit_chunks",
        Process::Remote,
        "agentrun_remote_cache_hit_chunks_total",
    ),
    delta(
        "cache_miss_chunks",
        Process::Remote,
        "agentrun_remote_cache_miss_chunks_total",
    ),
    delta(
        "source_retries",
        Process::Remote,
        "agentrun_remote_source_retries_total",
    ),
    delta(
        "source_failures",
        Process::Remote,
        "agentrun_remote_source_failures_total",
    ),
    delta("hedges", Process::Remote, "agentrun_remote_hedges_total"),
    delta(
        "readaheads",
        Process::Remote,
        "agentrun_remote_readaheads_total",
    ),
    delta(
        "ublk_reads",
        Process::Remote,
        "agentrun_remote_ublk_reads_total",
    ),
    delta(
        "startup_floor_holds",
        Process::Remote,
        "agentrun_remote_scheduler_startup_floor_holds_total",
    ),
    // The pager: what the remote process's fault loops served, and how.
    delta(
        "pager_faults",
        Process::Remote,
        "agentrun_pager_faults_total",
    ),
    delta(
        "pager_pages_served",
        Process::Remote,
        "agentrun_pager_pages_served_total",
    ),
    delta(
        "pager_zero_pages",
        Process::Remote,
        "agentrun_pager_zero_pages_total",
    ),
    delta(
        "pager_removed_ranges",
        Process::Remote,
        "agentrun_pager_removed_ranges_total",
    ),
    delta(
        "pager_deferred_installs",
        Process::Remote,
        "agentrun_pager_deferred_installs_total",
    ),
    delta(
        "pager_coalesced_faults",
        Process::Remote,
        "agentrun_pager_coalesced_faults_total",
    ),
    delta(
        "pager_playback_pages",
        Process::Remote,
        "agentrun_pager_playback_pages_total",
    ),
    delta(
        "pager_decoded_frames",
        Process::Remote,
        "agentrun_pager_decoded_frames_total",
    ),
    delta(
        "pager_kept_frame_reads",
        Process::Remote,
        "agentrun_pager_kept_frame_reads_total",
    ),
    // The stages of a restore's memory open in the remote process: its backings and devices.
    delta(
        "backing_opens",
        Process::Remote,
        "agentrun_remote_backing_opens_total",
    ),
    delta(
        "backing_open_room_us",
        Process::Remote,
        "agentrun_remote_backing_open_room_micros_total",
    ),
    delta(
        "backing_open_wait_us",
        Process::Remote,
        "agentrun_remote_backing_open_wait_micros_total",
    ),
    delta(
        "backing_open_work_us",
        Process::Remote,
        "agentrun_remote_backing_open_work_micros_total",
    ),
    delta(
        "backing_open_device_us",
        Process::Remote,
        "agentrun_remote_backing_open_device_micros_total",
    ),
    delta(
        "backing_open_answer_us",
        Process::Remote,
        "agentrun_remote_backing_open_answer_micros_total",
    ),
    delta(
        "device_founds",
        Process::Remote,
        "agentrun_remote_device_founds_total",
    ),
    delta(
        "device_found_us",
        Process::Remote,
        "agentrun_remote_device_found_micros_total",
    ),
    delta(
        "device_stock_hits",
        Process::Remote,
        "agentrun_remote_device_stock_hits_total",
    ),
    delta(
        "device_ahead_misses",
        Process::Remote,
        "agentrun_remote_device_ahead_misses_total",
    ),
    delta(
        "peer_dials",
        Process::Remote,
        "agentrun_remote_peer_dials_total",
    ),
    delta(
        "peer_serve_bytes",
        Process::Remote,
        "agentrun_remote_peer_serve_bytes",
    ),
    Column {
        column: "unanswered_seconds",
        process: Process::Remote,
        family: "agentrun_remote_unanswered_seconds",
        only: None,
        reduce: Reduce::After,
    },
    delta(
        "hydration_filled_bytes",
        Process::Control,
        "agentrun_hydration_filled_bytes_total",
    ),
    Column {
        column: "startup_checkpoints_ready",
        process: Process::Control,
        family: "agentrun_startup_fill_checkpoints",
        only: Some(("state", "ready")),
        reduce: Reduce::After,
    },
];

/// The sum of the series of `column` in `scrape`.
fn sum(scrape: &Scrape, column: &Column) -> Option<f64> {
    let mut seen = false;
    let mut total = 0.0;
    for (series, value) in scrape {
        if family(series) != column.family {
            continue;
        }
        if let Some((name, wanted)) = column.only
            && crate::levels::metrics::label(series, name) != Some(wanted)
        {
            continue;
        }
        seen = true;
        total += value;
    }
    seen.then_some(total)
}

/// Each column reduced over the two scrapes of each process; a family the build does not
/// publish is left out.
pub fn reduce(control: (&Scrape, &Scrape), remote: (&Scrape, &Scrape)) -> BTreeMap<String, f64> {
    let mut reduced = BTreeMap::new();
    for column in COLUMNS {
        let (before, after) = match column.process {
            Process::Control => control,
            Process::Remote => remote,
        };
        let value = match column.reduce {
            Reduce::Delta => sum(after, column).map(|end| end - sum(before, column).unwrap_or(0.0)),
            Reduce::After => sum(after, column),
        };
        if let Some(value) = value {
            reduced.insert(column.column.to_owned(), value);
        }
    }
    reduced
}

/// The ready startup checkpoints a control scrape counts.
pub fn ready_checkpoints(scrape: &Scrape) -> f64 {
    COLUMNS
        .iter()
        .find(|column| column.column == "startup_checkpoints_ready")
        .and_then(|column| sum(scrape, column))
        .unwrap_or(0.0)
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
