//! Example rows: what the shard dictionary is trained on, and what the unit tests write.
//!
//! The rows are drawn by a fixed pseudo-random sequence, so the same rows come out of every run
//! and the dictionary they train is reproducible.

use std::collections::BTreeMap;

use agentrun_domain::{BootShape, MemResize, MemResizeMode, Size};
use agentrun_error::Disposition;
use agentrun_identity::{
    ArtifactId, BackendId, ExecutionGeneration, ExecutionId, NodeTag, OperationId, SandboxId,
    SemanticDigest, Tenancy, TenantId, Uuid,
};
use serde_json::json;

use crate::record::{
    EndOwed, ExpiryAction, LifecycleRecord, NodeState, OperationDraft, OperationKind,
    OperationPhase, OperationRecord, QuiesceRecord, RowDraft, SandboxRecord, SecretSection,
    Section, ServedFrom, SnapshotRecord, StartKind, StartRecord,
};

/// The rows the dictionary is trained on.
pub(crate) const EXAMPLE_ROWS: usize = 1_536;
/// The operations the dictionary is trained on.
pub(crate) const EXAMPLE_OPERATIONS: usize = 512;
/// The dictionary's size bound.
pub(crate) const DICTIONARY_BYTES: usize = 16 << 10;

/// A small deterministic generator (SplitMix64).
#[derive(Clone, Debug)]
pub(crate) struct Draw(u64);

impl Draw {
    pub(crate) fn new(seed: u64) -> Self {
        Draw(seed)
    }

    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub(crate) fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound.max(1)
    }

    pub(crate) fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }

    pub(crate) fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    pub(crate) fn uuid(&mut self) -> Uuid {
        let high = u128::from(self.next()) << 64;
        let value = high | u128::from(self.next());
        // A UUIDv7 layout: version 7 and the RFC variant.
        let value = (value & !(0xf << 76)) | (0x7 << 76);
        let value = (value & !(0x3 << 62)) | (0x2 << 62);
        Uuid::from_bytes(value.to_be_bytes())
    }
}

const STATES: &[NodeState] = &[
    NodeState::Running,
    NodeState::Running,
    NodeState::Running,
    NodeState::Paused,
    NodeState::Paused,
    NodeState::Warm,
    NodeState::Creating,
    NodeState::Restoring,
    NodeState::Pausing,
    NodeState::Resuming,
    NodeState::Ended,
    NodeState::Ended,
    NodeState::Quarantined,
];

const TEMPLATES: &[&str] = &[
    "base",
    "python-3.12",
    "node-22",
    "code-interpreter-v2",
    "desktop",
    "browser-use",
    "go-1.23",
];

const LABEL_KEYS: &[&str] = &["team", "env", "app", "owner", "purpose", "region", "job"];
const LABEL_VALUES: &[&str] = &[
    "research", "prod", "staging", "agent", "eval", "batch", "us-east", "ci", "notebook",
];
const MEMORY_FORMS: &[&str] = &["full", "layered", "paged"];
const END_REASONS: &[&str] = &["killed", "expired", "vmm_exited", "oom_killed", "archived"];
const CPU_TEMPLATES: &[&str] = &["none", "T2", "T2S", "C3"];

/// A tenant of the examples.
pub(crate) fn tenant(draw: &mut Draw) -> TenantId {
    TenantId::from_value(draw.below(36u64.pow(8))).unwrap()
}

/// The node tag of the examples.
pub(crate) fn tag() -> NodeTag {
    NodeTag::from_value(424_242).unwrap()
}

/// A sandbox ID of the examples.
pub(crate) fn sandbox(draw: &mut Draw) -> SandboxId {
    SandboxId::from_uuid(tenant(draw), draw.uuid(), tag())
}

/// An artifact of the examples.
pub(crate) fn artifact(draw: &mut Draw, tenant: TenantId) -> ArtifactId {
    ArtifactId::archive(
        SandboxId::from_uuid(tenant, draw.uuid(), tag()),
        draw.below(4),
        OperationId::from_uuid(draw.uuid()),
    )
}

