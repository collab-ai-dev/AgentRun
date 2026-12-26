//! The mobility workload: handoffs, replicas and host loss against the production store's
//! transactions, under one seed.
//!
//! Each sandbox of a run lives a drawn life on three node incarnations: replica rounds whose
//! commits arrive late, twice or out of order; a handoff whose commit races the source's abandon,
//! a lost answer or the migrator's abort; the advance of a committed handoff through targets
//! that fail and are reverted, the source's own attempt last, or the exhaustion of its attempts;
//! a release followed by a delayed commit; and, at the end, the loss of a host, first silent and
//! then retired by an operator. Every step is one transaction of the route that would have run
//! it, on the run's clock.
//!
//! What every step checks:
//!
//! - **One decision.** A handoff's attempt is decided once: a commit that applied makes every
//!   abandon answer `committed` and refuses the migration's failure; an abandon that applied
//!   makes every later copy of the commit answer that it did not apply. The source runs again
//!   only where the decision was not a commit, and a target owns the sandbox only where it was.
//! - **One owner.** The anchor names one owner at one tenancy, the tenancy only rises, and a
//!   confirm of an attempt that was reverted (a late restore) is refused.
//! - **Replicas by round.** The anchor holds the newest committed round; an older round answers
//!   `stale`; after the owner's release a delayed commit names no replica of the ended run.
//! - **Positive evidence.** A replica restores only once its owner's incarnation is withdrawn:
//!   a restore of a silent owner's replica is refused, and one after its retirement applies.

use agentrun_cp_store::backend::Access;
use agentrun_cp_store::logic::{Limits, anchors, archives, handoffs, nodes, operations};
use agentrun_identity::{ArtifactId, NodeTag, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models::{
    AnchorCommand, ArchiveAbandonOutcome, ArchiveCommitOutcome, HandoffAssignRequest,
    HandoffConfirmRequest, MigrationFailureRequest, NodeInstanceKey, NodeRecord,
    OperationCreateRequest, ReplicaCommitOutcome, SandboxAnchor, StoreArchiveAbandon,
    StoreHandoffCommit, StoreReplicaCommit, StoreReplicaRelease, TenantPolicy,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::error::{Result, SimError};
use crate::rng::SimRng;
use crate::store::SimStore;
use crate::time::SimClock;
use crate::workload::Servers;
use agentrun_scheduling::UnixMs;

/// The tenant of every sandbox of a run.
pub(crate) const TENANT: &str = "tenant01";

/// The clock a run starts at.
pub(crate) const START_MS: u64 = 1_800_000_000_000;

/// The name the command line gives the mobility workload.
pub const MOBILITY_WORKLOAD: &str = "mobility-workload";

/// The sandboxes a run of the command line lives where it names none.
pub const MOBILITY_SANDBOXES: usize = 32;

/// What a run did, and every invariant it found broken.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct MobilityReport {
    /// The seed.
    pub seed: u64,
    /// Handoffs whose commit applied.
    pub committed: u64,
    /// Handoffs settled by an abandon or an abort.
    pub abandoned: u64,
    /// Attempts reverted after a commit.
    pub reverted: u64,
    /// Handoffs confirmed on a target.
    pub confirmed: u64,
    /// Handoffs whose attempts were spent.
    pub exhausted: u64,
    /// Replica commits that applied.
    pub replicas: u64,
    /// Replica commits answered `stale`.
    pub stale: u64,
    /// Replica restores refused while the owner was only silent.
    pub silent_refusals: u64,
    /// Replica restores that applied after a retirement.
    pub recoveries: u64,
    /// The invariants found broken.
    pub violations: Vec<String>,
}

impl MobilityReport {
    /// Whether every invariant held.
    pub fn passed(&self) -> bool {
        self.violations.is_empty()
    }
}

impl std::fmt::Display for MobilityReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "{MOBILITY_WORKLOAD} seed {}: {}",
            self.seed,
            if self.passed() { "passed" } else { "FAILED" }
        )?;
        writeln!(
            f,
            "  handoffs: {} committed, {} abandoned, {} reverted, {} confirmed, {} exhausted",
            self.committed, self.abandoned, self.reverted, self.confirmed, self.exhausted
        )?;
        writeln!(
            f,
            "  replicas: {} committed, {} stale; host loss: {} refused while silent, {} recovered",
            self.replicas, self.stale, self.silent_refusals, self.recoveries
        )?;
        for violation in &self.violations {
            writeln!(f, "  violation: {violation}")?;
        }
        Ok(())
    }
}

