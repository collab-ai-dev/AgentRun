//! What the integration tests share: a store in a temporary directory, and records to write.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use agentrun_domain::{BootShape, Size};
use agentrun_identity::{
    ArtifactId, ExecutionGeneration, ExecutionId, InstanceId, NodeTag, OperationId, SandboxId,
    SemanticDigest, Tenancy, TenantId, Uuid,
};
use agentrun_node_store::{
    ExpiryAction, LifecycleRecord, NodeState, NodeStore, OperationDraft, OperationKind,
    OperationPhase, OperationRecord, PreparedOperation, PreparedRow, RowCountBook, RowDraft,
    SandboxEntry, SandboxRecord, Section, SnapshotRecord, StartKind, StartRecord, StoreConfig,
    StoreIdentity, WriterUse,
};

/// The identity of a test host.
pub fn identity(boot: &str) -> StoreIdentity {
    StoreIdentity {
        instance: InstanceId::from_uuid(Uuid::now_v7()),
        boot_id: boot.to_owned(),
    }
}

/// A configuration of `shards` shards in `dir`.
pub fn config(dir: &Path, shards: usize) -> StoreConfig {
    let mut config = StoreConfig::new(dir);
    config.live_shards = shards;
    config
}

/// Opens a store.
pub fn open(dir: &Path, shards: usize, identity: &StoreIdentity) -> NodeStore {
    NodeStore::open(
        config(dir, shards),
        identity.clone(),
        Box::new(RowCountBook::default()),
    )
    .unwrap()
}

/// A tenant.
pub fn tenant() -> TenantId {
    TenantId::from_value(1_234_567).unwrap()
}

/// A new sandbox ID.
pub fn sandbox() -> SandboxId {
    SandboxId::from_uuid(tenant(), Uuid::now_v7(), NodeTag::from_value(99).unwrap())
}

/// A new operation ID.
pub fn operation_id() -> OperationId {
    OperationId::from_uuid(Uuid::now_v7())
}

/// A checkpoint artifact of a sandbox.
pub fn checkpoint(sandbox: SandboxId) -> ArtifactId {
    ArtifactId::archive(sandbox, 0, operation_id())
}

/// A digest of a request text.
pub fn digest(text: &str) -> SemanticDigest {
    SemanticDigest::of_bytes(text.as_bytes())
}

/// A sandbox record of a 2 vCPU, 2 GiB boot.
pub fn record() -> SandboxRecord {
    SandboxRecord {
        tenant_id: tenant(),
        labels: BTreeMap::from([("team".to_owned(), "research".to_owned())]),
        metadata: BTreeMap::new(),
        created_at_ms: 1,
        memory_base: None,
        tenancy: Tenancy(0),
        execution_id: Some(ExecutionId::from_uuid(Uuid::now_v7())),
        execution_generation: ExecutionGeneration(1),
        boot_shape: BootShape::new(2, 2048, false, None, false).unwrap(),
        size: Size::new(2, 2048).unwrap(),
        start: StartRecord {
            kind: StartKind::Boot,
            template_version: Some("base@1".to_owned()),
            checkpoint: None,
        },
        lifecycle: LifecycleRecord {
            ttl_secs: Some(3_600),
            on_expiry: ExpiryAction::Kill,
            expiry_pause_kind: None,
            auto_resume: true,
            idle_timeout_secs: None,
        },
        deadline_ms: 1_900_000_000_000,
        archive_target: None,
        archive_after_secs: None,
        replica_period_secs: None,
        diagnostics: None,
        early_kill: None,
        idle_reclaim: None,
        network: Section::new(serde_json::json!({"slot": 7, "slot_generation": 1})),
        mounts: None,
        toolkits: None,
        exports: None,
        snapshot: None,
        warm: None,
        hooks: None,
        application: None,
        environment: None,
        runs_again: false,
        backend_id: None,
        display: false,
        end_reason: None,
        ended_here: None,
        commit_may_land: false,
        end_owed: None,
        served_from: None,
        timing: None,
        template_identity: None,
        agent_wire: 3,
        create_digest: Some(digest("create")),
        memory: None,
        boot: None,
        remote_memory: None,
        rootfs: None,
        rootfs_attachment: None,
        fs_attachments: None,
        scratch: None,
        live_fs: None,
        envd: None,
        placement_phase: None,
        before_checkpoint: false,
        after_restore: false,
        after_restore_owed: false,
        cpu_template: "none".to_owned(),
        tools_image: None,
        vcpus_max: None,
        mem_resize: None,
        class: None,
        limits: None,
        role: None,
        disk_versions: None,
    }
}

/// A row draft.
pub fn draft(sandbox: SandboxId, state: NodeState, record: SandboxRecord) -> RowDraft {
    RowDraft {
        sandbox_id: sandbox,
        placement_operation_id: None,
        take_operation_id: None,
        state,
        updated_at_ms: 1_800_000_000_000,
        record,
    }
}

/// The snapshot a pause seals.
pub fn snapshot(artifact: ArtifactId) -> SnapshotRecord {
    SnapshotRecord {
        artifact_id: artifact,
        directory: format!("/data/checkpoints/{artifact}"),
        memory_form: "full".to_owned(),
        disk_chain: None,
        memory_chain: None,
        keeps_scratch: false,
    }
}

/// An operation draft in flight.
pub fn operation(
    id: OperationId,
    sandbox: SandboxId,
    kind: OperationKind,
    digest: Option<SemanticDigest>,
) -> OperationDraft {
    OperationDraft {
        operation_id: id,
        request_operation_id: None,
        completed_at_ms: None,
        record: OperationRecord {
            sandbox_id: sandbox,
            kind,
            request: Section::new(serde_json::json!({"kind": kind.as_str()})),
            digest,
            phase: OperationPhase::Prepared,
            disposition: None,
            result: None,
            error: None,
            quiesce: None,
            encoding: None,
        },
    }
}

/// Writes a row in one step.
pub fn put(store: &NodeStore, draft: RowDraft) -> Arc<SandboxEntry> {
    let prepared = PreparedRow::new(draft.clone()).unwrap();
    store
        .shard_for(&draft.sandbox_id)
        .write(WriterUse::Step, |txn| txn.put_row(prepared))
        .unwrap()
}

/// Prepares an operation.
pub fn prepared(draft: OperationDraft) -> PreparedOperation {
    PreparedOperation::new(draft).unwrap()
}
