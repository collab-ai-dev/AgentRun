//! Steps between their two commits.
//!
//! What a paused row stands on commits in the node database first, then the step takes its
//! shard's writer for the row. Between the two commits the step is sealing: it names its sandbox
//! and the checkpoint its row will name, so a reconcile passes over its records and the release
//! of unclaimed checkpoints counts its checkpoint as named. A step registers before its node
//! database commit and drops the guard after its shard commit.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_identity::{ArtifactId, SandboxId};
use ahash::AHashMap;
use parking_lot::Mutex;

/// A step between its two commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealingStep {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The checkpoint the row will name.
    pub artifact_id: ArtifactId,
    /// The checkpoint's directory.
    pub directory: String,
}

/// The steps sealing now.
#[derive(Debug, Default)]
pub(crate) struct SealingSet {
    steps: Mutex<AHashMap<u64, SealingStep>>,
    next: AtomicU64,
}

impl SealingSet {
    pub(crate) fn begin(self: &Arc<Self>, step: SealingStep) -> SealGuard {
        let token = self.next.fetch_add(1, Ordering::Relaxed);
        self.steps.lock().insert(token, step);
        SealGuard {
            set: Arc::clone(self),
            token,
        }
    }

    /// Every step sealing now.
    pub(crate) fn snapshot(&self) -> Vec<SealingStep> {
        self.steps.lock().values().cloned().collect()
    }
}

/// A registered sealing step. Dropping it ends the registration.
#[derive(Debug)]
pub struct SealGuard {
    set: Arc<SealingSet>,
    token: u64,
}

impl Drop for SealGuard {
    fn drop(&mut self) {
        self.set.steps.lock().remove(&self.token);
    }
}