pub(crate) fn decode<T: DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|error| SimError::Config {
        reason: format!("a mobility fixture does not decode: {error}"),
        location: snafu::location!(),
    })
}

pub(crate) fn hash(seed: &str) -> String {
    let mut out = String::with_capacity(64);
    let mut state: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in seed.bytes() {
        state ^= u64::from(byte);
        state = state.wrapping_mul(0x0100_0000_01b3);
    }
    for i in 0..4u64 {
        let mut x = state ^ i.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        x ^= x >> 33;
        x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
        x ^= x >> 33;
        out.push_str(&format!("{x:016x}"));
    }
    out
}

pub(crate) fn digest(seed: &str) -> String {
    format!("sha256:{}", hash(seed))
}

/// The copy of the origin object `name`: one ID a name, so that two runs of one seed bind the same.
pub(crate) fn copy_of(name: &str) -> String {
    let hash = hash(name);
    format!("{}7{}8{}", &hash[..12], &hash[12..15], &hash[15..30])
}

/// The new copy of `name` as a transition names it.
pub(crate) fn new_copy(name: &str) -> Value {
    json!({"name": name, "copy": copy_of(name), "new": true})
}

/// The location of a new copy of the root `name` on `origin`.
pub(crate) fn root_location(origin: &str, name: &str) -> String {
    format!("origin://{origin}/roots/{name}.{}", copy_of(name))
}

pub(crate) fn key_json(key: &NodeInstanceKey) -> Value {
    json!({"node_id": key.node_id, "instance_uid": key.instance_uid.to_string()})
}

pub(crate) fn instance(n: u128) -> Uuid {
    Uuid::from_bytes(u128::to_be_bytes(
        0x0190_0000_0000_7000_8000_0000_0000_0000 + n,
    ))
}

pub(crate) fn uuid(n: u128) -> Uuid {
    Uuid::from_bytes(u128::to_be_bytes(
        0x0190_0000_0000_7000_8000_0000_00f0_0000 + n,
    ))
}

pub(crate) fn node_record(key: &NodeInstanceKey, tag: &str) -> Value {
    json!({
        "instance": key_json(key),
        "node_tag": tag,
        "control_address": format!("https://{}.cell:7001", key.node_id),
        "data_plane_address": format!("https://{}.cell:7002", key.node_id),
        "fact_address": null,
        "admitted": true,
        "beat_interval_secs": 5,
        "updated_at": 0,
        "catalog": {"revision": 1, "descriptors": ["cpu_millis"]},
        "capabilities": [],
        "allocatable": {"cpu_millis": 8000},
        "network": {
            "egress_connect_v4": true, "egress_connect_v6": false, "nat64": false,
            "native_guest_families": ["ipv4"], "dns": true, "mtu": 1500,
            "probe_generation": 1, "observed_at": 0, "valid_until": 0
        },
        "cpu": {
            "vendor": "test", "family": "6", "model": "1",
            "current_template": "t1", "qualified_templates": ["t1"]
        },
        "restore_format": null,
        "remote_memory": [],
        "rootfs": []
    })
}

pub(crate) fn restore_spec() -> Value {
    json!({
        "template_ref": "tenant01/base",
        "backend": "firecracker",
        "cpu_template": "t1",
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "class": "best_effort",
        "limits": {"disk": null, "egress": null},
        "labels": {},
        "effective_lifecycle": {"ttl_secs": null},
        "effective_network": {
            "egress_mode": "native",
            "policy_digest": digest("policy"),
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []},
            "binding_revision": 1
        },
        "created_at": 1
    })
}

pub(crate) fn artifact(artifact_id: &str, pause: Uuid, seed: &str) -> Result<Value> {
    let manifest = json!({
        "version": 1,
        "artifact_id": artifact_id,
        "kind": "snapshot",
        "tenant_id": TENANT,
        "parent": null,
        "blobs": [{
            "name": "state",
            "digest": hash(seed),
            "size": 4096,
            "media_type": "application/octet-stream"
        }]
    });
    let model: agentrun_internal_api::models::ArtifactManifest = decode(manifest.clone())?;
    let manifest_digest =
        agentrun_cp_store::logic::artifacts::manifest_digest(&model).map_err(|error| {
            SimError::Config {
                reason: format!("a manifest digest: {error}"),
                location: snafu::location!(),
            }
        })?;
    Ok(json!({
        "artifact_id": artifact_id,
        "pause_operation_id": pause.to_string(),
        "manifest": manifest,
        "manifest_digest": manifest_digest,
        "compatibility_fingerprint": "fp",
        "cpu_template": "t1",
        "restore_format": {"family": "firecracker", "revision": 1},
        "agent_wire": "1.0",
        "memory_base": null,
        "boot_fingerprint": digest("boot"),
        "vcpus": 1,
        "mem_mib": 512,
        "disk_mib": 1024,
        "durable_locations": [root_location("o1", &digest(&format!("root-{seed}")))],
        "memory_chain": null,
        "rootfs_chain": null,
        "copies": [new_copy(&digest(seed))],
        "object_digests": [digest(seed)],
        "object_count": 1
    }))
}