fn digest(draw: &mut Draw) -> SemanticDigest {
    let mut bytes = [0u8; 32];
    for chunk in bytes.chunks_mut(8) {
        chunk.copy_from_slice(&draw.next().to_be_bytes());
    }
    SemanticDigest::from_bytes(bytes)
}

fn section(value: serde_json::Value) -> Option<Section> {
    Section::new(value)
}

/// A sandbox record of the examples.
pub(crate) fn record(draw: &mut Draw, tenant: TenantId, state: NodeState) -> SandboxRecord {
    let vcpus = *draw.pick(&[1u32, 2, 2, 4, 8]);
    let mem_mib = *draw.pick(&[512u64, 1024, 2048, 2048, 4096, 8192]);
    let size = Size::new(vcpus, mem_mib).unwrap();
    let resizable = draw.chance(20);
    let mem_resize = if resizable {
        MemResize::new(MemResizeMode::Grow, mem_mib * 2).ok()
    } else {
        None
    };
    let boot_shape = BootShape::new(
        if resizable { 8 } else { vcpus },
        mem_mib,
        resizable,
        mem_resize.map(|_| mem_mib * 2),
        false,
    )
    .unwrap();
    let template = *draw.pick(TEMPLATES);
    let restored = draw.chance(40);
    let mut labels = BTreeMap::new();
    for _ in 0..draw.below(4) {
        labels.insert(
            (*draw.pick(LABEL_KEYS)).to_owned(),
            (*draw.pick(LABEL_VALUES)).to_owned(),
        );
    }
    let mut metadata = BTreeMap::new();
    if draw.chance(30) {
        metadata.insert("session".to_owned(), format!("s-{}", draw.below(1_000_000)));
    }
    let paused = matches!(state, NodeState::Paused | NodeState::Archiving);
    let ended = state.is_ended();
    let has_snapshot = paused || restored || draw.chance(15);
    let snapshot = has_snapshot.then(|| SnapshotRecord {
        artifact_id: artifact(draw, tenant),
        directory: format!("/var/lib/agentrun/data0/checkpoints/{:016x}", draw.next()),
        memory_form: (*draw.pick(MEMORY_FORMS)).to_owned(),
        disk_chain: section(json!({
            "base": format!("sha256:{:064x}", u128::from(draw.next())),
            "deltas": draw.below(6),
        })),
        memory_chain: if draw.chance(50) {
            section(json!({
                "document": format!("sha256:{:064x}", u128::from(draw.next())),
                "objects": [{"digest": format!("sha256:{:064x}", u128::from(draw.next())), "size": draw.below(1 << 30)}],
            }))
        } else {
            None
        },
    });
    let ttl = *draw.pick(&[Some(300u64), Some(3_600), Some(86_400), None]);
    let now_ms = 1_790_000_000_000i64 + i64::try_from(draw.below(10_000_000)).unwrap_or(0);
    SandboxRecord {
        tenant_id: tenant,
        labels,
        metadata,
        created_at_ms: now_ms,
        tenancy: Tenancy(draw.below(3)),
        execution_id: (!paused || draw.chance(50)).then(|| ExecutionId::from_uuid(draw.uuid())),
        execution_generation: ExecutionGeneration(1 + draw.below(5)),
        boot_shape,
        size,
        start: StartRecord {
            kind: if restored {
                StartKind::Restore
            } else {
                StartKind::Boot
            },
            template_version: Some(format!("{template}@{}", 1 + draw.below(30))),
            checkpoint: if restored {
                Some(artifact(draw, tenant))
            } else {
                None
            },
            source_policy: if restored {
                section(json!({"fetch": *draw.pick(&["local", "peer", "origin"])}))
            } else {
                None
            },
        },
        memory_base: (restored && draw.chance(80)).then(|| artifact(draw, tenant)),
        lifecycle: LifecycleRecord {
            ttl_secs: ttl,
            on_expiry: if draw.chance(30) {
                ExpiryAction::Pause
            } else {
                ExpiryAction::Kill
            },
            expiry_pause_kind: draw.chance(20).then(|| "local".to_owned()),
            auto_resume: draw.chance(70),
            idle_timeout_secs: draw.chance(25).then(|| 300 + draw.below(3_000)),
        },
        deadline_ms: if paused {
            i64::MAX
        } else {
            now_ms + i64::try_from(ttl.unwrap_or(86_400) * 1_000).unwrap_or(0)
        },
        archive_target: draw.chance(30).then(|| "s3://agentrun-archive/cell-a".to_owned()),
        archive_after_secs: draw.chance(30).then(|| 600 + draw.below(3_600)),
        replica_period_secs: draw.chance(10).then_some(60),
        diagnostics: None,
        network: section(json!({
            "policy_digest": format!("sha256:{:064x}", u128::from(draw.next())),
            "slot": draw.below(4_096),
            "slot_generation": 1 + draw.below(9),
            "admission_mark": draw.below(1 << 20),
        })),
        mounts: if draw.chance(25) {
            section(json!([{"name": "data", "path": "/mnt/data", "provider": "s3", "session": format!("m-{}", draw.below(1 << 24))}]))
        } else {
            None
        },
        toolkits: draw.chance(15).then(|| json!([{"name": "python-tools", "version": 3}])).and_then(section),
        exports: None,
        snapshot,
        warm: if state == NodeState::Warm {
            section(json!({"key": format!("{template}:{vcpus}x{mem_mib}"), "ready_at": now_ms, "frozen": draw.chance(50)}))
        } else {
            None
        },
        hooks: draw.chance(20).then(|| json!({"before_checkpoint": "/hooks/pre.sh"})).and_then(section),
        application: draw.chance(30).then(|| json!({"argv": ["python3", "-m", "server"], "port": 8080})).and_then(section),
        environment: section(json!({"epoch": draw.below(4), "revision": draw.below(20), "acknowledged": draw.below(20)})),
        backend_id: (!ended && !paused).then(|| {
            BackendId::parse(&format!("fc-{:016x}-{}", draw.next(), 1 + draw.below(10_000)))
                .ok()
        }).flatten(),
        end_reason: ended.then(|| (*draw.pick(END_REASONS)).to_owned()),
        ended_here: ended.then(|| draw.chance(70)),
        commit_may_land: ended && draw.chance(5),
        end_owed: (ended && draw.chance(10)).then(|| EndOwed {
            operation: draw.chance(70).then(|| OperationId::from_uuid(draw.uuid())),
            due_ms: now_ms + 60_000,
        }),
        served_from: Some(if restored {
            ServedFrom::Snapshot
        } else if draw.chance(40) {
            ServedFrom::Warm
        } else {
            ServedFrom::Template
        }),
        timing: section(json!({
            "preflight_us": draw.below(2_000), "creating_commit_us": draw.below(900),
            "vm_start_us": draw.below(90_000), "agent_ready_us": draw.below(200_000),
            "running_commit_us": draw.below(900), "total_us": draw.below(400_000),
        })),
        template_identity: section(json!({"backend": "firecracker", "root": format!("sha256:{:064x}", u128::from(draw.next()))})),
        agent_wire: 3 + u32::try_from(draw.below(2)).unwrap_or(0),
        create_digest: draw.chance(60).then(|| digest(draw)),
        memory: section(json!({"source": if restored {"checkpoint"} else {"boot"}, "reserved_mib": mem_mib})),
        boot: (!restored).then(|| json!({"kernel": "vmlinux-6.6", "rootfs": "overlay_upper"})).and_then(section),
        remote_memory: draw.chance(10).then(|| json!({"backend": "pager", "device": draw.below(64)})).and_then(section),
        rootfs: section(json!({"mode": *draw.pick(&["local", "remote"]), "chain": format!("ch-{:x}", draw.next())})),
        rootfs_attachment: section(json!({"device": "vda", "read_only": false})),
        fs_attachments: None,
        scratch: draw.chance(20).then(|| json!({"size_mib": 1024 * (1 + draw.below(8))})).and_then(section),
        live_fs: None,
        envd: draw.chance(50).then(|| json!({"port": 49_983, "credential": format!("{:032x}", u128::from(draw.next()))})).and_then(section).map(SecretSection::from),
        placement_phase: None,
        before_checkpoint: draw.chance(10),
        after_restore: draw.chance(10),
        after_restore_owed: false,
        cpu_template: (*draw.pick(CPU_TEMPLATES)).to_owned(),
        tools_image: Some(format!("tools-{}", 1 + draw.below(5))),
        vcpus_max: resizable.then_some(8),
        mem_resize,
        class: None,
        limits: None,
        role: None,
    }
}

