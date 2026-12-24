//! Anchors for the unit tests.

use agentrun_identity::Uuid;
use agentrun_internal_api::models::{
    ActiveAnchor, ArchivedAnchor, DeletedAnchor, DeletedReason, NodeInstanceKey, PendingRestore,
    ResumeMode, SandboxAnchor, SandboxRestoreSpec, active_anchor, archived_anchor, deleted_anchor,
};

pub(crate) fn uuid(n: u128) -> Uuid {
    Uuid::from_bytes(u128::to_be_bytes(n))
}

pub(crate) fn node(name: &str, n: u128) -> NodeInstanceKey {
    NodeInstanceKey {
        node_id: name.to_owned(),
        instance_uid: uuid(n),
    }
}

pub(crate) fn active(
    owner: &NodeInstanceKey,
    tenancy: u64,
    attempt: Option<Uuid>,
) -> SandboxAnchor {
    SandboxAnchor::ActiveAnchor(ActiveAnchor {
        state: active_anchor::State::Active,
        sandbox_id: String::new(),
        tenant_id: String::new(),
        tenancy: tenancy.to_string(),
        owner: owner.clone(),
        restore_spec: SandboxRestoreSpec::default(),
        pending: attempt.map(|operation_id| PendingRestore {
            artifact_id: "art".to_owned(),
            manifest_digest: String::new(),
            source: node("source", 9),
            resume_mode: ResumeMode::MemoryRestore,
            operation_id,
            lease_until: 900,
            assigned_at: 0,
            resume_wanted: None,
        }),
        replica: None,
        expires_at: 0,
        updated_at: 0,
    })
}

pub(crate) fn archived(tenancy: u64, reverted: Option<&NodeInstanceKey>) -> SandboxAnchor {
    SandboxAnchor::ArchivedAnchor(ArchivedAnchor {
        state: archived_anchor::State::Archived,
        sandbox_id: String::new(),
        tenant_id: String::new(),
        tenancy: tenancy.to_string(),
        artifact_id: "art".to_owned(),
        manifest_digest: String::new(),
        source: node("source", 9),
        reverted_owner: reverted.cloned(),
        resume_wanted: None,
        resume_mode: ResumeMode::MemoryRestore,
        restore_spec: SandboxRestoreSpec::default(),
        expires_at: 0,
        updated_at: 0,
    })
}

pub(crate) fn deleted(tenancy: u64, operation_id: Option<Uuid>) -> SandboxAnchor {
    SandboxAnchor::DeletedAnchor(DeletedAnchor {
        state: deleted_anchor::State::Deleted,
        sandbox_id: String::new(),
        tenant_id: String::new(),
        tenancy: tenancy.to_string(),
        reason: DeletedReason::Killed,
        operation_id,
        source: None,
        restore_spec: None,
        expires_at: 0,
        updated_at: 0,
    })
}
