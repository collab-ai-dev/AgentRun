//! What a guest's load answers, as `agentrun-bench-guest disk` writes it.

use agentrun_bench::levels::error::{NodeSnafu, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

/// What the guest does with its disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Load {
    /// Synced random writes of 4 KiB, one after the other.
    Commit,
    /// Direct random reads and writes of 4 KiB, 16 at a time, seven reads for three writes.
    Mixed,
}

impl Load {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Load::Commit => "commit",
            Load::Mixed => "mixed",
        }
    }
}

/// A load's answer.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub(crate) struct Loaded {
    pub(crate) requests: u64,
    pub(crate) per_second: f64,
    pub(crate) p50_us: f64,
    pub(crate) p99_us: f64,
    pub(crate) p999_us: f64,
    pub(crate) longest_us: f64,
    pub(crate) longest_at_ms: f64,
    /// The flushes that the guest's kernel sent to its disks.
    pub(crate) flushes: u64,
    /// How the guest's kernel sees the caches of its disks.
    pub(crate) write_caches: Vec<String>,
}

/// Reads the one line of `text`.
pub(crate) fn loaded(text: &str) -> Result<Loaded> {
    serde_json::from_str(text.trim()).map_err(|error| {
        NodeSnafu {
            what: "the answer of a guest's load",
            reason: format!("{error}: {text}"),
        }
        .build()
    })
}