/// What each side of a handoff sends to decide it.
struct HandoffRequests {
    migration: Uuid,
    commit: StoreHandoffCommit,
    abandon: StoreArchiveAbandon,
    fail: MigrationFailureRequest,
}

/// One run of the mobility workload.
struct Run {
    store: SimStore,
    clock: SimClock,
    rng: SimRng,
    nodes: Vec<NodeInstanceKey>,
    tags: Vec<String>,
    report: MobilityReport,
    next: u128,
}

impl Run {
    fn now(&self) -> i64 {
        self.clock.now_i64()
    }

    fn advance(&self, ms: u64) {
        self.clock.advance_to(UnixMs(self.clock.now().0 + ms));
    }

    fn fresh(&mut self) -> Uuid {
        self.next += 1;
        uuid(self.next)
    }

    /// The ID of a new sandbox of node `source`.
    fn born(&mut self, source: usize) -> Result<String> {
        let refused = |reason: String| SimError::Config {
            reason,
            location: snafu::location!(),
        };
        let tag = NodeTag::parse(&self.tags[source]).map_err(|e| refused(e.to_string()))?;
        let tenant = TenantId::parse(TENANT).map_err(|e| refused(e.to_string()))?;
        Ok(SandboxId::from_uuid(tenant, self.fresh(), tag).to_string())
    }

    fn violate(&mut self, what: String) {
        self.report.violations.push(what);
    }

    fn anchor(&self, sandbox: &str) -> Option<SandboxAnchor> {
        self.store.anchor_direct(sandbox)
    }

    fn put(&self, sandbox: &str, command: Value) -> Result<std::result::Result<(), String>> {
        let command: AnchorCommand = decode(command)?;
        Ok(self
            .store
            .direct(Access::Write, &|tx| anchors::put(tx, sandbox, &command))
            .map(|_| ())
            .map_err(|error| error.to_string()))
    }

    fn commit_body(
        &self,
        sandbox: &str,
        tenancy: u64,
        pause: Uuid,
        attempt: Uuid,
    ) -> Result<Value> {
        let sid = SandboxId::parse(sandbox).map_err(|error| SimError::Config {
            reason: error.to_string(),
            location: snafu::location!(),
        })?;
        let artifact_id = ArtifactId::archive(sid, tenancy, OperationId::from_uuid(pause));
        Ok(json!({
            "sandbox_id": sandbox,
            "operation_id": null,
            "tenancy": tenancy.to_string(),
            "archive_attempt_id": attempt.to_string(),
            "commit_not_after": self.now() + 3_600_000,
            "artifact": artifact(&artifact_id.to_string(), pause, &format!("{sandbox}-{tenancy}-{pause}"))?,
            "resume_mode": "memory_restore",
            "restore_spec": restore_spec(),
            "expires_at": self.now() + 86_400_000
        }))
    }

