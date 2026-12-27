//! What the store holds: the state of a row, the sandbox record, the operation record, and the
//! rows of every other table.
//!
//! A record's body holds every field it has: no default stands in for a missing field, and a
//! body of another shape fails to decode. Only a field the encoder leaves out where it is empty
//! reads back empty.

mod node_rows;
mod operation;
mod sandbox;
mod section;
mod shard_rows;
mod state;
pub(crate) mod text;

pub use node_rows::{
    ArchiveClass, ArchiveRow, ArtifactRow, ClaimTable, CondemnationRow, CustodyCheckpointRow,
    CustodyRow, EncodeOwner, FailureReportRow, KeptCopyRow, MemoryEncodeRow, MountAttachmentRow,
    MountPinRow, MountSessionRow, NodeIdentityRow, PublicationIntentRow, ReplicaRow, RootfsCutRow,
    RootfsHeadRow, RootfsObjectRow, StoredClaim, TemplateRow,
};
pub use operation::{
    OperationDraft, OperationEntry, OperationKind, OperationPhase, OperationRecord, QuiesceRecord,
};
pub use sandbox::{
    EndOwed, ExpiryAction, LifecycleRecord, RowDraft, SandboxEntry, SandboxRecord, SandboxRole,
    ServedFrom, SnapshotRecord, StartKind, StartRecord,
};
pub use section::{SecretSection, Section};
pub use shard_rows::{
    CancelEnd, CancelRecord, NativeAdmission, NativeMarks, NetworkResource, NetworkState,
    RestoreAttempt, RestoreRefusal,
};
pub use state::{ChargeClass, NodeState};