/// A row draft of the examples.
pub(crate) fn row(draw: &mut Draw) -> RowDraft {
    let sandbox_id = sandbox(draw);
    let state = *draw.pick(STATES);
    let record = record(draw, sandbox_id.tenant(), state);
    RowDraft {
        sandbox_id,
        placement_operation_id: draw.chance(60).then(|| OperationId::from_uuid(draw.uuid())),
        take_operation_id: (state == NodeState::Running && draw.chance(20))
            .then(|| OperationId::from_uuid(draw.uuid())),
        state,
        updated_at_ms: 1_790_000_000_000 + i64::try_from(draw.below(10_000_000)).unwrap_or(0),
        record,
    }
}

/// An operation record of the examples.
pub(crate) fn operation(draw: &mut Draw, sandbox_id: SandboxId) -> OperationDraft {
    let kind = *draw.pick(OperationKind::ALL);
    let phase = *draw.pick(OperationPhase::ALL);
    let finished = matches!(phase, OperationPhase::Applied | OperationPhase::Failed);
    OperationDraft {
        operation_id: OperationId::from_uuid(draw.uuid()),
        request_operation_id: (kind == OperationKind::Restore)
            .then(|| OperationId::from_uuid(draw.uuid())),
        completed_at_ms: finished
            .then(|| 1_790_000_000_000 + i64::try_from(draw.below(10_000_000)).unwrap_or(0)),
        record: OperationRecord {
            sandbox_id,
            kind,
            request: section(json!({"keep_memory": draw.chance(50), "reason": "client"})),
            digest: Some(digest(draw)),
            phase,
            disposition: finished.then(|| {
                *draw.pick(&[Disposition::Applied, Disposition::NotApplied, Disposition::Gone])
            }),
            result: (phase == OperationPhase::Applied)
                .then(|| json!({"state": "paused_local_ready", "checkpoint": format!("{:x}", draw.next())}))
                .and_then(section),
            error: (phase == OperationPhase::Failed)
                .then(|| json!({"code": "vmm_failed", "message": "the VMM refused the snapshot"}))
                .and_then(section),
            quiesce: matches!(kind, OperationKind::Pause | OperationKind::ForkSource)
                .then(|| QuiesceRecord {
                    frozen: draw.chance(80),
                }),
            encoding: matches!(kind, OperationKind::Pause)
                .then(|| json!({"memory": "zfile_lz4", "disk": "overlaybd"}))
                .and_then(section),
        },
    }
}

/// The encoded JSON of every example body, in order: what the dictionary trains on.
pub(crate) fn sample_bodies() -> Vec<Vec<u8>> {
    let mut draw = Draw::new(0x6167_656e_7472_756e);
    let mut samples = Vec::with_capacity(EXAMPLE_ROWS + EXAMPLE_OPERATIONS);
    for _ in 0..EXAMPLE_ROWS {
        let row = row(&mut draw);
        samples.push(serde_json::to_vec(&row.record).unwrap_or_default());
    }
    for _ in 0..EXAMPLE_OPERATIONS {
        let sandbox_id = sandbox(&mut draw);
        let op = operation(&mut draw, sandbox_id);
        samples.push(serde_json::to_vec(&op.record).unwrap_or_default());
    }
    samples
}

/// A row draft of a fixed sandbox, for the tests.
pub(crate) fn row_of(draw: &mut Draw, sandbox_id: SandboxId, state: NodeState) -> RowDraft {
    RowDraft {
        sandbox_id,
        placement_operation_id: None,
        take_operation_id: None,
        state,
        updated_at_ms: 1_790_000_000_000,
        record: record(draw, sandbox_id.tenant(), state),
    }
}