    /// Commits replica rounds `1..=rounds` of the run at `owner`, `tenancy`: delivered in a drawn
    /// order, each perhaps twice. The anchor ends at the newest round.
    fn replica_rounds(
        &mut self,
        sandbox: &str,
        owner: &NodeInstanceKey,
        tenancy: u64,
        rounds: u64,
    ) -> Result<()> {
        let mut order: Vec<u64> = (1..=rounds).collect();
        for i in (1..order.len()).rev() {
            let j = usize::try_from(self.rng.below(i as u64 + 1)).unwrap_or(0);
            order.swap(i, j);
        }
        if self.rng.chance(500_000)
            && let Some(first) = order.first().copied()
        {
            order.push(first);
        }
        let sid = SandboxId::parse(sandbox).map_err(|error| SimError::Config {
            reason: error.to_string(),
            location: snafu::location!(),
        })?;
        let mut newest = 0;
        for round in order {
            let operation = OperationId::replica_round(sid, tenancy, round);
            let artifact_id = ArtifactId::archive(sid, tenancy, operation);
            let body: StoreReplicaCommit = decode(json!({
                "caller": key_json(owner),
                "commit": {
                    "sandbox_id": sandbox,
                    "tenancy": tenancy.to_string(),
                    "round": round,
                    "network_policy_content": null,
                    "artifact": artifact(&artifact_id.to_string(), operation.uuid(), &format!("{sandbox}-r{round}"))?,
                    "resume_mode": "memory_restore",
                    "restore_spec": restore_spec(),
                    "expires_at": self.now() + 86_400_000
                }
            }))?;
            let answered = self
                .store
                .direct(Access::Write, &|tx| archives::replica_commit(tx, &body));
            match answered {
                Ok(ReplicaCommitOutcome::Committed) => {
                    self.report.replicas += 1;
                    newest = newest.max(round);
                }
                Ok(ReplicaCommitOutcome::Stale) => {
                    self.report.stale += 1;
                    if round > newest {
                        self.violate(format!(
                            "{sandbox}: round {round} answered stale above the newest {newest}"
                        ));
                    }
                }
                Ok(other) => self.violate(format!(
                    "{sandbox}: round {round} of the owner answered {other:?}"
                )),
                Err(error) => self.violate(format!("{sandbox}: round {round}: {error}")),
            }
            self.advance(30_000);
        }
        match self.anchor(sandbox) {
            Some(SandboxAnchor::ActiveAnchor(a)) => {
                let held = a.replica.map_or(0, |r| r.round);
                if held != newest {
                    self.violate(format!(
                        "{sandbox}: the anchor holds round {held}, not the newest {newest}"
                    ));
                }
            }
            other => self.violate(format!(
                "{sandbox}: replica rounds left the anchor {other:?}"
            )),
        }
        Ok(())
    }

    /// Opens a migration of `sandbox` from `source` to `target`, and answers what each side sends
    /// to decide it.
    fn handoff_requests(
        &mut self,
        sandbox: &str,
        source: usize,
        target: usize,
        tenancy: u64,
    ) -> Result<HandoffRequests> {
        let migration = self.fresh();
        let create: OperationCreateRequest = decode(json!({
            "operation_id": migration.to_string(),
            "tenant_id": TENANT,
            "idempotency_key": format!("mig-{migration}"),
            "request_digest": digest(&migration.to_string()),
            "sandbox_id": sandbox,
            "kind": "migrate",
            "requested_completion": "migration_settled",
            "coordinator_plan": {
                "source_node": key_json(&self.nodes[source]),
                "target_node": key_json(&self.nodes[target]),
                "fork_source_request": null,
                "accepted_at": self.now()
            },
            "artifact_stage": null,
            "children": [],
            "deadline": self.now() + 600_000
        }))?;
        self.store
            .direct(Access::Write, &|tx| {
                operations::create(tx, &create, Limits::default().max_open_operations)
            })
            .map_err(|error| SimError::Config {
                reason: format!("a migration: {error}"),
                location: snafu::location!(),
            })?;
        let pause = self.fresh();
        let attempt = self.fresh();
        let mut commit = self.commit_body(sandbox, tenancy, pause, attempt)?;
        // The source holds the checkpoint for its target: no origin has any of it.
        commit["artifact"]["durable_locations"] = json!([]);
        commit["artifact"]["object_digests"] = json!([]);
        commit["artifact"]["copies"] = json!([]);
        let restore_operation = self.fresh();
        let body: StoreHandoffCommit = decode(json!({
            "caller": key_json(&self.nodes[source]),
            "request": {
                "commit": commit,
                "handoff": {
                    "migration_id": migration.to_string(),
                    "target": key_json(&self.nodes[target]),
                    "restore_operation_id": restore_operation.to_string(),
                    "mode": {"kind": "running", "stop_timeout_secs": 120},
                    "restore_lease_secs": 120,
                    "retry_attempts": 3,
                    "retry_window_secs": 600,
                    "restore_plan": {
                        "operation_digest": digest("plan"),
                        "remote_memory": [],
                        "rootfs": [],
                        "network_authority": {"mandatory_epoch": 0},
                        "archive_target": "object_storage"
                    }
                },
                "peers": {"root": digest("root"), "holders": [key_json(&self.nodes[source])]},
                "source_ms": 40
            }
        }))?;
        let abandon: StoreArchiveAbandon = decode(json!({
            "caller": key_json(&self.nodes[source]),
            "abandon": {
                "sandbox_id": sandbox,
                "artifact_id": body.request.commit.artifact.artifact_id,
                "tenancy": tenancy.to_string(),
                "archive_attempt_id": attempt.to_string(),
                "commit_not_after": body.request.commit.commit_not_after
            }
        }))?;
        Ok(HandoffRequests {
            migration,
            commit: body,
            abandon,
            fail: MigrationFailureRequest {
                caller: None,
                reason: agentrun_internal_api::models::MigrationReason::Aborted,
                outcome: None,
                message: "aborted".to_owned(),
            },
        })
    }

