//! The numbers the node's revisions count from.
//!
//! An incarnation outlives its control process, and a scheduler keeps what a revision told it
//! across the process's restart: a claim or a charge that ends at a revision, a refusal that
//! holds until one. So a process counts from a number no earlier process of the node used: the
//! clock's milliseconds since the start of 2026 in the high bits, or the number the node database
//! keeps where the clock went back. The database holds a number far ahead of those used, written
//! at the start and again long before it is reached, never for a change.

use agentrun_node_store::{NodeStore, WriterUse};
use snafu::ResultExt;

use crate::error::{Result, StoreSnafu};

/// The metadata key of the number no revision reached yet.
const REVISION_FLOOR: &str = "revision_floor";

/// 2026-01-01T00:00:00Z, in Unix milliseconds.
const COUNTED_FROM_MS: u64 = 1_767_225_600_000;

/// The bits below a millisecond: a million revisions fit each.
const BITS_PER_MS: u32 = 20;

/// How far ahead of the revision in use the kept number is written.
const KEPT_AHEAD: u64 = 1 << 34;

/// The number kept for the next process.
#[derive(Debug)]
pub(crate) struct RevisionFloor {
    kept: parking_lot::Mutex<u64>,
}

impl RevisionFloor {
    /// The first revision of this process, with the number the next one starts from written
    /// before any is used.
    pub(crate) fn open(store: &NodeStore, now_ms: i64) -> Result<(u64, Self)> {
        let kept = store
            .node()
            .read(|view| view.metadata(REVISION_FLOOR))
            .context(StoreSnafu)?
            .and_then(|text| text.parse::<u64>().ok())
            .unwrap_or(0);
        let clock = u64::try_from(now_ms)
            .unwrap_or(0)
            .saturating_sub(COUNTED_FROM_MS)
            << BITS_PER_MS;
        let first = clock.max(kept).max(1);
        let floor = RevisionFloor {
            kept: parking_lot::Mutex::new(kept),
        };
        floor.write(store, first.saturating_add(KEPT_AHEAD))?;
        Ok((first, floor))
    }

    fn write(&self, store: &NodeStore, floor: u64) -> Result<()> {
        store
            .node()
            .write(WriterUse::Metadata, |txn| {
                txn.put_metadata(REVISION_FLOOR, &floor.to_string())
            })
            .context(StoreSnafu)?;
        *self.kept.lock() = floor;
        Ok(())
    }

    /// Writes the number ahead again once the revision in use is half way to it.
    pub(crate) fn keep_ahead(&self, store: &NodeStore, revision: u64) -> Result<()> {
        let kept = *self.kept.lock();
        if revision.saturating_add(KEPT_AHEAD / 2) < kept {
            return Ok(());
        }
        self.write(store, revision.saturating_add(KEPT_AHEAD))
    }
}

#[cfg(test)]
#[path = "revisions.test.rs"]
mod tests;
