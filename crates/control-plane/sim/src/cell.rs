//! The cell's workloads: the features a managed cell commits through the production store's
//! transactions, each under one seed, with the drawn interleavings and faults their callers meet
//! (a lost answer sent again, two writers racing, a coordinator that dies and is taken over).
//! Every step is one transaction of the route that would have run it, on the run's clock.
//!
//! | Scenario | What every step checks |
//! |---|---|
//! | `archived-resume` | One resume of an archive applies; the tenancy rises by one per resume and is never given twice; the anchor names the next owner before it confirms; a reverted attempt's late confirm is refused; the consumed archive is released and its kept copy owed back to the node it left, once |
//! | `fork-across-nodes` | A fork's children settle under its lease: a stale holder's milestone never applies, a replayed milestone answers where it moved the operation, a settled child never changes, and the fork completes only once every child settled |
//! | `snapshot-rollback` | A snapshot is restorable only once ready; each step sent again answers the same; another operation's seal is refused; a snapshot an anchor holds is not deleted, and one deleted is never restorable again |
//! | `template-distribution` | A registration of the same content answers its version; a version number is never reused; the newest version is not deleted; the distributed set is exactly the names given a level, and another tenant's distribution is refused |
//! | `warm-frozen` | A profile's frozen stock is a subset of its count; the counts stay within the budget, which a lowered count may still pass; a frozen key is apart from its running key, and a take takes running stock first, then frozen |
//! | `copies-present` | A name's present copy is one a ready transition bound; concurrent publications' new copies are both valid; a reused copy must be present; another origin holds none |
//! | `create-miss-sync` | A node's mirror synchronized by cursor converges to the catalog; a version a create misses is answered at once, older than the cursor or not, unless it is revoked, which no create is handed |
//! | `policy-update` | A version's content never changes; its state only moves forward (active, retired, revoked); an update binds only an active version; each change reaches the synchronized mirror |
//! | `template-publication` | A publication's artifact is derived from its operation, so a retry names the same artifact and registers the same version; two publications get two versions; the operation completes once |

use std::collections::BTreeMap;

use agentrun_cp_store::backend::{Access, Tx};
use agentrun_cp_store::logic::{
    Limits, anchors, archives, artifacts, copies, network, nodes, notices, operations, templates,
    tenants, toolkits,
};
use agentrun_identity::{
    ArtifactId, ArtifactPurpose, CopyId, NodeTag, OperationId, SandboxId, TenantId, Uuid,
};
use agentrun_internal_api::models::{
    AnchorCommand, ArchiveCommitOutcome, ArtifactReadyRequest, ArtifactSealRequest,
    ArtifactStageRequest, CoordinatorPlan, NetworkPolicyDocument, NetworkPolicySyncRequest,
    NodeForkSourceRequest, NodeInstanceKey, NodeMutationRequest, NodePublishStartup, NodeRecord,
    ObjectCopyRef, OperationCreateRequest, OperationLeaseRequest, OperationUpdateRequest,
    OriginCopiesRequest, PublishedStartupPlan, StoreArchiveCommit, StoreTemplateDistribution,
    StoreTemplateRegistration, StoreWarmProfileSet, TemplatePublishPlan, TenantPolicy,
};
use agentrun_scheduling::UnixMs;
use serde::Serialize;
use serde_json::{Value, json};

use crate::error::{Result, SimError};
use crate::mobility::{
    START_MS, TENANT, artifact, copy_of, decode, digest, hash, instance, key_json, new_copy,
    node_record, restore_spec, root_location, uuid,
};
use crate::rng::SimRng;
use crate::store::SimStore;
use crate::time::SimClock;
use crate::workload::Servers;

/// The name the command line gives every cell scenario at once.
pub const CELL_WORKLOAD: &str = "cell-workload";

/// The cell scenarios, by the names the command line gives them.
pub const CELL_SCENARIOS: [&str; 9] = [
    "archived-resume",
    "fork-across-nodes",
    "snapshot-rollback",
    "template-distribution",
    "warm-frozen",
    "copies-present",
    "create-miss-sync",
    "policy-update",
    "template-publication",
];

/// The rounds a run of the command line takes where it names none.
pub const CELL_ROUNDS: usize = 16;

/// What a run of one scenario did, and every invariant it found broken.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CellReport {
    /// The scenario.
    pub scenario: String,
    /// The seed.
    pub seed: u64,
    /// How often each branch ran.
    pub counts: BTreeMap<String, u64>,
    /// The invariants found broken.
    pub violations: Vec<String>,
}

impl CellReport {
    /// Whether every invariant held.
    pub fn passed(&self) -> bool {
        self.violations.is_empty()
    }

    /// How often `branch` ran.
    pub fn count(&self, branch: &str) -> u64 {
        self.counts.get(branch).copied().unwrap_or(0)
    }
}

impl std::fmt::Display for CellReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "{} seed {}: {}",
            self.scenario,
            self.seed,
            if self.passed() { "passed" } else { "FAILED" }
        )?;
        let counts: Vec<String> = self
            .counts
            .iter()
            .map(|(branch, n)| format!("{n} {branch}"))
            .collect();
        writeln!(f, "  {}", counts.join(", "))?;
        for violation in &self.violations {
            writeln!(f, "  violation: {violation}")?;
        }
        Ok(())
    }
}

type StoreResult<T> = agentrun_cp_store::error::Result<T>;

fn config(reason: impl std::fmt::Display) -> SimError {
    SimError::Config {
        reason: reason.to_string(),
        location: snafu::location!(),
    }
}

/// A JSON view of a store answer.
fn view<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// One run: a cell of three nodes of one tenant over the production store's logic.
struct Cell {
    store: SimStore,
    clock: SimClock,
    rng: SimRng,
    nodes: Vec<NodeInstanceKey>,
    tags: Vec<String>,
    tenant: TenantId,
    next: u128,
    report: CellReport,
}

impl Cell {
    fn open(scenario: &str, seed: u64, servers: &Servers) -> Result<Self> {
        let clock = SimClock::new();
        clock.advance_to(UnixMs(START_MS));
        let mut rng = SimRng::new(seed);
        let store = servers.store(&clock, rng.fork(1))?;
        let tenant = TenantId::parse(TENANT).map_err(config)?;
        store.register_tenant("tenant-cell", tenant)?;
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
        // Every registration pins the tools a guest of it boots: the release active from here.
        let release = decode(json!({"images": [{
            "system": "linux", "architecture": "x86_64", "flavor": "plain",
            "digest": format!("sha256:{}", "70".repeat(32)), "size_bytes": 1024, "format": "tools-erofs",
            "agent_wire": "1.0"
        }]}))?;
        store
            .direct(Access::Write, &|tx| {
                toolkits::stage(tx, "tools-1", &release)?;
                toolkits::activate(tx, "tools-1").map(drop)
            })
            .map_err(config)?;
        let tags: Vec<String> = ["tagaaaaa", "tagbbbbb", "tagccccc"]
            .iter()
            .map(|t| (*t).to_owned())
            .collect();
        let nodes: Vec<NodeInstanceKey> = (0..3u8)
            .map(|n| NodeInstanceKey {
                node_id: format!("node-{}", char::from(b'a' + n)),
                instance_uid: instance(u128::from(n) + 1),
            })
            .collect();
        for (key, tag) in nodes.iter().zip(&tags) {
            let record: NodeRecord = decode(node_record(key, tag))?;
            store
                .direct(Access::Write, &|tx| nodes::register(tx, &record))
                .map_err(config)?;
        }
        Ok(Cell {
            store,
            clock,
            rng,
            nodes,
            tags,
            tenant,
            next: 0,
            report: CellReport {
                scenario: scenario.to_owned(),
                seed,
                ..CellReport::default()
            },
        })
    }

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