    /// A handoff of `sandbox` from `source` at `tenancy`, its commit racing an abandon, a lost
    /// answer or an abort. Answers the decision: `Some(target)` where the commit applied.
    fn handoff(
        &mut self,
        sandbox: &str,
        source: usize,
        tenancy: u64,
    ) -> Result<Option<(usize, Uuid)>> {
        let target = (source + 1 + usize::try_from(self.rng.below(2)).unwrap_or(0)) % 3;
        let HandoffRequests {
            migration,
            commit: body,
            abandon,
            fail,
            ..
        } = self.handoff_requests(sandbox, source, target, tenancy)?;
        let commit_once = |run: &Self| {
            run.store
                .direct(Access::Write, &|tx| archives::handoff(tx, &body))
                .map(|answer| answer.outcome)
        };
        let abandon_once = |run: &Self| {
            run.store
                .direct(Access::Write, &|tx| archives::abandon(tx, &abandon))
        };
        // The race, drawn: 0 commit (answer lost, sent again), then an abandon; 1 abandon first,
        // then a late copy of the commit; 2 the migrator aborts, then the commit.
        let race = self.rng.below(3);
        let mut decided_commit = None;
        let mut decided_abandon = false;
        match race {
            0 => {
                let first = commit_once(self);
                let again = commit_once(self);
                let abandoned = abandon_once(self);
                for answer in [&first, &again] {
                    if !matches!(answer, Ok(ArchiveCommitOutcome::Committed)) {
                        self.violate(format!("{sandbox}: a handoff commit answered {answer:?}"));
                    }
                }
                if !matches!(abandoned, Ok(ArchiveAbandonOutcome::Committed)) {
                    self.violate(format!(
                        "{sandbox}: an abandon after the commit answered {abandoned:?}"
                    ));
                }
                decided_commit = Some(true);
            }
            1 => {
                let abandoned = abandon_once(self);
                let late = commit_once(self);
                match abandoned {
                    Ok(ArchiveAbandonOutcome::Abandoned) => {
                        decided_abandon = true;
                        if matches!(late, Ok(ArchiveCommitOutcome::Committed)) {
                            self.violate(format!(
                                "{sandbox}: a commit applied after its attempt was abandoned"
                            ));
                        }
                    }
                    other => self.violate(format!("{sandbox}: a first abandon answered {other:?}")),
                }
            }
            _ => {
                let failed = self.store.direct(Access::Write, &|tx| {
                    operations::fail_migration(tx, &migration, &fail)
                });
                let late = commit_once(self);
                if failed.is_err() {
                    self.violate(format!("{sandbox}: an abort before the commit was refused"));
                }
                if matches!(late, Ok(ArchiveCommitOutcome::Committed)) {
                    self.violate(format!(
                        "{sandbox}: a commit applied to an aborted migration"
                    ));
                }
                decided_abandon = true;
            }
        }
        // One decision: the migration's failure is refused once the commit applied.
        if decided_commit == Some(true) {
            let refused = self.store.direct(Access::Write, &|tx| {
                operations::fail_migration(tx, &migration, &fail)
            });
            if refused.is_ok() {
                self.violate(format!("{sandbox}: a committed migration took a failure"));
            }
            self.report.committed += 1;
            Ok(Some((target, migration)))
        } else {
            if decided_abandon {
                self.report.abandoned += 1;
            }
            // The source runs on: the anchor still names it, or none at tenancy 0.
            if let Some(SandboxAnchor::ActiveAnchor(a)) = self.anchor(sandbox)
                && a.owner != self.nodes[source]
            {
                self.violate(format!(
                    "{sandbox}: an undecided handoff moved the owner to {}",
                    a.owner.node_id
                ));
            }
            Ok(None)
        }
    }

