//! The shard's tables beside the sandboxes and the operations.

use agentrun_identity::{OperationId, SandboxId, SemanticDigest, Tenancy};

use crate::body::ShardBody;
use crate::record::text::text_enum;

/// A restore the node refuses: every restore of the sandbox at or below `tenancy`, until
/// `keep_until_ms` (the latest lease the node admitted).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreRefusal {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The highest tenancy refused.
    pub tenancy: Tenancy,
    /// Until when, Unix milliseconds.
    pub keep_until_ms: i64,
}

/// An archived restore the node took on, from before its checkpoint is resolved until its row is
/// written, and after that only where it failed. One stands for each sandbox: the newest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreAttempt {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The tenancy the attempt restores at.
    pub tenancy: Tenancy,
    /// The semantic digest of its request.
    pub digest: SemanticDigest,
    /// Until when the record stands, Unix milliseconds.
    pub keep_until_ms: i64,
    /// How it failed, as the engine writes it; none while it is under way.
    pub failure: Option<String>,
}

text_enum! {
    /// How a create a restart ended answers a query of its operation.
    CancelEnd {
        /// No VM of the attempt was ever recorded: `failed`, `cancelled`.
        Cancelled => "cancelled",
        /// A VM of the attempt was recorded, or the row stayed quarantined: `ambiguous`.
        Ambiguous => "ambiguous",
    }
}

/// A create attempt the node refuses: a cancel recorded before its lock, or the end of a create
/// a restart ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelRecord {
    /// The attempt's sandbox.
    pub sandbox_id: SandboxId,
    /// The create's placement operation, where the cancel names it.
    pub placement_operation_id: Option<OperationId>,
    /// Until when the refusal stands, Unix milliseconds.
    pub keep_until_ms: i64,
    /// The end of a create a restart ended.
    pub ended: Option<CancelEnd>,
}

text_enum! {
    /// The state of a native network slot in the journal.
    NetworkState {
        /// Journaled before the network's side effects.
        Prepared => "prepared",
        /// Recorded with the start's last write.
        Active => "active",
        /// Being released.
        Releasing => "releasing",
    }
}

/// A native network journal entry: each slot's state and generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkResource {
    /// The sandbox that holds the slot.
    pub sandbox_id: SandboxId,
    /// The state.
    pub state: NetworkState,
    /// The slot generation.
    pub generation: u64,
    /// The network's own record of the slot.
    pub body: ShardBody,
}

/// A run's native network admission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeAdmission {
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The admission generation.
    pub generation: u64,
    /// The admission mark.
    pub mark: u64,
    /// The admission's phase, as the network names it.
    pub phase: String,
    /// The network's own record of the admission.
    pub body: ShardBody,
}

/// The node's mark epoch (shard 0 only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeMarks {
    /// The mark epoch.
    pub epoch: u64,
    /// The boot the epoch belongs to.
    pub boot_id: String,
    /// The high-water mark.
    pub high_water: u64,
    /// The marks retiring.
    pub retiring: Vec<u64>,
}
