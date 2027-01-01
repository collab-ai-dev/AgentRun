//! The node's own pass over the encodes of memory that it owes.
//!
//! A held capture of a running handoff owes its encode from its stop on. The publication that
//! sends it encodes it, and so does a restore of it here; the pass settles what neither came
//! for, after a stop, after a failure and at the node's start, so that no row waits for a caller
//! that never comes. One encode runs at a time: it compresses on one core.
//!
//! An encode fails only as a disk or a store does. It is tried again after [`RETRY_FIRST`], twice
//! as long after each failure; after [`RETRIES`] of them it waits for a caller, who tries at once.
//! The counts are of this process: a start tries anew.

use std::time::Duration;

use agentrun_identity::ArtifactId;
use agentrun_node_store::MemoryEncodeRow;
use agentrun_publication::ENCODE_METRICS;
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::{Core, Engine};
use crate::entry::encode::record_of_row;
use crate::error::{Result, StoreSnafu};

/// The wait after an encode's first failure.
pub(crate) const RETRY_FIRST: Duration = Duration::from_secs(1);
/// How often a failed encode is tried again with nobody asking.
pub(crate) const RETRIES: u32 = 6;
/// When a row is looked at again that another call keeps from its end.
const BUSY_AGAIN: Duration = Duration::from_secs(1);
/// The longest the loop sleeps: what it was not told of waits no longer.
pub(crate) const OWED_ENCODES_TICK: Duration = Duration::from_secs(30);

/// An encode that failed.
#[derive(Clone, Copy, Debug)]
struct Failed {
    /// How often in a row.
    times: u32,
    /// When it is tried again; none once it waits for a caller.
    due_ms: Option<i64>,
}

impl Failed {
    /// One failure more than `before`, at `now_ms`.
    fn after(before: Option<Failed>, now_ms: i64) -> Failed {
        let times = before.map_or(0, |failed| failed.times).saturating_add(1);
        let wait = || millis(RETRY_FIRST).saturating_mul(1 << (times - 1));
        Failed {
            times,
            due_ms: (times <= RETRIES).then(|| now_ms.saturating_add(wait())),
        }
    }
}

/// The encodes that failed, by their artifact.
#[derive(Debug, Default)]
pub(crate) struct Tries(ahash::AHashMap<ArtifactId, Failed>);

/// What one pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OwedEncodes {
    /// Encodes whose row is gone: every place names their chain.
    pub settled: usize,
    /// Encodes that failed.
    pub failed: usize,
    /// Rows that stay.
    pub pending: usize,
    /// Those of them that wait for a caller.
    pub given_up: usize,
    /// How long the oldest of them has been owed.
    pub oldest: Duration,
    /// When the next row is due, from now; none where only a caller or a new row is waited for.
    pub next: Option<Duration>,
}

impl<D: Driver + 'static> Engine<D> {
    /// Settles the encodes that the node owes and that are due, one after the other, until `stop`,
    /// and states what is left in the gauges.
    pub(crate) fn settle_owed_encodes(&self, stop: &dyn Fn() -> bool) -> OwedEncodes {
        let core = &self.core;
        let again = OwedEncodes {
            next: Some(BUSY_AGAIN),
            ..OwedEncodes::default()
        };
        // A row a previous process left names a sandbox that the recovery still judges.
        if core.check_alive().is_err() || core.gate.in_inventory() {
            return again;
        }
        let rows = match owed(core) {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "the owed memory encodes do not read");
                return again;
            }
        };
        let mut report = OwedEncodes::default();
        let mut tries = core.encode_tries.lock();
        (tries.0).retain(|artifact, _| rows.iter().any(|row| row.artifact_id == *artifact));
        for row in &rows {
            let artifact = row.artifact_id;
            let record = record_of_row(row);
            let waits = matches!(&record, Ok(record) if record.waits_for_caller());
            let before = tries.0.get(&artifact).copied();
            let mut next_ms = before.and_then(|failed| failed.due_ms);
            let mut given_up = waits || before.is_some_and(|failed| failed.due_ms.is_none());
            if !given_up && next_ms.is_none_or(|next_ms| next_ms <= core.now_ms()) && !stop() {
                match self.settle_row(artifact) {
                    Ok(true) => {
                        tries.0.remove(&artifact);
                        report.settled += 1;
                        continue;
                    }
                    Ok(false) => {
                        tries.0.remove(&artifact);
                        next_ms = Some(core.now_ms().saturating_add(millis(BUSY_AGAIN)));
                    }
                    Err(error) => {
                        let failed = Failed::after(before, core.now_ms());
                        tries.0.insert(artifact, failed);
                        next_ms = failed.due_ms;
                        given_up = next_ms.is_none();
                        report.failed += 1;
                        tracing::warn!(%artifact, %error, times = failed.times, given_up, "the memory of a held capture was not encoded");
                    }
                }
            }
            report.pending += 1;
            report.given_up += usize::from(given_up);
            if let Some(next_ms) = next_ms {
                let wait = between(core.now_ms(), next_ms);
                report.next = Some(report.next.map_or(wait, |next| next.min(wait)));
            }
            if let Ok(record) = record {
                let owed_for = between(record.owed_at_ms, core.now_ms());
                report.oldest = report.oldest.max(owed_for);
            }
        }
        drop(tries);
        let gauge = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
        ENCODE_METRICS.pending.set(gauge(report.pending));
        ENCODE_METRICS.given_up.set(gauge(report.given_up));
        let oldest = i64::try_from(report.oldest.as_secs()).unwrap_or(i64::MAX);
        ENCODE_METRICS.oldest_pending_seconds.set(oldest);
        report
    }

    /// Settles the encode of `artifact`. Whether its row is gone: it stays where its stop still
    /// runs, and where another call has its sandbox.
    fn settle_row(&self, artifact: ArtifactId) -> Result<bool> {
        let node = self.core.store.node();
        // The stop owes the encode before it records the capture.
        let recorded = node.read(|view| view.artifact(&artifact));
        if recorded.context(StoreSnafu)?.is_none() {
            return Ok(false);
        }
        let encoded = self.chain_over_rounds(artifact);
        let row = node.read(|view| view.memory_encode(&artifact));
        let stays = row.context(StoreSnafu)?.is_some();
        match encoded {
            Err(error) if stays => Err(error),
            // Whatever the encode answered where it does not: the row went with its pause.
            _ => Ok(!stays),
        }
    }
}

/// From `from_ms` to `to_ms`; nothing where that is over.
fn between(from_ms: i64, to_ms: i64) -> Duration {
    Duration::from_millis(u64::try_from(to_ms.saturating_sub(from_ms)).unwrap_or(0))
}

fn millis(wait: Duration) -> i64 {
    i64::try_from(wait.as_millis()).unwrap_or(i64::MAX)
}

fn owed<D: Driver + 'static>(core: &Core<D>) -> Result<Vec<MemoryEncodeRow>> {
    core.store
        .node()
        .read(|view| view.memory_encodes())
        .context(StoreSnafu)
}

#[cfg(test)]
#[path = "owed_encodes.test.rs"]
pub(crate) mod tests;