    /// The advance of a committed handoff: targets fail and are reverted (a late confirm of a
    /// reverted attempt must be refused), the source's own attempt is the last; spent attempts
    /// leave the checkpoint archived. Answers the owner, where one runs.
    fn advance_handoff(
        &mut self,
        sandbox: &str,
        source: usize,
        target: usize,
    ) -> Result<Option<(usize, u64)>> {
        let mut current = target;
        let mut reverted: Vec<(NodeInstanceKey, String, Uuid)> = Vec::new();
        let mut last_tenancy = 0u64;
        for attempt_no in 0..4u64 {
            let recovery = self
                .store
                .direct(Access::Read, &|tx| handoffs::get(tx, sandbox));
            let Ok(recovery) = recovery else {
                break;
            };
            let SandboxAnchor::ActiveAnchor(active) = &recovery.anchor else {
                // Reverted: assign the next, the source's own last.
                let tenancy: u64 = match &recovery.anchor {
                    SandboxAnchor::ArchivedAnchor(a) => a.tenancy.parse().unwrap_or(0),
                    _ => 0,
                };
                let last = recovery.attempts.len() + 1 >= 3;
                current = if last {
                    source
                } else {
                    (0..3)
                        .find(|n| *n != source && *n != current)
                        .unwrap_or(source)
                };
                let operation = self.fresh();
                let assign: HandoffAssignRequest = decode(json!({
                    "expect_tenancy": tenancy.to_string(),
                    "target": key_json(&self.nodes[current]),
                    "operation_id": operation.to_string(),
                    "lease_until": self.now() + 120_000
                }))?;
                let assigned = self
                    .store
                    .direct(Access::Write, &|tx| handoffs::assign(tx, sandbox, &assign));
                if assigned.is_err() {
                    let exhausted = self
                        .store
                        .direct(Access::Write, &|tx| handoffs::exhaust(tx, sandbox));
                    if exhausted.is_err() {
                        self.violate(format!("{sandbox}: spent attempts did not exhaust"));
                    }
                    self.report.exhausted += 1;
                    return Ok(None);
                }
                continue;
            };
            let tenancy: u64 = active.tenancy.parse().unwrap_or(0);
            if tenancy <= last_tenancy && attempt_no > 0 {
                self.violate(format!(
                    "{sandbox}: the tenancy did not rise past {last_tenancy}"
                ));
            }
            last_tenancy = tenancy;
            let Some(pending) = &active.pending else {
                break;
            };
            let operation = pending.operation_id;
            // A target fails with a drawn chance, the source's own attempt never.
            let fails = current != source && self.rng.chance(450_000);
            if fails {
                let revert = json!({
                    "command": "revert",
                    "owner": key_json(&active.owner),
                    "tenancy": active.tenancy,
                    "operation_id": operation.to_string()
                });
                if let Err(error) = self.put(sandbox, revert)? {
                    self.violate(format!("{sandbox}: a revert was refused: {error}"));
                }
                self.report.reverted += 1;
                reverted.push((active.owner.clone(), active.tenancy.clone(), operation));
                continue;
            }
            let confirm: HandoffConfirmRequest = decode(json!({
                "owner": key_json(&active.owner),
                "tenancy": active.tenancy,
                "operation_id": operation.to_string(),
                "mode": "running",
                "execution_id": null,
                "activated_at_ms": self.now(),
                "after_commit_ms": 30
            }))?;
            let confirmed = self.store.direct(Access::Write, &|tx| {
                handoffs::confirm(tx, sandbox, &confirm)
            });
            if let Err(error) = confirmed {
                self.violate(format!(
                    "{sandbox}: a proven run was not confirmed: {error}"
                ));
                return Ok(None);
            }
            self.report.confirmed += 1;
            // A late restore of a reverted target finds its attempt fenced: its confirm is
            // refused, and the owner stays.
            for (owner, old_tenancy, old_operation) in &reverted {
                let late: HandoffConfirmRequest = decode(json!({
                    "owner": key_json(owner),
                    "tenancy": old_tenancy,
                    "operation_id": old_operation.to_string(),
                    "mode": "running",
                    "execution_id": null,
                    "activated_at_ms": self.now(),
                    "after_commit_ms": 30
                }))?;
                let answered = self
                    .store
                    .direct(Access::Write, &|tx| handoffs::confirm(tx, sandbox, &late));
                let late_anchor = json!({
                    "command": "confirm",
                    "owner": key_json(owner),
                    "tenancy": old_tenancy,
                    "operation_id": old_operation.to_string()
                });
                let direct = self.put(sandbox, late_anchor)?;
                if answered.is_ok() || direct.is_ok() {
                    self.violate(format!(
                        "{sandbox}: a reverted attempt of {} was confirmed late",
                        owner.node_id
                    ));
                }
            }
            match self.anchor(sandbox) {
                Some(SandboxAnchor::ActiveAnchor(a))
                    if a.owner == self.nodes[current] && a.pending.is_none() => {}
                other => self.violate(format!(
                    "{sandbox}: the confirmed owner is not the anchor's: {other:?}"
                )),
            }
            return Ok(Some((current, tenancy)));
        }
        Ok(None)
    }

