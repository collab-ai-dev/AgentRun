//! The fenced delete: how the collector deletes doomed copies.
//!
//! A delete is fenced where it lands. It names one physical copy, so it can never remove another
//! copy of the same object. Before each batch of at most `delete_concurrency` deletes the
//! collector reads its tenure, and it sends no batch once its lease has less than a third of its
//! TTL left or once another holder's fence is higher. A delete of an absent key answers success.
//! Where the copy's recorded tag is known it is sent too; a mismatch answers "not deleted" and the
//! copy stays condemned for the next round.

use std::future::Future;
use std::time::{Duration, SystemTime};

use agentrun_error::BoxError;
use snafu::IntoError;
use tokio::task::JoinSet;

use crate::error::{OriginError, TenureSnafu};
use crate::key::CopyKey;
use crate::metrics::METRICS;
use crate::origin::{DeleteOutcome, Origin};

/// The default deletes in flight.
pub const DEFAULT_DELETE_CONCURRENCY: usize = 16;

/// An origin's tenure as the store answers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TenureState {
    /// Who holds it.
    pub holder: String,
    /// Its monotonic fence.
    pub fence: u64,
    /// Until when the holder's lease runs.
    pub lease_until: SystemTime,
}

/// Reads an origin's tenure from the store.
pub trait Tenure: Send + Sync {
    /// The tenure now.
    fn read(&self) -> impl Future<Output = Result<TenureState, BoxError>> + Send;
}

/// The tenure this collector holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tenancy {
    /// This collector's holder name.
    pub holder: String,
    /// The fence it claimed.
    pub fence: u64,
    /// The lease's TTL.
    pub ttl: Duration,
}

/// One doomed copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteCandidate {
    /// The copy.
    pub copy: CopyKey,
    /// Its recorded entity tag, where the origin supports a conditional delete.
    pub tag: Option<String>,
}

/// What happened to one copy.
#[derive(Debug)]
pub enum CopyDeletion {
    /// The delete landed.
    Deleted,
    /// The key held nothing: the copy is gone either way.
    Absent,
    /// The recorded tag did not match; the copy stays condemned.
    NotDeleted,
    /// The delete failed.
    Failed(OriginError),
    /// No batch was sent for it: the fence stopped the run.
    NotSent,
}

impl CopyDeletion {
    /// Whether the copy is gone.
    pub fn is_gone(&self) -> bool {
        matches!(self, CopyDeletion::Deleted | CopyDeletion::Absent)
    }
}

/// Why a run stopped before its last batch.
#[derive(Debug)]
pub enum Stop {
    /// The lease had less than a third of its TTL left.
    LeaseShort { left: Duration },
    /// Another holder, or a higher fence, holds the tenure.
    Superseded { holder: String, fence: u64 },
    /// The tenure could not be read.
    Unreadable(OriginError),
}

/// What a run did.
#[derive(Debug, Default)]
pub struct DeletionReport {
    /// Each candidate's outcome, in the order given.
    pub outcomes: Vec<(CopyKey, CopyDeletion)>,
    /// Why the run stopped early, if it did.
    pub stopped: Option<Stop>,
}

/// Deletes doomed copies in batches, each behind a fresh read of the tenure.
#[derive(Debug)]
pub struct FencedDelete<'a, T> {
    origin: &'a Origin,
    tenure: &'a T,
    ours: Tenancy,
    concurrency: usize,
}

impl<'a, T: Tenure> FencedDelete<'a, T> {
    /// A run against `origin` under `ours`, reading `tenure` before each batch of at most
    /// `concurrency` deletes.
    pub fn new(origin: &'a Origin, tenure: &'a T, ours: Tenancy, concurrency: usize) -> Self {
        FencedDelete {
            origin,
            tenure,
            ours,
            concurrency: concurrency.max(1),
        }
    }

    /// Whether a batch may be sent under `state` at `now`.
    pub fn check(&self, state: &TenureState, now: SystemTime) -> Result<(), Stop> {
        if state.holder != self.ours.holder || state.fence > self.ours.fence {
            return Err(Stop::Superseded {
                holder: state.holder.clone(),
                fence: state.fence,
            });
        }
        let left = state
            .lease_until
            .duration_since(now)
            .unwrap_or(Duration::ZERO);
        if left < self.ours.ttl / 3 {
            return Err(Stop::LeaseShort { left });
        }
        Ok(())
    }

    /// Deletes `candidates`, batch by batch.
    pub async fn run(&self, candidates: Vec<DeleteCandidate>) -> DeletionReport {
        let mut report = DeletionReport::default();
        let mut pending = candidates.into_iter();
        loop {
            let batch: Vec<DeleteCandidate> = pending.by_ref().take(self.concurrency).collect();
            if batch.is_empty() {
                return report;
            }
            let verdict = match self.tenure.read().await {
                Ok(state) => self.check(&state, SystemTime::now()),
                Err(error) => Err(Stop::Unreadable(TenureSnafu.into_error(error))),
            };
            if let Err(stop) = verdict {
                METRICS.delete_batches_stopped_total.inc();
                report.stopped = Some(stop);
                for candidate in batch.into_iter().chain(pending) {
                    report
                        .outcomes
                        .push((candidate.copy, CopyDeletion::NotSent));
                }
                return report;
            }
            let mut tasks = JoinSet::new();
            for (index, candidate) in batch.iter().enumerate() {
                let origin = self.origin.clone();
                let key = candidate.copy.key();
                let tag = candidate.tag.clone();
                tasks.spawn(async move { (index, origin.delete(&key, tag.as_deref()).await) });
            }
            let mut outcomes: Vec<Option<CopyDeletion>> = batch.iter().map(|_| None).collect();
            while let Some(joined) = tasks.join_next().await {
                let Ok((index, result)) = joined else {
                    continue;
                };
                let outcome = match result {
                    Ok(DeleteOutcome::Deleted) => {
                        METRICS.deleted_copies_total.inc();
                        CopyDeletion::Deleted
                    }
                    Ok(DeleteOutcome::Absent) => CopyDeletion::Absent,
                    Ok(DeleteOutcome::NotDeleted) => CopyDeletion::NotDeleted,
                    Err(error) => CopyDeletion::Failed(error),
                };
                if let Some(slot) = outcomes.get_mut(index) {
                    *slot = Some(outcome);
                }
            }
            for (candidate, outcome) in batch.into_iter().zip(outcomes) {
                // A task that ended without an answer (a panic) leaves its copy condemned.
                report
                    .outcomes
                    .push((candidate.copy, outcome.unwrap_or(CopyDeletion::NotSent)));
            }
        }
    }
}

#[cfg(test)]
#[path = "delete.test.rs"]
mod tests;
