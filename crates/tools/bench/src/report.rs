//! The report of a run: everything a figure needs to count as evidence.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::authority::Authority;
use crate::host::{Host, Pressure, SeenProcess};
use crate::population::Population;
use crate::stats::Summary;

/// The version of the report's layout.
pub(crate) const REPORT_VERSION: u32 = 1;

/// One run's report: the commit and binaries, the host and its state at the start and the end,
/// the configuration, each result, each failure with its log, and the authority.
#[derive(Debug, Serialize)]
pub(crate) struct BenchReport {
    pub(crate) report_version: u32,
    pub(crate) authority: Authority,
    /// Every reason that kept the authority from a higher one.
    pub(crate) authority_reasons: Vec<&'static str>,
    /// The commit the run is at.
    pub(crate) commit: Option<String>,
    pub(crate) build: Build,
    pub(crate) host: Host,
    pub(crate) pressure: PressureReport,
    pub(crate) other_runs: OtherRuns,
    pub(crate) configuration: Configuration,
    pub(crate) started_at: String,
    pub(crate) ended_at: String,
    pub(crate) wall_seconds: f64,
    pub(crate) results: Vec<CaseResult>,
    pub(crate) failures: Vec<Failure>,
}

/// The binary that ran.
#[derive(Debug, Serialize)]
pub(crate) struct Build {
    pub(crate) version: &'static str,
    /// `debug` or `release`.
    pub(crate) profile: &'static str,
    /// The commit the binary was built at, where the build recorded it.
    pub(crate) commit: Option<&'static str>,
    /// The SHA-256 of the binary, where it could be read.
    pub(crate) binary_sha256: Option<String>,
    /// The global allocator of the binary.
    pub(crate) allocator: &'static str,
}

/// The host's pressure stall at the start and the end, and the share of the run's wall time
/// some tasks stalled.
#[derive(Debug, Serialize)]
pub(crate) struct PressureReport {
    pub(crate) start: Option<Pressure>,
    pub(crate) end: Option<Pressure>,
    pub(crate) cpu_some_stall_ratio: Option<f64>,
    pub(crate) io_some_stall_ratio: Option<f64>,
}

/// The processes of other runs (VMMs, nodes, benches) seen at the start and the end.
#[derive(Debug, Serialize)]
pub(crate) struct OtherRuns {
    /// Whether the host's process table could be read.
    pub(crate) checked: bool,
    pub(crate) start: Vec<SeenProcess>,
    pub(crate) end: Vec<SeenProcess>,
}

/// How the run was configured.
#[derive(Debug, Serialize)]
pub(crate) struct Configuration {
    pub(crate) argv: Vec<String>,
    pub(crate) cases: Vec<&'static str>,
    pub(crate) population: Population,
    pub(crate) sizes: Vec<usize>,
    pub(crate) exclusive_host: bool,
    pub(crate) require_authoritative: bool,
}

/// One case's result.
#[derive(Debug, Serialize)]
pub(crate) struct CaseResult {
    pub(crate) case: &'static str,
    pub(crate) id: &'static str,
    /// A flow check decides nothing, whatever the authority.
    pub(crate) flow_check: bool,
    pub(crate) concurrency: u32,
    /// The key a baseline of this host and level is filed under.
    pub(crate) host_key: String,
    pub(crate) facts: BTreeMap<&'static str, String>,
    pub(crate) cells: Vec<CellResult>,
}

/// One cell's result.
#[derive(Debug, Serialize)]
pub(crate) struct CellResult {
    pub(crate) label: String,
    pub(crate) operation: &'static str,
    pub(crate) bytes: usize,
    pub(crate) iterations_per_sample: u32,
    /// Nanoseconds per operation over the cell's samples.
    pub(crate) nanos_per_op: Summary,
    /// MiB per second at the median sample.
    pub(crate) mib_per_sec_p50: f64,
    /// Compressed bytes over input bytes, for a codec.
    pub(crate) ratio: Option<f64>,
}

/// A failure, with its log.
#[derive(Debug, Serialize)]
pub(crate) struct Failure {
    pub(crate) case: &'static str,
    pub(crate) cell: Option<String>,
    pub(crate) message: String,
    pub(crate) log: String,
}