    /// After the owner releases its replica, a delayed copy of the round it had committed (the
    /// node sends the release only once every sent commit is answered, so only a copy can be
    /// late) is a replay that names no replica of the ended run.
    fn release_then_late_commit(
        &mut self,
        sandbox: &str,
        owner: usize,
        tenancy: u64,
    ) -> Result<()> {
        let release: StoreReplicaRelease = decode(json!({
            "caller": key_json(&self.nodes[owner]),
            "release": {"sandbox_id": sandbox, "tenancy": tenancy.to_string()}
        }))?;
        let _ = self
            .store
            .direct(Access::Write, &|tx| archives::replica_release(tx, &release));
        let sid = SandboxId::parse(sandbox).map_err(|error| SimError::Config {
            reason: error.to_string(),
            location: snafu::location!(),
        })?;
        let operation = OperationId::replica_round(sid, tenancy, 1);
        let artifact_id = ArtifactId::archive(sid, tenancy, operation);
        let body: StoreReplicaCommit = decode(json!({
            "caller": key_json(&self.nodes[owner]),
            "commit": {
                "sandbox_id": sandbox,
                "tenancy": tenancy.to_string(),
                "round": 1,
                "network_policy_content": null,
                "artifact": artifact(&artifact_id.to_string(), operation.uuid(), &format!("{sandbox}-r1"))?,
                "resume_mode": "memory_restore",
                "restore_spec": restore_spec(),
                "expires_at": self.now() + 86_400_000
            }
        }))?;
        let late = self
            .store
            .direct(Access::Write, &|tx| archives::replica_commit(tx, &body));
        if !matches!(late, Ok(ReplicaCommitOutcome::Committed)) {
            self.violate(format!(
                "{sandbox}: a late copy of a committed round answered {late:?}, not its replay"
            ));
        }
        if let Some(SandboxAnchor::ActiveAnchor(a)) = self.anchor(sandbox)
            && a.replica.is_some()
        {
            self.violate(format!(
                "{sandbox}: a delayed commit after the release names a replica"
            ));
        }
        Ok(())
    }

    /// The host of `owner` is lost: a restore of its replicas is refused while it is only
    /// silent, and applies once an operator retired its incarnation.
    fn host_loss(&mut self, owner: usize, protected: &[(String, u64)]) -> Result<()> {
        let survivor = (owner + 1) % 3;
        let attempt = |run: &mut Self, sandbox: &str, tenancy: u64| -> Result<bool> {
            let Some(SandboxAnchor::ActiveAnchor(a)) = run.anchor(sandbox) else {
                return Ok(false);
            };
            let Some(replica) = a.replica.clone() else {
                return Ok(false);
            };
            let operation = run.fresh();
            let resume = json!({
                "command": "resume",
                "expect_artifact_id": replica.artifact_id,
                "expect_tenancy": tenancy.to_string(),
                "target": key_json(&run.nodes[survivor]),
                "operation_id": operation.to_string(),
                "lease_until": run.now() + 120_000,
                "replica_of": key_json(&a.owner)
            });
            Ok(run.put(sandbox, resume)?.is_ok())
        };
        for (sandbox, tenancy) in protected {
            if attempt(self, sandbox, *tenancy)? {
                self.violate(format!(
                    "{sandbox}: a replica restored while its owner was only silent"
                ));
            } else {
                self.report.silent_refusals += 1;
            }
        }
        let key = self.nodes[owner].clone();
        self.store
            .direct(Access::Write, &|tx| {
                nodes::retire(tx, &key.node_id, &key.instance_uid.to_string())
            })
            .map_err(|error| SimError::Config {
                reason: format!("a retirement: {error}"),
                location: snafu::location!(),
            })?;
        for (sandbox, tenancy) in protected {
            if attempt(self, sandbox, *tenancy)? {
                self.report.recoveries += 1;
            } else {
                self.violate(format!(
                    "{sandbox}: a retired owner's replica did not restore"
                ));
            }
        }
        Ok(())
    }
}