    fn chance(&mut self, ppm: u32) -> bool {
        self.rng.chance(ppm)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.rng.below(bound)
    }

    fn count(&mut self, branch: &str) {
        *self.report.counts.entry(branch.to_owned()).or_insert(0) += 1;
    }

    fn violate(&mut self, what: String) {
        self.report.violations.push(what);
    }

    fn write<T>(
        &self,
        body: &dyn Fn(&mut dyn Tx) -> StoreResult<T>,
    ) -> std::result::Result<T, String> {
        self.store
            .direct(Access::Write, body)
            .map_err(|error| error.to_string())
    }

    fn read<T>(
        &self,
        body: &dyn Fn(&mut dyn Tx) -> StoreResult<T>,
    ) -> std::result::Result<T, String> {
        self.store
            .direct(Access::Read, body)
            .map_err(|error| error.to_string())
    }

    /// A new sandbox of the tenant, its ID minted for `node`.
    fn sandbox(&mut self, node: usize) -> Result<String> {
        let tag = NodeTag::parse(&self.tags[node]).map_err(config)?;
        Ok(SandboxId::from_uuid(self.tenant, self.fresh(), tag).to_string())
    }

    /// A new artifact ID of the tenant.
    fn artifact_id(&mut self) -> String {
        let n = self.fresh();
        let bytes = u128::from_be_bytes(*n.as_bytes()) ^ 0x0000_0000_0000_f000_0000_0000_0000_0000;
        ArtifactId::new(
            false,
            self.tenant,
            Uuid::from_bytes(u128::to_be_bytes(bytes)),
        )
        .to_string()
    }

    fn anchor_view(&self, sandbox: &str) -> Value {
        self.store
            .anchor_direct(sandbox)
            .map_or(Value::Null, |anchor| view(&anchor))
    }

    fn artifact_state(&self, id: &str) -> String {
        self.read(&|tx| artifacts::read(tx, id, None, true))
            .map(|record| view(&record)["state"].as_str().unwrap_or("").to_owned())
            .unwrap_or_else(|_| "absent".to_owned())
    }

    fn put(&self, sandbox: &str, command: Value) -> Result<std::result::Result<Value, String>> {
        let command: AnchorCommand = decode(command)?;
        Ok(self
            .write(&|tx| anchors::put(tx, sandbox, &command))
            .map(|write| view(&write)))
    }
}