/// A cell of three nodes and one tenant, with no sandbox.
fn open(seed: u64, servers: &Servers) -> Result<Run> {
    let clock = SimClock::new();
    clock.advance_to(UnixMs(START_MS));
    let mut rng = SimRng::new(seed);
    let store = servers.store(&clock, rng.fork(1))?;
    let tenant = TenantId::parse(TENANT).map_err(|error| SimError::Config {
        reason: error.to_string(),
        location: snafu::location!(),
    })?;
    store.register_tenant("tenant-mobility", tenant)?;
    let policy: TenantPolicy = decode(json!({
        "tenant_id": TENANT, "auth_epoch": 1, "revoked": false,
        "quota_mode": "off", "quota_limit": 0, "quota_margin": 0,
        "redis_degrade": "local_rate_limit", "local_bucket_capacity": 2,
        "local_refill_per_second": 0.5, "archive_target": "object_storage",
        "archive_after_secs": 0, "artifact_sharing": "none", "fork_max": 16,
        "sandbox_vcpus_max": 64, "sandbox_mem_mib_max": 262_144,
        "default_class": "best_effort", "max_class": "latency_sensitive",
        "remote_memory": [], "rootfs": [], "virt": "any", "replica_period_secs": 30,
        "updated_at": 0
    }))?;
    store.put_policy(&policy)?;
    let tags: Vec<String> = ["tagaaaaa", "tagbbbbb", "tagccccc"]
        .iter()
        .map(|t| (*t).to_owned())
        .collect();
    let nodes: Vec<NodeInstanceKey> = (0..3)
        .map(|n| NodeInstanceKey {
            node_id: format!("node-{}", char::from(b'a' + u8::try_from(n).unwrap_or(0))),
            instance_uid: instance(n as u128 + 1),
        })
        .collect();
    for (key, tag) in nodes.iter().zip(&tags) {
        let record: NodeRecord = decode(node_record(key, tag))?;
        store
            .direct(Access::Write, &|tx| nodes::register(tx, &record))
            .map_err(|error| SimError::Config {
                reason: format!("a registration: {error}"),
                location: snafu::location!(),
            })?;
    }
    Ok(Run {
        store,
        clock,
        rng,
        nodes,
        tags,
        report: MobilityReport {
            seed,
            ..MobilityReport::default()
        },
        next: 0,
    })
}

/// Runs the mobility workload of `sandboxes` sandboxes under `seed`, its store on the one of
/// `servers`.
pub fn run(seed: u64, sandboxes: usize, servers: &Servers) -> Result<MobilityReport> {
    let mut run = open(seed, servers)?;
    let mut protected: Vec<(String, u64, usize)> = Vec::new();
    for s in 0..sandboxes {
        let source = s % 3;
        let sandbox = run.born(source)?;
        let rounds = 1 + run.rng.below(4);
        let source_key = run.nodes[source].clone();
        run.replica_rounds(&sandbox, &source_key, 0, rounds)?;
        let Some((target, _migration)) = run.handoff(&sandbox, source, 0)? else {
            // The sandbox runs on at its source: its replica is still the anchor's.
            protected.push((sandbox, 0, source));
            continue;
        };
        if let Some((owner, tenancy)) = run.advance_handoff(&sandbox, source, target)? {
            let owner_key = run.nodes[owner].clone();
            if run.rng.chance(300_000) {
                run.replica_rounds(&sandbox, &owner_key, tenancy, 1)?;
                run.release_then_late_commit(&sandbox, owner, tenancy)?;
            } else {
                let rounds = 1 + run.rng.below(2);
                run.replica_rounds(&sandbox, &owner_key, tenancy, rounds)?;
                protected.push((sandbox, tenancy, owner));
            }
        }
        run.advance(5_000);
    }
    // One host is lost: the one that owns the most protected sandboxes.
    let lost = (0..3)
        .max_by_key(|n| protected.iter().filter(|(_, _, o)| o == n).count())
        .unwrap_or(0);
    let on_lost: Vec<(String, u64)> = protected
        .iter()
        .filter(|(_, _, o)| *o == lost)
        .map(|(s, t, _)| (s.clone(), *t))
        .collect();
    run.host_loss(lost, &on_lost)?;
    Ok(run.report)
}

#[cfg(test)]
#[path = "mobility.test.rs"]
mod tests;