/// A manifest of `artifact_id` of `kind` and its digest.
fn manifest(artifact_id: &str, kind: &str, seed: &str) -> Result<(Value, String)> {
    let manifest = json!({
        "version": 1,
        "artifact_id": artifact_id,
        "kind": kind,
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
    let digest = artifacts::manifest_digest(&model).map_err(config)?;
    Ok((manifest, digest))
}

// ---------------------------------------------------------------- archived resume

fn archived_resume(cell: &mut Cell, rounds: usize) -> Result<()> {
    for _ in 0..rounds {
        let source = usize::try_from(cell.below(3)).unwrap_or(0);
        let sandbox = cell.sandbox(source)?;
        let sid = SandboxId::parse(&sandbox).map_err(config)?;
        let pause = cell.fresh();
        let attempt = cell.fresh();
        let artifact_id = ArtifactId::archive(sid, 0, OperationId::from_uuid(pause)).to_string();
        let commit: StoreArchiveCommit = decode(json!({
            "caller": key_json(&cell.nodes[source]),
            "commit": {
                "sandbox_id": sandbox,
                "operation_id": null,
                "tenancy": "0",
                "archive_attempt_id": attempt.to_string(),
                "commit_not_after": cell.now() + 3_600_000,
                "artifact": artifact(&artifact_id, pause, &format!("{sandbox}-archive"))?,
                "resume_mode": "memory_restore",
                "restore_spec": restore_spec(),
                "expires_at": cell.now() + 86_400_000
            }
        }))?;
        // The commit, its answer perhaps lost and sent again.
        let sends = if cell.chance(400_000) { 2 } else { 1 };
        for _ in 0..sends {
            match cell.write(&|tx| archives::commit(tx, &commit)) {
                Ok(ArchiveCommitOutcome::Committed) => {}
                other => cell.violate(format!("{sandbox}: an archive commit answered {other:?}")),
            }
        }
        cell.count("archived");
        cell.advance(1_000);
        // Two targets race to resume it under the same expectation.
        let targets = [(source + 1) % 3, (source + 2) % 3];
        let ops = [cell.fresh(), cell.fresh()];
        let resume = |target: usize, op: Uuid, tenancy: u64, artifact: &str, cell: &Cell| {
            json!({
                "command": "resume",
                "expect_artifact_id": artifact,
                "expect_tenancy": tenancy.to_string(),
                "target": key_json(&cell.nodes[target]),
                "operation_id": op.to_string(),
                "lease_until": cell.now() + 900_000
            })
        };
        let first = usize::try_from(cell.below(2)).unwrap_or(0);
        let order = [first, 1 - first];
        let mut winner = None;
        for i in order {
            let answer = cell.put(&sandbox, resume(targets[i], ops[i], 0, &artifact_id, cell))?;
            match (answer, winner) {
                (Ok(_), None) => winner = Some(i),
                (Ok(_), Some(_)) => {
                    cell.violate(format!("{sandbox}: two resumes of one archive applied"))
                }
                (Err(_), None) => cell.violate(format!("{sandbox}: the first resume was refused")),
                (Err(_), Some(_)) => cell.count("raced resume refused"),
            }
        }
        let Some(won) = winner else {
            continue;
        };
        let anchor = cell.anchor_view(&sandbox);
        if anchor["tenancy"] != "1" || anchor["pending"].is_null() {
            cell.violate(format!(
                "{sandbox}: a resume left the anchor at tenancy {} with no pending owner",
                anchor["tenancy"]
            ));
        }
        // The winner's answer was lost: the same command again answers the same anchor.
        if cell.chance(500_000) {
            let again = cell.put(
                &sandbox,
                resume(targets[won], ops[won], 0, &artifact_id, cell),
            )?;
            let tenancy = again.as_ref().map(|w| w["anchor"]["tenancy"].clone());
            if tenancy != Ok(json!("1")) {
                cell.violate(format!("{sandbox}: a resume sent again answered {again:?}"));
            }
            cell.count("resume replayed");
        }
        let mut owner = targets[won];
        let mut owner_op = ops[won];
        let mut tenancy = 1u64;
        // The winner's restore fails: the attempt is reverted, and the other target resumes it.
        if cell.chance(350_000) {
            let revert = json!({
                "command": "revert",
                "owner": key_json(&cell.nodes[owner]),
                "tenancy": tenancy.to_string(),
                "operation_id": owner_op.to_string()
            });
            if let Err(error) = cell.put(&sandbox, revert)? {
                cell.violate(format!("{sandbox}: a revert was refused: {error}"));
                continue;
            }
            cell.count("reverted");
            let reverted = (owner, owner_op, tenancy);
            let anchor = cell.anchor_view(&sandbox);
            let held = anchor["tenancy"]
                .as_str()
                .and_then(|t| t.parse::<u64>().ok())
                .unwrap_or(0);
            let next = targets[1 - won];
            let op = cell.fresh();
            let again = cell.put(&sandbox, resume(next, op, held, &artifact_id, cell))?;
            match again {
                Ok(write) => {
                    let now: u64 = write["anchor"]["tenancy"]
                        .as_str()
                        .and_then(|t| t.parse().ok())
                        .unwrap_or(0);
                    if now != held + 1 {
                        cell.violate(format!(
                            "{sandbox}: a resume over tenancy {held} gave {now}, not one more"
                        ));
                    }
                    owner = next;
                    owner_op = op;
                    tenancy = now;
                }
                Err(error) => {
                    cell.violate(format!(
                        "{sandbox}: a resume after a revert was refused: {error}"
                    ));
                    continue;
                }
            }
            // The reverted target's late confirm is refused.
            let late = json!({
                "command": "confirm",
                "owner": key_json(&cell.nodes[reverted.0]),
                "tenancy": reverted.2.to_string(),
                "operation_id": reverted.1.to_string()
            });
            if cell.put(&sandbox, late)?.is_ok() {
                cell.violate(format!("{sandbox}: a reverted attempt was confirmed late"));
            }
        }
        let confirm = json!({
            "command": "confirm",
            "owner": key_json(&cell.nodes[owner]),
            "tenancy": tenancy.to_string(),
            "operation_id": owner_op.to_string()
        });
        match cell.put(&sandbox, confirm)? {
            Ok(write) if write["anchor"]["pending"].is_null() => cell.count("confirmed"),
            other => cell.violate(format!("{sandbox}: a confirm answered {other:?}")),
        }
        // The consumed archive is released, its kept copy owed back to the node it left, once.
        let state = cell.artifact_state(&artifact_id);
        if state != "deleting" {
            cell.violate(format!(
                "{sandbox}: a consumed archive is {state}, not released"
            ));
        }
        let page = cell
            .read(&|tx| notices::page(tx, 0, 10_000))
            .map_err(config)?;
        let owed = view(&page)["notices"]
            .as_array()
            .map(|all| {
                all.iter()
                    .filter(|n| {
                        n["notice"]["subject"] == json!(artifact_id)
                            && n["notice"]["kind"] == "release_kept_copy"
                    })
                    .map(|n| n["notice"]["node_id"].clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if owed != vec![json!(cell.nodes[source].node_id)] {
            cell.violate(format!(
                "{sandbox}: the kept copy is owed to {owed:?}, not once to its source"
            ));
        }
        cell.advance(5_000);
    }
    Ok(())
}

// ---------------------------------------------------------------- fork across nodes

fn fork_across_nodes(cell: &mut Cell, rounds: usize) -> Result<()> {
    for _ in 0..rounds {
        let parent_node = usize::try_from(cell.below(3)).unwrap_or(0);
        let parent = cell.sandbox(parent_node)?;
        let operation = cell.fresh();
        let count = 2 + usize::try_from(cell.below(4)).unwrap_or(0);
        let children: Vec<Value> = (0..count)
            .map(|slot| {
                let nodes: Vec<Value> = (0..3)
                    .map(|k| key_json(&cell.nodes[(parent_node + slot + k) % 3]))
                    .collect();
                json!({
                    "slot": slot, "state": "pending", "sandbox_id": null,
                    "node_operation_id": null, "nodes": nodes, "remote_memory": [],
                    "rootfs": [], "error": null, "archive_target": "none"
                })
            })
            .collect();
        let source_id = ArtifactId::of_operation(
            false,
            cell.tenant,
            OperationId::from_uuid(operation),
            ArtifactPurpose::ForkSource,
        )
        .to_string();
        let mut create: OperationCreateRequest = decode(json!({
            "operation_id": operation.to_string(),
            "tenant_id": TENANT,
            "idempotency_key": format!("fork-{operation}"),
            "request_digest": digest(&operation.to_string()),
            "sandbox_id": parent,
            "kind": "fork",
            "requested_completion": "children_terminal",
            "coordinator_plan": null,
            "artifact_stage": {
                "artifact_id": source_id, "tenant_id": TENANT, "created_by": "api",
                "kind": "snapshot", "parent_id": null, "operation_id": operation.to_string()
            },
            "children": children,
            "deadline": cell.now() + 600_000
        }))?;
        create.coordinator_plan = Some(CoordinatorPlan {
            source_node: Some(cell.nodes[parent_node].clone()),
            fork_source_request: Some(NodeForkSourceRequest {
                mutation: mutation(operation),
                artifact_id: source_id,
                ..NodeForkSourceRequest::default()
            }),
            ..CoordinatorPlan::default()
        });
        if let Err(error) =
            cell.write(&|tx| operations::create(tx, &create, Limits::default().max_open_operations))
        {
            cell.violate(format!("a fork was not created: {error}"));
            continue;
        }
        cell.count("forks");
        let lease = |holder: &str| -> std::result::Result<OperationLeaseRequest, SimError> {
            decode(json!({"holder": holder, "ttl_secs": 30}))
        };
        let mut holder = "admin-0".to_owned();
        let asked = lease(&holder)?;
        let mut fence =
            match cell.write(&|tx| operations::lease(tx, &operation, &asked).map(|l| l.fence)) {
                Ok(fence) => fence,
                Err(error) => {
                    cell.violate(format!("a fork's first lease was refused: {error}"));
                    continue;
                }
            };
        let mut settled: BTreeMap<u64, String> = BTreeMap::new();
        let mut order: Vec<usize> = (0..count).collect();
        for i in (1..order.len()).rev() {
            let j = usize::try_from(cell.below(i as u64 + 1)).unwrap_or(0);
            order.swap(i, j);
        }
        let mut stale: Option<(String, u64, Value)> = None;
        for (step, slot) in order.iter().copied().enumerate() {
            let current = cell
                .read(&|tx| operations::get(tx, &operation))
                .map(|v| view(&v))
                .map_err(config)?;
            // Every settled child stands as it settled.
            for (s, state) in &settled {
                let now = current["children"][usize::try_from(*s).unwrap_or(0)]["state"].clone();
                if now != json!(state) {
                    cell.violate(format!(
                        "fork {operation}: child {s} moved from {state} to {now}"
                    ));
                }
            }
            let mut children = current["children"].clone();
            let ready = cell.chance(700_000);
            let state = if ready { "ready" } else { "rejected" };
            children[slot]["state"] = json!(state);
            if ready {
                let node = (parent_node + slot) % 3;
                children[slot]["sandbox_id"] = json!(cell.sandbox(node)?);
            }
            let last = step + 1 == count;
            let update = json!({
                "expected_revision": current["revision"],
                "holder": holder,
                "lease_fence": fence,
                "status": if last { "completed" } else { "running" },
                "phase": if last { "finalizing" } else { "distributing" },
                "artifact_progress": current["artifact_progress"],
                "sandbox_progress": current["sandbox_progress"],
                "children": children,
                "result": null,
                "error": null
            });
            let request: OperationUpdateRequest = decode(update.clone())?;
            match cell.write(&|tx| operations::update(tx, &operation, &request)) {
                Ok(_) => {
                    settled.insert(slot as u64, state.to_owned());
                }
                Err(error) => {
                    cell.violate(format!(
                        "fork {operation}: the holder's milestone was refused: {error}"
                    ));
                    break;
                }
            }
            // Its answer lost: the same milestone again answers where it moved the operation.
            if cell.chance(300_000) {
                if cell
                    .write(&|tx| operations::update(tx, &operation, &request))
                    .is_err()
                {
                    cell.violate(format!(
                        "fork {operation}: a replayed milestone was refused"
                    ));
                }
                cell.count("milestone replayed");
            }
            // The holder dies after this milestone: another takes the lease over a higher fence,
            // and the old holder's next milestone is refused.
            if !last && cell.chance(250_000) {
                stale = Some((holder.clone(), fence, update));
                cell.advance(31_000);
                holder = if holder == "admin-0" {
                    "admin-1".to_owned()
                } else {
                    "admin-0".to_owned()
                };
                let asked = lease(&holder)?;
                let next = cell
                    .write(&|tx| operations::lease(tx, &operation, &asked).map(|l| l.fence))
                    .map_err(config)?;
                if next <= fence {
                    cell.violate(format!(
                        "fork {operation}: a takeover's fence {next} is not above {fence}"
                    ));
                }
                fence = next;
                cell.count("takeovers");
            }
            if let Some((old, old_fence, mut old_update)) = stale.take() {
                let after = cell
                    .read(&|tx| operations::get(tx, &operation))
                    .map(|v| view(&v))
                    .map_err(config)?;
                old_update["expected_revision"] = after["revision"].clone();
                old_update["holder"] = json!(old);
                old_update["lease_fence"] = json!(old_fence);
                let request: OperationUpdateRequest = decode(old_update)?;
                if cell
                    .write(&|tx| operations::update(tx, &operation, &request))
                    .is_ok()
                {
                    cell.violate(format!(
                        "fork {operation}: a stale holder's milestone applied"
                    ));
                } else {
                    cell.count("stale milestones refused");
                }
            }
            cell.advance(500);
        }
        let ended = cell
            .read(&|tx| operations::get(tx, &operation))
            .map(|v| view(&v))
            .map_err(config)?;
        let all_settled = ended["children"]
            .as_array()
            .is_some_and(|c| c.iter().all(|child| child["state"] != "pending"));
        if ended["status"] == "completed" && !all_settled {
            cell.violate(format!("fork {operation} completed with a child pending"));
        }
        if ended["status"] == "completed" {
            cell.count("completed");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- snapshot and rollback

/// The seal and the readiness of the checkpoint `id`, which `operation` staged and `node` made.
fn checkpoint(
    id: &str,
    operation: Uuid,
    node: &NodeInstanceKey,
    seed: &str,
) -> Result<(ArtifactSealRequest, ArtifactReadyRequest)> {
    let seal = decode(json!({
        "operation_id": operation.to_string(),
        "compatibility_fingerprint": "fp",
        "cpu_template": "t1",
        "restore_format": {"family": "firecracker", "revision": 1},
        "agent_wire": "1.0",
        "memory_base": null,
        "boot_fingerprint": digest("boot"),
        "origin": key_json(node)
    }))?;
    let (manifest, manifest_digest) = manifest(id, "snapshot", seed)?;
    let ready = decode(json!({
        "operation_id": operation.to_string(),
        "manifest": manifest,
        "manifest_digest": manifest_digest,
        "durable_locations": [root_location("o1", &digest(id))],
        "memory_chain": null,
        "rootfs_chain": null,
        "copies": [new_copy(&digest(seed))],
        "object_digests": [digest(seed)],
        "object_count": 1,
        "vcpus": 1,
        "mem_mib": 512,
        "disk_mib": 1024
    }))?;
    Ok((seal, ready))
}

fn snapshot_rollback(cell: &mut Cell, rounds: usize) -> Result<()> {
    for round in 0..rounds {
        let id = cell.artifact_id();
        let operation = cell.fresh();
        let node = usize::try_from(cell.below(3)).unwrap_or(0);
        let stage: ArtifactStageRequest = decode(json!({
            "artifact_id": id, "tenant_id": TENANT, "created_by": "api",
            "kind": "snapshot", "parent_id": null, "operation_id": operation.to_string()
        }))?;
        let seed = format!("snap-{round}");
        let (seal, ready) = checkpoint(&id, operation, &cell.nodes[node], &seed)?;
        // Each step, its answer perhaps lost and sent again; a rollback asked before readiness
        // finds no ready snapshot.
        let twice = |cell: &mut Cell| if cell.chance(300_000) { 2 } else { 1 };
        for _ in 0..twice(cell) {
            if let Err(error) = cell.write(&|tx| artifacts::stage(tx, &stage)) {
                cell.violate(format!("{id}: a stage was refused: {error}"));
            }
        }
        if cell.artifact_state(&id) == "ready" {
            cell.violate(format!("{id}: a staged snapshot reads ready"));
        }
        for _ in 0..twice(cell) {
            if let Err(error) = cell.write(&|tx| artifacts::seal(tx, &id, &seal)) {
                cell.violate(format!("{id}: a seal was refused: {error}"));
            }
        }
        let mut other = seal.clone();
        other.operation_id = cell.fresh();
        if cell.write(&|tx| artifacts::seal(tx, &id, &other)).is_ok() {
            cell.violate(format!("{id}: another operation's seal applied"));
        }
        if cell.artifact_state(&id) == "ready" {
            cell.violate(format!(
                "{id}: a sealed snapshot reads ready before its publication"
            ));
        } else {
            cell.count("rollbacks refused before ready");
        }
        for _ in 0..twice(cell) {
            if let Err(error) = cell.write(&|tx| artifacts::ready(tx, &id, &ready)) {
                cell.violate(format!("{id}: a readiness was refused: {error}"));
            }
        }
        if cell.artifact_state(&id) != "ready" {
            cell.violate(format!("{id}: a published snapshot does not read ready"));
            continue;
        }
        cell.count("rollbacks");
        // A rolled-back sandbox's anchor may hold the snapshot: then it is not deleted.
        let held = cell.chance(400_000);
        let holder = artifacts::anchor_holder(&format!("sandbox-{round}"));
        if held {
            cell.write(&|tx| artifacts::add_ref(tx, &id, &holder, artifacts::refs::ANCHOR))
                .map_err(config)?;
            if cell.write(&|tx| artifacts::delete(tx, &id, TENANT)).is_ok() {
                cell.violate(format!("{id}: a snapshot an anchor holds was deleted"));
            } else {
                cell.count("held snapshot kept");
            }
            cell.write(&|tx| artifacts::drop_ref(tx, &id, &holder))
                .map_err(config)?;
        }
        match cell.write(&|tx| artifacts::delete(tx, &id, TENANT)) {
            Ok(_) => cell.count("deleted"),
            Err(error) => cell.violate(format!(
                "{id}: a free snapshot's delete was refused: {error}"
            )),
        }
        if cell.artifact_state(&id) == "ready" {
            cell.violate(format!("{id}: a deleted snapshot is restorable"));
        }
        // A delete sent again answers the same.
        if cell
            .write(&|tx| artifacts::delete(tx, &id, TENANT))
            .is_err()
        {
            cell.violate(format!("{id}: a delete sent again was refused"));
        }
        cell.advance(1_000);
    }
    Ok(())
}

// ---------------------------------------------------------------- templates and distribution

fn registration(
    owner: &str,
    name: &str,
    id: &str,
    origin: &str,
) -> Result<StoreTemplateRegistration> {
    let layer = digest(&format!("layer-{id}"));
    decode(json!({
        "runtime": {"platform": {"os": "linux", "architecture": "x86_64"}, "boot": {"kind": "linux_kernel"}},
        "artifact_id": id,
        "owner": owner,
        "name": name,
        "created_by": "operator",
        "backend": "simulated",
        "manifest_digest": digest(&format!("m-{id}")),
        "origin": origin,
        "durable_location": format!("origin://{origin}/objects/{layer}.{}", copy_of(&layer)),
        "copies": [new_copy(&layer)],
        "object_digests": [layer],
        "virtual_size": 1024
    }))
}

fn template_distribution(cell: &mut Cell, rounds: usize) -> Result<()> {
    let names = ["base", "tools", "web"];
    let mut versions: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    let mut levels: BTreeMap<&str, Option<String>> = BTreeMap::new();
    // The newest version's artifact of each name: what the distributed set names.
    let mut newest: BTreeMap<&str, String> = BTreeMap::new();
    for _ in 0..rounds {
        let name = names[usize::try_from(cell.below(3)).unwrap_or(0)];
        match cell.below(4) {
            // A new version, its answer perhaps lost and the same registration sent again.
            0 | 1 => {
                let id = format!("art1-{TENANT}-{}", cell.fresh());
                let request = registration(TENANT, name, &id, "o1")?;
                let first = cell.write(&|tx| {
                    templates::register(tx, &request).map(|r| (r.record.version, r.created))
                });
                let Ok((version, created)) = first else {
                    cell.violate(format!("{name}: a registration was refused: {first:?}"));
                    continue;
                };
                let held = versions.entry(name).or_default();
                if !created || held.iter().any(|v| *v >= version) {
                    cell.violate(format!(
                        "{name}: version {version} was given again (created {created})"
                    ));
                }
                held.push(version);
                newest.insert(name, id.clone());
                cell.count("registered");
                if cell.chance(400_000) {
                    let again = cell.write(&|tx| {
                        templates::register(tx, &request).map(|r| (r.record.version, r.created))
                    });
                    if again != Ok((version, false)) {
                        cell.violate(format!(
                            "{name}: the same registration again answered {again:?}"
                        ));
                    }
                    cell.count("registration replayed");
                }
            }
            // A distribution level, or none; another tenant's ask is refused.
            2 => {
                if !versions.contains_key(name) {
                    continue;
                }
                let level =
                    ["head", "hot", "disk", "full"][usize::try_from(cell.below(4)).unwrap_or(0)];
                let level = (!cell.chance(250_000)).then_some(level);
                let set: StoreTemplateDistribution = decode(json!({
                    "reader": TENANT, "distribution": level,
                    "flat_disk": level == Some("full"), "flat_memory": false
                }))?;
                match cell.write(&|tx| templates::distribute(tx, TENANT, name, &set)) {
                    Ok(_) => {
                        levels.insert(name, level.map(str::to_owned));
                        cell.count("distributions");
                    }
                    Err(error) => {
                        cell.violate(format!("{name}: a distribution was refused: {error}"))
                    }
                }
                let foreign: StoreTemplateDistribution = decode(json!({
                    "reader": "tenant02", "distribution": "full", "flat_disk": true, "flat_memory": false
                }))?;
                if cell
                    .write(&|tx| templates::distribute(tx, TENANT, name, &foreign))
                    .is_ok()
                {
                    cell.violate(format!("{name}: another tenant set its distribution"));
                }
            }
            // A delete: the newest version is refused, an older one goes.
            _ => {
                let Some(held) = versions.get(name).cloned() else {
                    continue;
                };
                let newest = held.iter().copied().max().unwrap_or(0);
                if cell
                    .write(&|tx| {
                        templates::delete(
                            tx,
                            TENANT,
                            name,
                            i64::try_from(newest).unwrap_or(i64::MAX),
                        )
                    })
                    .is_ok()
                {
                    cell.violate(format!("{name}: its newest version {newest} was deleted"));
                }
                if let Some(older) = held.iter().copied().filter(|v| *v < newest).min() {
                    match cell.write(&|tx| {
                        templates::delete(
                            tx,
                            TENANT,
                            name,
                            i64::try_from(older).unwrap_or(i64::MAX),
                        )
                    }) {
                        Ok(_) => {
                            versions.entry(name).or_default().retain(|v| *v != older);
                            cell.count("versions deleted");
                        }
                        Err(error) => cell
                            .violate(format!("{name}: version {older} was not deleted: {error}")),
                    }
                }
            }
        }
        // The distributed set is exactly the newest versions of the names given a level.
        let set = cell
            .read(&|tx| templates::distributed(tx))
            .map_err(config)?;
        let mut listed: Vec<String> = view(&set)["templates"]
            .as_array()
            .map(|all| {
                all.iter()
                    .filter_map(|t| t["artifact_id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        listed.sort();
        let mut expected: Vec<String> = newest
            .iter()
            .filter(|(name, _)| match levels.get(*name) {
                Some(level) => level.is_some(),
                // A first registration gives its name `hot`.
                None => true,
            })
            .map(|(_, id)| id.clone())
            .collect();
        expected.sort();
        if listed != expected {
            cell.violate(format!(
                "the distributed set is {listed:?}, not {expected:?}"
            ));
        }
        cell.advance(1_000);
    }
    Ok(())
}

// ---------------------------------------------------------------- warm stock with frozen takes

fn warm_frozen(cell: &mut Cell, rounds: usize) -> Result<()> {
    let source =
        json!({"kind": "boot", "template": format!("{TENANT}/base"), "vcpus": 1, "mem_mib": 512});
    let profiles = ["pool-a", "pool-b", "pool-c"];
    let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
    for _ in 0..rounds {
        let profile = profiles[usize::try_from(cell.below(3)).unwrap_or(0)];
        let count = 1 + u32::try_from(cell.below(6)).unwrap_or(0);
        let frozen = u32::try_from(cell.below(u64::from(count) + 2)).unwrap_or(0);
        let budget = 4 + cell.below(8);
        let mut source = source.clone();
        source["template"] = json!(format!("{TENANT}/{profile}"));
        let set: StoreWarmProfileSet = decode(json!({
            "source": source, "count": count, "frozen_count": frozen, "budget": budget
        }))?;
        let others: u64 = counts
            .iter()
            .filter(|(p, _)| **p != profile)
            .map(|(_, c)| u64::from(*c))
            .sum();
        let lowering = counts.get(profile).is_some_and(|c| count <= *c);
        let fits = frozen <= count && (others + u64::from(count) <= budget || lowering);
        let answer = cell.write(&|tx| tenants::put_profile(tx, TENANT, profile, &set));
        match (answer, fits) {
            (Ok(stored), true) => {
                let stored = view(&stored);
                if stored["frozen_count"].as_u64().unwrap_or(0) > stored["count"].as_u64().unwrap_or(0) {
                    cell.violate(format!("{profile}: frozen stock above its count: {stored}"));
                }
                counts.insert(profile, count);
                cell.count(if lowering { "profiles lowered" } else { "profiles set" });
            }
            (Ok(_), false) => cell.violate(format!(
                "{profile}: count {count} frozen {frozen} past budget {budget} (others {others}) applied"
            )),
            (Err(_), false) => cell.count("profiles refused"),
            (Err(error), true) => cell.violate(format!("{profile}: a profile within its budget was refused: {error}")),
        }
        // A take of the profile's stock: running first, then frozen, of the create's key only.
        let size = agentrun_domain::Size::new(1, 512).map_err(config)?;
        let network = agentrun_domain::GuestNetworkShape::new(
            agentrun_domain::parse_egress_mode("native").map_err(config)?,
            1,
        )
        .map_err(config)?;
        let running = agentrun_domain::WarmKey::boot(
            ArtifactId::new(false, cell.tenant, cell.fresh()),
            None,
            size,
            network,
            agentrun_domain::SandboxClass::BestEffort,
            agentrun_domain::WarmScope::of_limits(&agentrun_domain::SandboxLimits::default()),
        );
        match running.frozen() {
            Ok(frozen_key) if frozen_key != running && frozen_key.frozen().is_err() => {
                cell.count("frozen keys");
            }
            other => cell.violate(format!(
                "{profile}: the frozen key of {} is {:?}",
                running.as_str(),
                other.map(|k| k.as_str().to_owned())
            )),
        }
        let stocked = counts.get(profile).copied().unwrap_or(0);
        let frozen_stock = frozen.min(stocked);
        let mut running_stock = stocked - frozen_stock;
        let mut frozen_left = frozen_stock;
        let takes = cell.below(u64::from(stocked) + 2);
        for _ in 0..takes {
            if running_stock > 0 {
                running_stock -= 1;
                cell.count("running takes");
            } else if frozen_left > 0 {
                frozen_left -= 1;
                cell.count("frozen takes");
            } else {
                cell.count("no warm");
            }
        }
        cell.advance(1_000);
    }
    Ok(())
}

// ---------------------------------------------------------------- copies and copies:present

fn copy_id(cell: &mut Cell) -> CopyId {
    CopyId::from_uuid(cell.fresh())
}

fn copies_present(cell: &mut Cell, rounds: usize) -> Result<()> {
    let names: Vec<String> = (0..6).map(|n| digest(&format!("object-{n}"))).collect();
    // What each ready transition bound, by origin and name.
    let mut bound: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for round in 0..rounds {
        let origin = if cell.chance(800_000) { "o1" } else { "o2" };
        let picked: Vec<String> = names
            .iter()
            .filter(|_| cell.rng.chance(500_000))
            .cloned()
            .collect();
        if picked.is_empty() {
            continue;
        }
        let ask: OriginCopiesRequest = decode(json!({"names": picked}))?;
        // Two publications may ask at once and both store a new copy of a name none holds.
        let racing = 1 + usize::try_from(cell.below(2)).unwrap_or(0);
        let answer = cell
            .read(&|tx| copies::present(tx, origin, &ask))
            .map_err(config)?;
        let answer = view(&answer);
        for (at, name) in picked.iter().enumerate() {
            let present = answer["copies"][at]["copy"].clone();
            let held = bound
                .get(&(origin.to_owned(), name.clone()))
                .cloned()
                .unwrap_or_default();
            match present.as_str() {
                Some(copy) if !held.iter().any(|b| b == copy) => cell.violate(format!(
                    "{origin}/{name}: present copy {copy} was never bound"
                )),
                None if !held.is_empty() => {
                    cell.violate(format!("{origin}/{name}: a bound copy is not present"))
                }
                _ => {}
            }
        }
        for publication in 0..racing {
            let artifact_id = format!("art-{round}-{publication}");
            let mut refs = Vec::new();
            for (at, name) in picked.iter().enumerate() {
                match answer["copies"][at]["copy"].as_str() {
                    Some(copy) => refs.push(json!({"name": name, "copy": copy, "new": false})),
                    None => {
                        let copy = copy_id(cell).to_string();
                        refs.push(json!({"name": name, "copy": copy, "new": true}));
                    }
                }
            }
            let refs: Vec<ObjectCopyRef> = decode(Value::Array(refs.clone()))?;
            match cell.write(&|tx| copies::bind(tx, origin, &refs, None, &artifact_id)) {
                Ok(()) => {
                    for r in &refs {
                        let r = view(r);
                        bound
                            .entry((
                                origin.to_owned(),
                                r["name"].as_str().unwrap_or("").to_owned(),
                            ))
                            .or_default()
                            .push(r["copy"].as_str().unwrap_or("").to_owned());
                    }
                    cell.count(if publication > 0 {
                        "concurrent binds"
                    } else {
                        "binds"
                    });
                }
                Err(error) => cell.violate(format!("{origin}: a bind was refused: {error}")),
            }
        }
        // A reuse of a copy that was never stored is refused.
        let never = copy_id(cell).to_string();
        let reuse: Vec<ObjectCopyRef> =
            decode(json!([{"name": picked[0], "copy": never, "new": false}]))?;
        if cell
            .write(&|tx| copies::bind(tx, origin, &reuse, None, "art-stray"))
            .is_ok()
        {
            cell.violate(format!(
                "{origin}: a reuse of a copy never stored was bound"
            ));
        } else {
            cell.count("stray reuses refused");
        }
        cell.advance(1_000);
    }
    // Another origin holds none of what one origin bound.
    let ask: OriginCopiesRequest = decode(json!({"names": names}))?;
    let other = cell
        .read(&|tx| copies::present(tx, "o3", &ask))
        .map_err(config)?;
    if view(&other)["copies"]
        .as_array()
        .is_some_and(|all| all.iter().any(|c| !c["copy"].is_null()))
    {
        cell.violate("an origin nothing bound answers a present copy".to_owned());
    }
    Ok(())
}

// ---------------------------------------------------------------- network policies

fn document(n: u64) -> Result<NetworkPolicyDocument> {
    decode(
        json!({"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [format!("10.{}.0.0/16", n % 250)], "ports": [{"first": 443, "last": 443}]}]}, "deny": []}),
    )
}

/// The `policy@version` text of a reference.
fn reference_key(reference: &Value) -> String {
    format!(
        "{}@{}",
        reference["policy_id"].as_str().unwrap_or(""),
        reference["version"].as_str().unwrap_or("")
    )
}

/// What a synchronized node knows: each version's state.
#[derive(Default)]
struct Mirror {
    cursor: Value,
    states: BTreeMap<String, String>,
}

impl Mirror {
    /// Synchronizes the mirror page by page, with `required` asked; answers the required
    /// versions the first page answered.
    fn sync(&mut self, cell: &mut Cell, required: &[(String, String)]) -> Result<Vec<String>> {
        let mut answered = Vec::new();
        let mut first = true;
        loop {
            let required_json: Vec<Value> = if first {
                required
                    .iter()
                    .map(|(p, v)| json!({"policy_id": p, "version": v}))
                    .collect()
            } else {
                Vec::new()
            };
            let mut ask = json!({"tenant_id": TENANT, "limit": 2, "required": required_json});
            if !self.cursor.is_null() {
                ask["cursor"] = self.cursor.clone();
            }
            let request: NetworkPolicySyncRequest = decode(ask)?;
            let answer = cell
                .read(&|tx| network::sync(tx, &request))
                .map_err(config)?;
            let answer = view(&answer);
            if answer["reset"] == true {
                self.states.clear();
            }
            for change in answer["changes"].as_array().into_iter().flatten() {
                self.states.insert(
                    reference_key(&change["reference"]),
                    change["state"].as_str().unwrap_or("").to_owned(),
                );
            }
            if first {
                for found in answer["required"].as_array().into_iter().flatten() {
                    answered.push(reference_key(&found["metadata"]["reference"]));
                }
            }
            self.cursor = answer["cursor"].clone();
            first = false;
            if answer["has_more"] != true {
                break;
            }
        }
        Ok(answered)
    }
}

/// A change to the catalog: a version published, retired or revoked. Answers the version and its
/// expected state where it applied.
fn change_policy(cell: &mut Cell, catalog: &mut BTreeMap<String, (u64, String)>) -> Result<()> {
    let policy = ["egress", "inbound"][usize::try_from(cell.below(2)).unwrap_or(0)];
    let version = format!("v{}", 1 + cell.below(4));
    let key = format!("{policy}@{version}");
    let held = catalog.get(&key).cloned();
    match (cell.below(3), held) {
        (0, None) => {
            let content = cell.below(1_000);
            let doc = document(content)?;
            match cell.write(&|tx| network::publish(tx, TENANT, policy, &version, &doc)) {
                Ok(_) => {
                    catalog.insert(key, (content, "active".to_owned()));
                    cell.count("published");
                }
                Err(error) => {
                    cell.violate(format!("{key}: a first publication was refused: {error}"))
                }
            }
        }
        (0, Some((content, _))) => {
            // The same content again is the same version; another content is refused.
            let again = document(content)?;
            let changed = document(content + 1)?;
            let same = cell.write(&|tx| network::publish(tx, TENANT, policy, &version, &again));
            let other = cell.write(&|tx| network::publish(tx, TENANT, policy, &version, &changed));
            if other.is_ok() {
                cell.violate(format!("{key}: a version's content changed"));
            }
            if let (Ok(record), Some((_, state))) = (&same, catalog.get(&key)) {
                let now = view(record)["metadata"]["state"].clone();
                if now != json!(state) {
                    cell.violate(format!("{key}: a republication moved its state to {now}"));
                }
            }
            cell.count("republications");
        }
        (1, Some((content, state))) if state == "active" => {
            match cell.write(&|tx| network::retire(tx, TENANT, policy, &version)) {
                Ok(_) => {
                    catalog.insert(key, (content, "retired".to_owned()));
                    cell.count("retired");
                }
                Err(error) => cell.violate(format!("{key}: a retirement was refused: {error}")),
            }
        }
        (2, Some((content, state))) if state != "revoked" => {
            match cell.write(&|tx| network::revoke(tx, TENANT, policy, &version)) {
                Ok(_) => {
                    catalog.insert(key, (content, "revoked".to_owned()));
                    cell.count("revoked");
                }
                Err(error) => cell.violate(format!("{key}: a revocation was refused: {error}")),
            }
        }
        _ => {}
    }
    // A state only moves forward: what the store reads is what the run expects.
    for (key, (_, state)) in catalog.iter() {
        let (policy, version) = key.split_once('@').unwrap_or(("", ""));
        let read = cell
            .read(&|tx| network::read(tx, TENANT, policy, version))
            .map(|r| {
                view(&r)["metadata"]["state"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned()
            });
        if read.as_deref() != Ok(state.as_str()) {
            cell.violate(format!("{key}: reads {read:?}, not {state}"));
        }
    }
    Ok(())
}

fn create_miss_sync(cell: &mut Cell, rounds: usize) -> Result<()> {
    let mut catalog: BTreeMap<String, (u64, String)> = BTreeMap::new();
    let mut mirror = Mirror::default();
    for _ in 0..rounds {
        for _ in 0..1 + cell.below(3) {
            change_policy(cell, &mut catalog)?;
        }
        // A create names a version: a mirror that misses it synchronizes with it required.
        let named: Vec<(String, String)> = catalog
            .keys()
            .filter(|_| cell.rng.chance(400_000))
            .map(|key| {
                let (p, v) = key.split_once('@').unwrap_or(("", ""));
                (p.to_owned(), v.to_owned())
            })
            .collect();
        // A version the mirror holds revoked is asked again too: no create is handed it.
        let missed: Vec<(String, String)> = named
            .into_iter()
            .filter(|(p, v)| {
                mirror
                    .states
                    .get(&format!("{p}@{v}"))
                    .is_none_or(|state| state == "revoked")
            })
            .collect();
        let answered = mirror.sync(cell, &missed)?;
        for (p, v) in &missed {
            let key = format!("{p}@{v}");
            let revoked = catalog
                .get(&key)
                .is_some_and(|(_, state)| state == "revoked");
            match (answered.contains(&key), revoked) {
                (true, false) => cell.count("misses answered"),
                (false, true) => cell.count("revoked misses refused"),
                (false, false) => {
                    cell.violate(format!("a create's miss of {key} was not answered"))
                }
                (true, true) => {
                    cell.violate(format!("a create's miss of revoked {key} was answered"))
                }
            }
        }
        // The mirror holds every version as the catalog does.
        let expected: BTreeMap<String, String> = catalog
            .iter()
            .map(|(k, (_, s))| (k.clone(), s.clone()))
            .collect();
        if mirror.states != expected {
            cell.violate(format!(
                "the mirror {:?} is not the catalog {expected:?}",
                mirror.states
            ));
        } else {
            cell.count("converged");
        }
        cell.advance(1_000);
    }
    Ok(())
}

fn policy_update(cell: &mut Cell, rounds: usize) -> Result<()> {
    let mut catalog: BTreeMap<String, (u64, String)> = BTreeMap::new();
    let mut mirror = Mirror::default();
    // Each sandbox's binding: the version it runs under and its revision.
    let mut bindings: Vec<(Option<String>, u64)> = vec![(None, 0); 4];
    for _ in 0..rounds {
        change_policy(cell, &mut catalog)?;
        // An update binds a sandbox to a version, only an active one, one revision up.
        let sandbox = usize::try_from(cell.below(4)).unwrap_or(0);
        let keys: Vec<String> = catalog.keys().cloned().collect();
        if !keys.is_empty() {
            let key = keys[usize::try_from(cell.below(keys.len() as u64)).unwrap_or(0)].clone();
            let (policy, version) = key.split_once('@').unwrap_or(("", ""));
            let state = cell
                .read(&|tx| network::read(tx, TENANT, policy, version))
                .map(|r| {
                    view(&r)["metadata"]["state"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned()
                })
                .unwrap_or_default();
            let (_, revision) = bindings[sandbox].clone();
            if state == "active" {
                bindings[sandbox] = (Some(key.clone()), revision + 1);
                cell.count("updates applied");
            } else {
                cell.count("updates refused");
            }
        }
        // Each change reaches the synchronized mirror.
        mirror.sync(cell, &[])?;
        let expected: BTreeMap<String, String> = catalog
            .iter()
            .map(|(k, (_, s))| (k.clone(), s.clone()))
            .collect();
        if mirror.states != expected {
            cell.violate(format!(
                "a change did not reach the mirror: {:?} against {expected:?}",
                mirror.states
            ));
        }
        cell.advance(1_000);
    }
    Ok(())
}

// ---------------------------------------------------------------- template publication

/// What names `operation` in the request that its plan sends to a node.
fn mutation(operation: Uuid) -> NodeMutationRequest {
    NodeMutationRequest {
        operation_id: operation,
        tenant_id: TENANT.to_owned(),
        ..NodeMutationRequest::default()
    }
}

fn template_publication(cell: &mut Cell, rounds: usize) -> Result<()> {
    let mut given: BTreeMap<&str, Vec<u64>> = BTreeMap::new();
    // The version the published sandboxes booted.
    let base = cell.artifact_id();
    let request = registration(TENANT, "base", &base, "o1")?;
    cell.write(&|tx| templates::register(tx, &request))
        .map_err(config)?;
    for round in 0..rounds {
        let operation = OperationId::from_uuid(cell.fresh());
        let artifact_id = ArtifactId::of_operation(
            false,
            cell.tenant,
            operation,
            ArtifactPurpose::TemplatePublish,
        )
        .to_string();
        let node = usize::try_from(cell.below(3)).unwrap_or(0);
        let sandbox = cell.sandbox(node)?;
        // The operation stages the version's startup checkpoint; the version's own artifact is
        // the registration's.
        let startup_id = ArtifactId::of_operation(
            false,
            cell.tenant,
            operation,
            ArtifactPurpose::TemplatePublishStartup,
        )
        .to_string();
        let mut create: OperationCreateRequest = decode(json!({
            "operation_id": operation.to_string(),
            "tenant_id": TENANT,
            "idempotency_key": format!("publish-{round}"),
            "request_digest": digest(&format!("publish-{round}")),
            "sandbox_id": sandbox,
            "kind": "template_publish",
            "requested_completion": "template_registered",
            "coordinator_plan": null,
            "artifact_stage": {
                "artifact_id": startup_id, "tenant_id": TENANT, "created_by": "api",
                "kind": "snapshot", "parent_id": null, "operation_id": operation.to_string()
            },
            "children": [],
            "deadline": cell.now() + 600_000
        }))?;
        let mut plan = TemplatePublishPlan {
            artifact_id: artifact_id.clone(),
            startup: Some(PublishedStartupPlan {
                snapshot_artifact_id: startup_id.clone(),
                ..PublishedStartupPlan::default()
            }),
            ..TemplatePublishPlan::default()
        };
        plan.request.mutation = mutation(operation.uuid());
        plan.request.sandbox_id.clone_from(&sandbox);
        plan.request.source.artifact_id.clone_from(&base);
        plan.request.startup = Some(NodePublishStartup {
            snapshot_artifact_id: startup_id.clone(),
            version_artifact_id: artifact_id.clone(),
            ..NodePublishStartup::default()
        });
        create.coordinator_plan = Some(CoordinatorPlan {
            source_node: Some(cell.nodes[0].clone()),
            template_publish: Some(plan),
            ..CoordinatorPlan::default()
        });
        // The create, perhaps sent again: one operation, one artifact.
        let sends = if cell.chance(300_000) { 2 } else { 1 };
        for _ in 0..sends {
            if let Err(error) = cell
                .write(&|tx| operations::create(tx, &create, Limits::default().max_open_operations))
            {
                cell.violate(format!(
                    "publication {round}: a create was refused: {error}"
                ));
            }
        }
        // A retry derives the same artifact from the same operation.
        let again = ArtifactId::of_operation(
            false,
            cell.tenant,
            operation,
            ArtifactPurpose::TemplatePublish,
        )
        .to_string();
        if again != artifact_id {
            cell.violate(format!(
                "publication {round}: a retry names another artifact"
            ));
        }
        let staged = cell.artifact_state(&startup_id);
        if staged != "staging" {
            cell.violate(format!(
                "publication {round}: the artifact is {staged}, not staged by its operation"
            ));
        }
        // The checkpoint is published before the version that starts from it.
        let source = cell.nodes[0].clone();
        let seed = format!("startup-{round}");
        let (seal, ready) = checkpoint(&startup_id, operation.uuid(), &source, &seed)?;
        let made = cell.write(&|tx| {
            artifacts::seal(tx, &startup_id, &seal)?;
            artifacts::ready(tx, &startup_id, &ready)
        });
        if let Err(error) = made {
            cell.violate(format!(
                "publication {round}: its checkpoint was refused: {error}"
            ));
        }
        // Its registration, perhaps lost and sent again: the same version.
        let name = if cell.chance(500_000) { "app" } else { "svc" };
        let request = registration(TENANT, name, &artifact_id, "o1")?;
        let first = cell.write(&|tx| templates::register(tx, &request).map(|r| r.record.version));
        let Ok(version) = first else {
            cell.violate(format!(
                "publication {round}: a registration was refused: {first:?}"
            ));
            continue;
        };
        if cell.chance(400_000) {
            let again =
                cell.write(&|tx| templates::register(tx, &request).map(|r| r.record.version));
            if again != Ok(version) {
                cell.violate(format!(
                    "publication {round}: a retry registered {again:?}, not {version}"
                ));
            }
            cell.count("registrations replayed");
        }
        // Two publications get two versions: a name never gives one twice.
        let held = given.entry(name).or_default();
        if held.iter().any(|v| *v >= version) {
            cell.violate(format!(
                "publication {round}: {name} gave version {version} after {held:?}"
            ));
        }
        held.push(version);
        cell.count("published");
        // The operation completes once: its lease, its milestone, and nothing after.
        let lease: OperationLeaseRequest = decode(json!({"holder": "admin-0", "ttl_secs": 30}))?;
        let fence = cell
            .write(&|tx| operations::lease(tx, &operation.uuid(), &lease).map(|l| l.fence))
            .map_err(config)?;
        let current = cell
            .read(&|tx| operations::get(tx, &operation.uuid()))
            .map(|v| view(&v))
            .map_err(config)?;
        let done: OperationUpdateRequest = decode(json!({
            "expected_revision": current["revision"],
            "holder": "admin-0",
            "lease_fence": fence,
            "status": "completed",
            "phase": "finalizing",
            "artifact_progress": current["artifact_progress"],
            "sandbox_progress": current["sandbox_progress"],
            "children": [],
            "result": {"template": format!("{TENANT}/{name}"), "version": version},
            "error": null
        }))?;
        if let Err(error) = cell.write(&|tx| operations::update(tx, &operation.uuid(), &done)) {
            cell.violate(format!(
                "publication {round}: its completion was refused: {error}"
            ));
        } else {
            cell.count("completed");
        }
        let mut later = done.clone();
        later.expected_revision += 1;
        later.status = agentrun_internal_api::models::OperationStatus::Failed;
        if cell
            .write(&|tx| operations::update(tx, &operation.uuid(), &later))
            .is_ok()
        {
            cell.violate(format!(
                "publication {round}: an ended publication failed after"
            ));
        }
        cell.advance(1_000);
    }
    Ok(())
}

/// Runs the cell scenario `scenario` for `rounds` rounds under `seed`, its store on the one of
/// `servers`.
pub fn run(scenario: &str, seed: u64, rounds: usize, servers: &Servers) -> Result<CellReport> {
    let mut cell = Cell::open(scenario, seed, servers)?;
    match scenario {
        "archived-resume" => archived_resume(&mut cell, rounds)?,
        "fork-across-nodes" => fork_across_nodes(&mut cell, rounds)?,
        "snapshot-rollback" => snapshot_rollback(&mut cell, rounds)?,
        "template-distribution" => template_distribution(&mut cell, rounds)?,
        "warm-frozen" => warm_frozen(&mut cell, rounds)?,
        "copies-present" => copies_present(&mut cell, rounds)?,
        "create-miss-sync" => create_miss_sync(&mut cell, rounds)?,
        "policy-update" => policy_update(&mut cell, rounds)?,
        "template-publication" => template_publication(&mut cell, rounds)?,
        other => return Err(config(format!("no cell scenario {other}"))),
    }
    Ok(cell.report)
}

#[cfg(test)]
#[path = "cell.test.rs"]
mod tests;
