//! Fakes of every port, for the jobs' tests: a store that keeps the tenure, fences and operation
//! leases as the real one judges them, scripted nodes and API servers, and a fact view whose
//! nodes and probes a test sets.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_cp_derived::{DeadlineMirror, DerivedConfig, MemoryBackend, QuotaCounter};
use agentrun_cp_store::anchor;
use agentrun_cp_store::logic::anchors;
use agentrun_error::PublicCode;
use agentrun_identity::{InstanceId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::*;
use parking_lot::Mutex;

use crate::api::{MigratorApi, WarmApi};
use crate::clock::Clock;
use crate::config::Settings;
use crate::context::{Context, Ports};
use crate::directory::DirectoryReader;
use crate::error::{CallError, CallResult};
use crate::facts::{
    Dialled, Drain, FactView, NodeIdentity, NodeView, Probe, RosterSandbox, RosterState,
    WarmHolding,
};
use crate::master::RoundFacts;
use crate::metrics::AdminMetrics;
use crate::nodes::{EncodedPush, NodeApi, NodeTarget};
use crate::registry::{Registry, RegistryFeed};
use crate::store::{PolicyRead, StoreApi};
use crate::tenure::Tenure;

/// The feed epoch of the fake store.
const EPOCH: &str = "0193f6c0-0000-7000-8000-000000000001-0";

/// Start of every fake clock: 2026-01-01.
pub const T0: i64 = 1_767_225_600_000;

/// A clock a test moves.
#[derive(Debug)]
pub struct ManualClock {
    now: AtomicI64,
    mono: AtomicU64,
    /// Where set, the clock also follows the runtime's time from here on.
    follows: Option<tokio::time::Instant>,
    /// How often its wall clock was read.
    pub reads: AtomicU64,
}

impl ManualClock {
    pub fn new() -> Arc<Self> {
        Arc::new(ManualClock {
            now: AtomicI64::new(T0),
            mono: AtomicU64::new(1_000_000),
            follows: None,
            reads: AtomicU64::new(0),
        })
    }

    /// A clock that also follows the runtime's time, for a test whose runtime is paused.
    pub fn following() -> Arc<Self> {
        Arc::new(ManualClock {
            now: AtomicI64::new(T0),
            mono: AtomicU64::new(1_000_000),
            follows: Some(tokio::time::Instant::now()),
            reads: AtomicU64::new(0),
        })
    }

    fn followed_ms(&self) -> u64 {
        self.follows
            .map_or(0, |start| start.elapsed().as_millis() as u64)
    }

    pub fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
        self.mono.fetch_add(ms as u64, Ordering::SeqCst);
    }

    /// Moves only the wall clock (a jump).
    pub fn jump_wall(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.now.load(Ordering::SeqCst) + self.followed_ms() as i64
    }

    fn monotonic(&self) -> Duration {
        Duration::from_millis(self.mono.load(Ordering::SeqCst) + self.followed_ms())
    }
}

pub fn refused(code: InternalErrorCode, status: u16) -> CallError {
    CallError::refused("fake", status, code, "refused by the fake")
}

pub fn retryable(code: InternalErrorCode) -> CallError {
    CallError::refused("fake", 503, code, "retry later")
}

pub fn unanswered() -> CallError {
    CallError::transport("fake", "no answer")
}

pub fn node_record(node_id: &str, instance: u128, admitted: bool) -> NodeRecord {
    NodeRecord {
        instance: NodeInstanceKey {
            node_id: node_id.to_owned(),
            instance_uid: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(instance)),
        },
        node_tag: "node0001".to_owned(),
        control_address: format!("{node_id}.internal:2670"),
        fact_address: Some(format!("{node_id}.internal:2674")),
        admitted,
        beat_interval_secs: 5,
        ..NodeRecord::default()
    }
}

pub fn identity(node_id: &str, instance: u128) -> NodeIdentity {
    NodeIdentity {
        node_id: node_id.to_owned(),
        instance_uid: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(instance)),
    }
}

pub fn view(node_id: &str, instance: u128, now_ms: i64) -> NodeView {
    NodeView {
        node: identity(node_id, instance),
        verified: true,
        open: true,
        stream: 1,
        last_frame_ms: Some(now_ms),
        report_ms: Some(now_ms),
        beat_ms: 5_000,
        drain: Drain::Open,
        roster: Some(Arc::default()),
        warm: Arc::default(),
    }
}

/// What the streams say of a cell in which each admitted node of `registry` speaks.
pub fn speaking(rig: &Rig, registry: &Registry) -> RoundFacts {
    let now = rig.clock.now_ms();
    let speaks = |record: &NodeRecord| NodeView {
        node: NodeIdentity::of(record),
        ..view("", 0, now)
    };
    RoundFacts {
        views: registry.admitted_records().map(speaks).collect(),
        ..RoundFacts::default()
    }
}

pub fn sandbox(
    id: &str,
    tenant: &str,
    state: RosterState,
    expires_at_ms: Option<i64>,
) -> RosterSandbox {
    RosterSandbox {
        sandbox_id: id.to_owned(),
        tenant_id: tenant.to_owned(),
        tenancy: 1,
        execution: Some(agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(7))),
        state,
        expires_at_ms,
        own_tag: true,
    }
}

pub fn warm(tenant: &str, key: &str, ready: u64, creating: u64, age: Option<u64>) -> WarmHolding {
    WarmHolding {
        tenant_id: tenant.to_owned(),
        key: key.to_owned(),
        ready,
        creating,
        oldest_ready_age_secs: age,
    }
}

#[derive(Debug, Default)]
pub struct StoreState {
    pub tenure: Option<(String, u64, i64, i64)>,
    pub skew_ms: i64,
    pub claims_fail: bool,
    /// How long a claim's answer is under way after the store stamped its lease.
    pub claim_answer_ms: i64,
    pub registry: Vec<NodeRecord>,
    /// How long a read of the registry takes.
    pub registry_takes: Duration,
    /// The registry the feed last answered.
    pub registry_told: Vec<NodeRecord>,
    /// The writes of contacts that were sent.
    pub contact_calls: usize,
    /// Every contact written, with its fence.
    pub contacts: Vec<(u64, NodeContact)>,
    /// The last contact the store holds of a node; `T0` where it is not set.
    pub last_contacts: BTreeMap<NodeIdentity, i64>,
    pub operations: BTreeMap<agentrun_identity::Uuid, InternalOperationView>,
    /// The stamp of each operation's last write; 1 where a test set the operation itself.
    pub stamps: BTreeMap<agentrun_identity::Uuid, i64>,
    /// How long a write of an operation takes.
    pub update_takes: Duration,
    pub leases: BTreeMap<agentrun_identity::Uuid, (String, u64, i64)>,
    /// How long the next answers about operation leases are under way after the store stamped
    /// them; the later ones none.
    pub lease_answers_take: VecDeque<Duration>,
    pub failed: Vec<(agentrun_identity::Uuid, OperationFailureRequest)>,
    pub updates: Vec<OperationUpdateRequest>,
    pub pending_anchors: Vec<SandboxAnchor>,
    pub replicated: BTreeMap<agentrun_identity::Uuid, Vec<SandboxAnchor>>,
    pub replicated_reads: usize,
    /// The retired incarnations, and what the next settles of each answer.
    pub retired: BTreeMap<NodeIdentity, VecDeque<RetiredRunsSettled>>,
    pub retired_reads: usize,
    /// The settles asked for: the node, and after which sandbox.
    pub settle_calls: Vec<(String, Option<String>)>,
    pub anchors: BTreeMap<String, SandboxAnchor>,
    /// The commands that were applied to an anchor, or were so before.
    pub anchor_writes: Vec<(String, AnchorCommand)>,
    /// How long a command for an anchor is under way to the store.
    pub anchor_writes_take: Duration,
    /// The calls about sandboxes' anchors.
    pub anchor_calls: usize,
    pub archived_counts: Vec<TenantArchivedCount>,
    /// How long a read of the archived counts takes.
    pub archived_counts_take: Duration,
    pub anchor_states: AnchorStates,
    pub prune_answers: Vec<u64>,
    /// How long a prune takes.
    pub prunes_take: Duration,
    pub prunes: usize,
    /// The answers of the next pages of ended disk versions; then empty ones.
    pub expiry_answers: Vec<DiskVersionExpiryAnswer>,
    /// How long one page takes.
    pub expiries_take: Duration,
    /// The pages asked for.
    pub expiries: Vec<DiskVersionExpiryRequest>,
    pub handoffs: Vec<HandoffRecovery>,
    pub evacuations: Vec<Evacuation>,
    pub progress: Vec<(String, EvacuationProgress)>,
    pub notices: Vec<NodeNotice>,
    pub forgotten: Vec<u64>,
    pub owed: Vec<NodeNoticeRequest>,
    pub seals: Vec<(String, ArtifactSealRequest)>,
    /// Where set, every seal is refused `409 lifecycle_conflict` with this message.
    pub seal_conflict: Option<String>,
    pub readies: Vec<(String, ArtifactReadyRequest)>,
    /// Where set, every startup checkpoint's record is refused so.
    pub startup_refused: Option<(InternalErrorCode, u16)>,
    pub registration_refused: Option<(InternalErrorCode, u16)>,
    /// Where set, every ready is refused `409 lifecycle_conflict` with this message.
    pub ready_conflict: Option<String>,
    /// Each ready answers the last of these as the objects whose copy was taken.
    pub ready_stale: Vec<Vec<String>>,
    pub ready_record: InternalArtifactRecord,
    pub distributed: Vec<RegisteredTemplateRef>,
    pub distributed_reads: usize,
    /// How many versions the store says it has no room for.
    pub left_out: u32,
    pub startups: Vec<StoreTemplateStartupRecord>,
    pub registrations: Vec<StoreTemplateRegistration>,
    /// The artifact of the version that a registration is answered with; its own without one.
    pub registered_as: Option<String>,
    pub toolkits: Vec<PushedToolkit>,
    pub toolkit_ready: Vec<(String, ToolkitReadyRequest)>,
    pub releases: Vec<ToolsRelease>,
    pub policy: TenantPolicySnapshot,
    pub warm_failures: Vec<(String, String, StoreWarmFailureRecord)>,
    pub unavailable: BTreeSet<&'static str>,
}

impl StoreState {
    /// Gives an operation's write the next stamp.
    fn stamp(&mut self, id: agentrun_identity::Uuid) {
        let next = self.stamps.values().max().map_or(2, |last| last + 1);
        self.stamps.insert(id, next);
    }
}

/// How many calls a worker makes before it dies. The call past them never ends and has no effect,
/// so what came before is all that the cell saw of the worker: every moment at which it can die
/// lies between two of its calls.
#[derive(Clone, Debug, Default)]
pub struct Life(Arc<Mutex<Lived>>);

#[derive(Debug, Default)]
struct Lived {
    /// The calls left; none counts them.
    left: Option<usize>,
    is_over: bool,
}

impl Life {
    /// Lets the worker make `calls` more calls.
    pub fn allow(&self, calls: usize) {
        self.0.lock().left = Some(calls);
    }

    /// Whether the worker made a call past its last one.
    pub fn is_over(&self) -> bool {
        self.0.lock().is_over
    }

    async fn call(&self) {
        let is_over = {
            let mut lived = self.0.lock();
            match lived.left.as_mut() {
                None => false,
                Some(0) => {
                    lived.is_over = true;
                    true
                }
                Some(left) => {
                    *left -= 1;
                    false
                }
            }
        };
        if is_over {
            std::future::pending::<()>().await;
        }
    }
}

/// A store with the real store's tenure, fence and lease rules.
#[derive(Clone, Debug)]
pub struct FakeStore {
    pub state: Arc<Mutex<StoreState>>,
    clock: Arc<ManualClock>,
    life: Life,
}

impl FakeStore {
    pub fn new(clock: Arc<ManualClock>) -> Self {
        FakeStore {
            state: Arc::new(Mutex::new(StoreState::default())),
            clock,
            life: Life::default(),
        }
    }

    fn now(&self) -> i64 {
        self.clock.now_ms() + self.state.lock().skew_ms
    }

    fn gate(&self, what: &'static str) -> CallResult<()> {
        if self.state.lock().unavailable.contains(what) {
            return Err(unanswered());
        }
        Ok(())
    }

    fn fenced(&self, fence: u64) -> CallResult<()> {
        let now = self.now();
        match &self.state.lock().tenure {
            Some((_, f, until, _)) if *f == fence && *until > now => Ok(()),
            _ => Err(refused(InternalErrorCode::LifecycleConflict, 409)),
        }
    }

    pub fn add_operation(&self, view: InternalOperationView) {
        let mut s = self.state.lock();
        s.stamp(view.operation_id);
        s.operations.insert(view.operation_id, view);
    }

    pub fn operation_view(&self, id: agentrun_identity::Uuid) -> InternalOperationView {
        self.state.lock().operations[&id].clone()
    }
}

impl StoreApi for FakeStore {
    async fn claim_tenure(&self, name: &str, claim: &ReapLeaseClaim) -> CallResult<ReapLease> {
        let now = self.now();
        let mut s = self.state.lock();
        if s.claims_fail {
            return Err(unanswered());
        }
        let until = now + claim.lease_ttl_secs as i64 * 1000;
        let gives_back = claim.release == Some(true);
        let next = match s.tenure.clone() {
            None if gives_back => return Err(refused(InternalErrorCode::LifecycleConflict, 409)),
            Some((h, f, u, o)) if gives_back => {
                let ends = if h == claim.holder { u.min(now) } else { u };
                (h, f, ends, o)
            }
            Some((h, f, u, o)) if u > now && h == claim.holder => (h, f, until.max(u), o),
            Some((h, f, u, o)) if u > now => (h, f, u, o),
            Some((_, f, _, _)) => (claim.holder.clone(), f + 1, until, now),
            None => (claim.holder.clone(), 1, until, now),
        };
        s.tenure = Some(next.clone());
        self.clock.advance(s.claim_answer_ms);
        Ok(ReapLease {
            cell_id: name.to_owned(),
            granted: next.0 == claim.holder && !gives_back,
            holder: next.0,
            fence: next.1,
            lease_until: next.2,
            observer_resumed_at: next.3,
        })
    }

    async fn node_changes(&self, after: &FeedMark, _limit: u32) -> CallResult<NodeWatchBatch> {
        self.gate("node_changes")?;
        let takes = self.state.lock().registry_takes;
        tokio::time::sleep(takes).await;
        let mut s = self.state.lock();
        // A test writes the registry whole. A changed one is answered as that of another history,
        // after which its reader reads all of it.
        let whole = after.revision == 0;
        let reset = !whole && s.registry_told != s.registry;
        if whole {
            s.registry_told = s.registry.clone();
        }
        let event = |node: &NodeRecord| NodeWatchEvent {
            revision: 1,
            node: node.clone(),
        };
        Ok(NodeWatchBatch {
            epoch: EPOCH.to_owned(),
            reset,
            requested_after: after.revision,
            current_revision: u64::from(!reset),
            more: reset,
            events: if whole {
                s.registry.iter().map(event).collect()
            } else {
                Vec::new()
            },
        })
    }

    async fn record_contacts(&self, request: &NodeContacts) -> CallResult<NodeContactsRecorded> {
        self.state.lock().contact_calls += 1;
        self.gate("record_contacts")?;
        self.fenced(request.fence)?;
        let mut state = self.state.lock();
        for contact in &request.contacts {
            state.contacts.push((request.fence, contact.clone()));
        }
        Ok(NodeContactsRecorded::default())
    }

    async fn last_contacts(&self, query: &NodeContactQuery) -> CallResult<NodeContactStates> {
        self.gate("last_contacts")?;
        let state = self.state.lock();
        let of = |instance: &NodeInstanceKey| NodeContactState {
            instance: instance.clone(),
            admitted: true,
            last_contact_at: *state
                .last_contacts
                .get(&NodeIdentity::of_key(instance))
                .unwrap_or(&T0),
        };
        Ok(NodeContactStates {
            contacts: query.instances.iter().map(of).collect(),
        })
    }

    async fn pending_operations(
        &self,
        kinds: &[OperationKind],
        after: i64,
        limit: u32,
    ) -> CallResult<OperationEventBatch> {
        self.gate("pending_operations")?;
        let s = self.state.lock();
        let stamp = |id| s.stamps.get(id).copied().unwrap_or(1);
        let mut events: Vec<(i64, OperationEvent)> = s
            .operations
            .iter()
            .map(|(id, v)| (stamp(id), v))
            .filter(|(stamp, v)| {
                *stamp > after
                    && !crate::reconcile::terminal(v.status)
                    && (kinds.is_empty() || kinds.contains(&v.kind))
            })
            .map(|(stamp, v)| {
                let event = OperationEvent {
                    global_revision: stamp.unsigned_abs(),
                    operation: v.clone(),
                };
                (stamp, event)
            })
            .collect();
        events.sort_by_key(|(stamp, event)| (*stamp, event.operation.operation_id));
        let limit = limit as usize;
        let more = events.len() > limit;
        events.truncate(limit);
        let horizon = s.stamps.values().max().copied().unwrap_or(1);
        Ok(OperationEventBatch {
            current_revision: horizon.unsigned_abs(),
            next: events.last().filter(|_| more).map(|(stamp, _)| *stamp),
            events: events.into_iter().map(|(_, event)| event).collect(),
        })
    }

    async fn expired_operations(
        &self,
        before: i64,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<ExpiredOperationPage> {
        self.gate("expired_operations")?;
        let s = self.state.lock();
        let mut expired: Vec<(String, InternalOperationView)> = s
            .operations
            .values()
            .filter(|v| !crate::reconcile::terminal(v.status))
            .filter_map(|v| {
                let deadline = v.deadline.filter(|d| *d < before)?;
                Some((format!("{deadline:020},{}", v.operation_id), v.clone()))
            })
            .filter(|(cursor, _)| after.is_none_or(|after| cursor.as_str() > after))
            .collect();
        expired.sort_by(|a, b| a.0.cmp(&b.0));
        let limit = limit as usize;
        let more = expired.len() > limit;
        expired.truncate(limit);
        Ok(ExpiredOperationPage {
            next: expired
                .last()
                .filter(|_| more)
                .map(|(cursor, _)| cursor.clone()),
            operations: expired.into_iter().map(|(_, view)| view).collect(),
        })
    }

    async fn operation(&self, id: agentrun_identity::Uuid) -> CallResult<InternalOperationView> {
        self.life.call().await;
        self.state
            .lock()
            .operations
            .get(&id)
            .cloned()
            .ok_or_else(|| refused(InternalErrorCode::NotFound, 404))
    }

    async fn update_operation(
        &self,
        id: agentrun_identity::Uuid,
        update: &OperationUpdateRequest,
    ) -> CallResult<InternalOperationView> {
        self.life.call().await;
        self.gate("update_operation")?;
        let takes = self.state.lock().update_takes;
        if !takes.is_zero() {
            tokio::time::sleep(takes).await;
        }
        let now = self.now();
        let mut s = self.state.lock();
        let lease_until = (s.leases.get(&id))
            .filter(|(h, f, _)| *h == update.holder && *f == update.lease_fence)
            .map(|(_, _, until)| *until);
        let is_ready = |artifact: &str| s.readies.iter().any(|(id, _)| id == artifact);
        let made = (s.operations.get(&id)).is_none_or(|view| {
            !agentrun_cp_rules::operation::needs_artifact(view, update)
                || (view.artifact_stage.as_ref()).is_none_or(|stage| is_ready(&stage.artifact_id))
        });
        let Some(view) = s.operations.get_mut(&id) else {
            return Err(refused(InternalErrorCode::NotFound, 404));
        };
        // The step whose answer was lost, sent again by its holder.
        if lease_until.is_some()
            && view.revision == update.expected_revision + 1
            && stands_at(view, update)
        {
            return Ok(view.clone());
        }
        if lease_until.is_none_or(|until| until <= now)
            || view.revision != update.expected_revision
            || crate::reconcile::terminal(view.status)
        {
            return Err(refused(InternalErrorCode::LifecycleConflict, 409));
        }
        if let Err(rule) = agentrun_cp_rules::operation::check_step(view, update) {
            return Err(if rule.code() == PublicCode::InvalidRequest {
                refused(InternalErrorCode::InvalidRequest, 400)
            } else {
                refused(InternalErrorCode::LifecycleConflict, 409)
            });
        }
        if update.status == OperationStatus::Completed && !made {
            return Err(refused(InternalErrorCode::LifecycleConflict, 409));
        }
        view.status = update.status;
        view.phase = update.phase;
        view.artifact_progress = update.artifact_progress.clone();
        view.sandbox_progress = update.sandbox_progress;
        view.children = update.children.clone();
        view.result = update.result.clone();
        view.error = update.error.clone();
        view.revision += 1;
        view.updated_at = now;
        let out = view.clone();
        s.updates.push(update.clone());
        s.stamp(id);
        Ok(out)
    }

    async fn fail_operation(
        &self,
        id: agentrun_identity::Uuid,
        failure: &OperationFailureRequest,
    ) -> CallResult<InternalOperationView> {
        self.life.call().await;
        let now = self.now();
        let mut s = self.state.lock();
        s.failed.push((id, failure.clone()));
        let view = s
            .operations
            .get_mut(&id)
            .ok_or_else(|| refused(InternalErrorCode::NotFound, 404))?;
        // What has ended is answered as it ended.
        if crate::reconcile::terminal(view.status) {
            return Ok(view.clone());
        }
        view.status = OperationStatus::Failed;
        view.phase = OperationPhase::Finalizing;
        view.error = Some(failure.error.clone());
        view.revision += 1;
        view.updated_at = now;
        let out = view.clone();
        s.stamp(id);
        Ok(out)
    }

    async fn lease_operation(
        &self,
        id: agentrun_identity::Uuid,
        request: &OperationLeaseRequest,
    ) -> CallResult<OperationLease> {
        self.life.call().await;
        self.gate("lease_operation")?;
        let now = self.now();
        let (next, takes) = {
            let mut s = self.state.lock();
            match s.operations.get(&id) {
                None => return Err(refused(InternalErrorCode::NotFound, 404)),
                Some(view) if crate::reconcile::terminal(view.status) => {
                    return Err(refused(InternalErrorCode::LifecycleConflict, 409));
                }
                Some(_) => {}
            }
            let until = now + request.ttl_secs as i64 * 1000;
            let next = match s.leases.get(&id).cloned() {
                Some((h, f, u)) if u > now && h != request.holder => (h, f, u),
                Some((h, f, u)) if u > now => (h, f, until.max(u)),
                Some((_, f, _)) => (request.holder.clone(), f + 1, until),
                None => (request.holder.clone(), 1, until),
            };
            s.leases.insert(id, next.clone());
            (next, s.lease_answers_take.pop_front())
        };
        if let Some(takes) = takes {
            tokio::time::sleep(takes).await;
        }
        Ok(OperationLease {
            operation_id: id,
            granted: next.0 == request.holder,
            holder: next.0,
            fence: next.1,
            lease_until: next.2,
        })
    }

    async fn pending_anchors(
        &self,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<SandboxAnchorSnapshot> {
        let s = self.state.lock();
        let anchors = s
            .pending_anchors
            .iter()
            .filter(|a| after.is_none_or(|x| id_of(a).as_str() > x))
            .take(limit as usize)
            .cloned()
            .collect();
        Ok(anchor_page(anchors, limit))
    }

    async fn retired_incarnations(&self) -> CallResult<RetiredIncarnations> {
        self.gate("retired_incarnations")?;
        let mut s = self.state.lock();
        s.retired_reads += 1;
        Ok(RetiredIncarnations {
            incarnations: s.retired.keys().map(NodeIdentity::key).collect(),
        })
    }

    async fn settle_retired(
        &self,
        node: &NodeInstanceKey,
        _cell: &str,
        _fence: u64,
        after: Option<&str>,
    ) -> CallResult<RetiredRunsSettled> {
        let mut s = self.state.lock();
        (s.settle_calls).push((node.node_id.clone(), after.map(str::to_owned)));
        let node = NodeIdentity::of_key(node);
        let page = s.retired.get_mut(&node).and_then(VecDeque::pop_front);
        let page = page.ok_or_else(|| refused(InternalErrorCode::NotFound, 404))?;
        if page.settled {
            s.retired.remove(&node);
        }
        Ok(page)
    }

    async fn replicated_anchors(
        &self,
        _node_id: &str,
        instance_uid: agentrun_identity::Uuid,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<SandboxAnchorSnapshot> {
        let mut s = self.state.lock();
        s.replicated_reads += 1;
        let anchors = s
            .replicated
            .get(&instance_uid)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|a| after.is_none_or(|x| id_of(a).as_str() > x))
            .take(limit as usize)
            .collect();
        Ok(anchor_page(anchors, limit))
    }

    async fn anchor(&self, sandbox_id: &str) -> CallResult<SandboxAnchor> {
        self.state.lock().anchor_calls += 1;
        self.state
            .lock()
            .anchors
            .get(sandbox_id)
            .cloned()
            .ok_or_else(|| refused(InternalErrorCode::NotFound, 404))
    }

    async fn put_anchor(
        &self,
        sandbox_id: &str,
        command: &AnchorCommand,
    ) -> CallResult<AnchorWrite> {
        let takes = {
            let mut s = self.state.lock();
            s.anchor_calls += 1;
            s.anchor_writes_take
        };
        if !takes.is_zero() {
            tokio::time::sleep(takes).await;
        }
        let now = self.now();
        let conflict = || refused(InternalErrorCode::LifecycleConflict, 409);
        if let AnchorCommand::DeleteAnchorCommand(d) = command
            && let Some(fence) = &d.node_fence
        {
            self.fenced(fence.reap_fence)?;
            if !anchors::is_fresh(fence.probe.probed_at, now) {
                return Err(conflict());
            }
        }
        let mut s = self.state.lock();
        let waits = |a: &SandboxAnchor| id_of(a) == sandbox_id;
        let pending = s.pending_anchors.iter().position(waits);
        let current = (s.anchors.get(sandbox_id).cloned())
            .or_else(|| pending.map(|at| s.pending_anchors[at].clone()));
        let rule = anchors::command_of(command).unwrap();
        let context = anchor::Context {
            now,
            sandbox_id: sandbox_id.to_owned(),
            tenant_id: String::new(),
            caller_bears_tag: true,
            caller_withdrawn: false,
            owner_withdrawn: false,
            handoff: false,
        };
        let next = match anchor::apply(current.as_ref(), &rule, &context) {
            Ok(anchor::Decision::Write(next)) => next,
            Ok(anchor::Decision::Replay) => current.clone(),
            Err(anchor::Refused::Superseded | anchor::Refused::Stale) => {
                return Err(refused(InternalErrorCode::AnchorSuperseded, 409));
            }
            Err(anchor::Refused::Deleted) => return Err(refused(InternalErrorCode::Gone, 410)),
            Err(_) => return Err(conflict()),
        };
        let written = (sandbox_id.to_owned(), command.clone());
        s.anchor_writes.push(written);
        let next = next.expect("a command leaves an anchor");
        if let Some(at) = pending
            && !matches!(&next, SandboxAnchor::ActiveAnchor(a) if a.pending.is_some())
        {
            s.pending_anchors.remove(at);
        }
        s.anchors.insert(sandbox_id.to_owned(), next.clone());
        Ok(AnchorWrite {
            anchor: next,
            replaced: current,
        })
    }

    async fn archived_counts(&self) -> CallResult<ArchivedAnchorCounts> {
        self.gate("archived_counts")?;
        let takes = self.state.lock().archived_counts_take;
        tokio::time::sleep(takes).await;
        Ok(ArchivedAnchorCounts {
            tenants: self.state.lock().archived_counts.clone(),
        })
    }

    async fn anchor_states(&self, query: &AnchorStateQuery) -> CallResult<AnchorStates> {
        self.gate("anchor_states")?;
        let mut s = self.state.lock();
        s.anchor_calls += 1;
        let has = |id: &String| query.sandbox_ids.contains(id);
        Ok(AnchorStates {
            archived: s
                .anchor_states
                .archived
                .iter()
                .filter(|i| has(i))
                .cloned()
                .collect(),
            ended: s
                .anchor_states
                .ended
                .iter()
                .filter(|i| has(i))
                .cloned()
                .collect(),
        })
    }

    async fn prune(&self, request: &AnchorPruneRequest) -> CallResult<AnchorPruneAnswer> {
        let takes = self.state.lock().prunes_take;
        if !takes.is_zero() {
            tokio::time::sleep(takes).await;
        }
        let mut s = self.state.lock();
        s.prunes += 1;
        let pruned = if s.prune_answers.is_empty() {
            0
        } else {
            s.prune_answers.remove(0)
        };
        let more = pruned >= u64::from(request.limit);
        Ok(AnchorPruneAnswer { pruned, more })
    }

    async fn expire_disk_versions(
        &self,
        request: &DiskVersionExpiryRequest,
    ) -> CallResult<DiskVersionExpiryAnswer> {
        let takes = {
            let mut s = self.state.lock();
            s.expiries.push(request.clone());
            s.expiries_take
        };
        if !takes.is_zero() {
            tokio::time::sleep(takes).await;
        }
        let mut s = self.state.lock();
        if s.expiry_answers.is_empty() {
            return Ok(DiskVersionExpiryAnswer::new(0, 0));
        }
        Ok(s.expiry_answers.remove(0))
    }

    async fn handoffs(&self, after: Option<&str>, limit: u32) -> CallResult<HandoffRecoveryPage> {
        self.gate("handoffs")?;
        let s = self.state.lock();
        let mut recoveries: Vec<HandoffRecovery> = (s.handoffs.iter())
            .filter(|h| after.is_none_or(|after| h.sandbox_id.as_str() > after))
            .cloned()
            .collect();
        recoveries.sort_by(|a, b| a.sandbox_id.cmp(&b.sandbox_id));
        let more = recoveries.len() > limit as usize;
        recoveries.truncate(limit as usize);
        let next = recoveries.last().filter(|_| more);
        Ok(HandoffRecoveryPage {
            next: next.map(|h| h.sandbox_id.clone()),
            recoveries,
        })
    }

    async fn evacuations(&self, _after: Option<&str>, _limit: u32) -> CallResult<EvacuationPage> {
        Ok(EvacuationPage {
            evacuations: self.state.lock().evacuations.clone(),
            next: None,
        })
    }

    async fn evacuation_progress(
        &self,
        node_id: &str,
        progress: &EvacuationProgress,
    ) -> CallResult<Evacuation> {
        self.gate("evacuation_progress")?;
        self.state
            .lock()
            .progress
            .push((node_id.to_owned(), progress.clone()));
        Ok(Evacuation::default())
    }

    async fn notices(&self, after: u64, limit: u32) -> CallResult<NodeNoticePage> {
        let s = self.state.lock();
        let notices: Vec<NodeNotice> = s
            .notices
            .iter()
            .filter(|n| n.notice_id > after && !s.forgotten.contains(&n.notice_id))
            .take(limit as usize)
            .cloned()
            .collect();
        let full = notices.len() >= limit as usize;
        let next = notices.last().filter(|_| full).map(|n| n.notice_id);
        Ok(NodeNoticePage { notices, next })
    }

    async fn owe_notices(&self, batch: &NodeNoticeBatch) -> CallResult<()> {
        self.life.call().await;
        self.state.lock().owed.extend(batch.notices.iter().cloned());
        Ok(())
    }

    async fn forget_notice(&self, notice: &NodeNotice) -> CallResult<()> {
        self.state.lock().forgotten.push(notice.notice_id);
        Ok(())
    }

    async fn artifact(&self, _artifact_id: &str) -> CallResult<InternalArtifactRecord> {
        self.life.call().await;
        Ok(self.state.lock().ready_record.clone())
    }

    async fn seal_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactSealRequest,
    ) -> CallResult<InternalArtifactRecord> {
        self.life.call().await;
        let mut s = self.state.lock();
        s.seals.push((artifact_id.to_owned(), request.clone()));
        if let Some(message) = &s.seal_conflict {
            return Err(CallError::refused(
                "seal an artifact",
                409,
                InternalErrorCode::LifecycleConflict,
                message,
            ));
        }
        Ok(InternalArtifactRecord::default())
    }

    async fn ready_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactReadyRequest,
    ) -> CallResult<ArtifactReadyAnswer> {
        self.life.call().await;
        let mut s = self.state.lock();
        s.readies.push((artifact_id.to_owned(), request.clone()));
        if let Some(message) = &s.ready_conflict {
            return Err(CallError::refused(
                "ready an artifact",
                409,
                InternalErrorCode::LifecycleConflict,
                message,
            ));
        }
        if let Some(stale) = s.ready_stale.pop() {
            return Ok(ArtifactReadyAnswer {
                outcome: ArtifactReadyOutcome::StaleCopies,
                record: None,
                stale: Some(stale),
            });
        }
        let record = Some(s.ready_record.clone());
        Ok(ArtifactReadyAnswer::new(
            ArtifactReadyOutcome::Ready,
            record,
        ))
    }

    async fn distributed_templates(&self) -> CallResult<StoreDistributedTemplates> {
        self.gate("distributed_templates")?;
        let mut s = self.state.lock();
        s.distributed_reads += 1;
        Ok(StoreDistributedTemplates {
            templates: s.distributed.clone(),
            left_out: s.left_out,
        })
    }

    async fn record_startup(
        &self,
        record: &StoreTemplateStartupRecord,
    ) -> CallResult<StoreTemplateRecord> {
        self.life.call().await;
        let mut s = self.state.lock();
        s.startups.push(record.clone());
        match s.startup_refused {
            Some((code, status)) => Err(refused(code, status)),
            None => Ok(StoreTemplateRecord {
                artifact_id: record.template.clone(),
                owner: record.owner.clone(),
                name: "python".to_owned(),
                version: 4,
                ..StoreTemplateRecord::default()
            }),
        }
    }

    async fn register_template(
        &self,
        registration: &StoreTemplateRegistration,
    ) -> CallResult<StoreTemplateRecord> {
        self.life.call().await;
        let mut s = self.state.lock();
        if let Some((code, status)) = s.registration_refused {
            return Err(refused(code, status));
        }
        let made = s.registrations.iter();
        let made = { made }.position(|r| r.artifact_id == registration.artifact_id);
        let version = made.unwrap_or(s.registrations.len()) + 1;
        s.registrations.push(registration.clone());
        let artifact_id = s.registered_as.clone();
        Ok(StoreTemplateRecord {
            artifact_id: artifact_id.unwrap_or_else(|| registration.artifact_id.clone()),
            owner: registration.owner.clone(),
            name: registration.name.clone(),
            version: version as u64,
            created: made.is_none(),
            ..StoreTemplateRecord::default()
        })
    }

    async fn pushed_toolkits(&self) -> CallResult<PushedToolkits> {
        self.gate("pushed_toolkits")?;
        Ok(PushedToolkits {
            toolkits: self.state.lock().toolkits.clone(),
        })
    }

    async fn toolkit_ready(
        &self,
        artifact_id: &str,
        request: &ToolkitReadyRequest,
    ) -> CallResult<StoreToolkit> {
        self.life.call().await;
        let mut state = self.state.lock();
        if let Some(view) = state.operations.get_mut(&request.operation_id) {
            view.status = OperationStatus::Completed;
        }
        state
            .toolkit_ready
            .push((artifact_id.to_owned(), request.clone()));
        Ok(StoreToolkit::default())
    }

    async fn tools_releases(&self) -> CallResult<ToolsReleases> {
        Ok(ToolsReleases {
            releases: self.state.lock().releases.clone(),
        })
    }

    async fn policy_snapshot(&self, held: Option<&FeedMark>) -> CallResult<PolicyRead> {
        self.gate("policy_snapshot")?;
        let s = self.state.lock();
        if held.is_some_and(|held| held.revision == s.policy.revision) {
            return Ok(PolicyRead::Unchanged {
                template_generation: s.policy.template_generation,
            });
        }
        Ok(PolicyRead::Changed(Box::new(s.policy.clone())))
    }

    async fn put_warm_failure(
        &self,
        tenant_id: &str,
        profile_id: &str,
        record: &StoreWarmFailureRecord,
    ) -> CallResult<StoreWarmProfile> {
        self.state.lock().warm_failures.push((
            tenant_id.to_owned(),
            profile_id.to_owned(),
            record.clone(),
        ));
        Ok(StoreWarmProfile {
            tenant_id: tenant_id.to_owned(),
            id: profile_id.to_owned(),
            last_failure: record.failure.clone(),
            updated_at: self.clock.now_ms(),
            ..StoreWarmProfile::default()
        })
    }
}

/// Whether `update` is the step that brought the operation where it stands.
fn stands_at(view: &InternalOperationView, update: &OperationUpdateRequest) -> bool {
    view.status == update.status
        && view.phase == update.phase
        && view.artifact_progress == update.artifact_progress
        && view.sandbox_progress == update.sandbox_progress
        && view.children == update.children
        && view.result == update.result
        && view.error == update.error
}

fn anchor_page(anchors: Vec<SandboxAnchor>, limit: u32) -> SandboxAnchorSnapshot {
    let full = anchors.len() >= limit as usize;
    let next = anchors.last().filter(|_| full).map(id_of);
    SandboxAnchorSnapshot { anchors, next }
}

pub fn id_of(a: &SandboxAnchor) -> String {
    match a {
        SandboxAnchor::ActiveAnchor(a) => a.sandbox_id.clone(),
        SandboxAnchor::ArchivedAnchor(a) => a.sandbox_id.clone(),
        SandboxAnchor::DeletedAnchor(a) => a.sandbox_id.clone(),
    }
}

#[derive(Debug, Default)]
pub struct NodesState {
    /// The nodes that no token is held for.
    pub without_token: BTreeSet<String>,
    /// The nodes that answer nothing.
    pub silent: BTreeSet<String>,
    /// How long the child of a slot takes to start.
    pub materialize_takes: BTreeMap<u32, Duration>,
    /// How many answers of a slot are lost after the child started.
    pub answers_lost: BTreeMap<u32, usize>,
    /// The children that run, by their ID.
    pub children: BTreeSet<String>,
    /// The children being started at each node now, and the most at one time.
    pub starting: BTreeMap<String, (usize, usize)>,
    /// How long a node takes to answer a push, a question about a restore or a notice.
    pub answers_take: BTreeMap<String, Duration>,
    /// The questions about restores that each node was asked.
    pub asked: BTreeMap<String, usize>,
    /// The pushes that a node took, and where each one's body lies.
    pub pushes: Vec<(String, TemplateTargetPush)>,
    pub push_bodies: Vec<usize>,
    pub push_fails: BTreeSet<String>,
    /// The nodes that take the next push and whose answer is lost.
    pub push_answers_lost: BTreeSet<String>,
    /// The push that each node holds.
    pub targets: BTreeMap<String, TemplateTargetPush>,
    pub restore_status: BTreeMap<String, NodeRestoreState>,
    pub fence_answer: BTreeMap<String, NodeRestoreFenceOutcome>,
    /// The sandboxes whose fence has no answer.
    pub fence_fails: BTreeSet<String>,
    pub fences: Vec<String>,
    pub releases: Vec<(String, String)>,
    pub release_fails: bool,
    pub cancels: Vec<(String, String)>,
    pub cancel_answer: BTreeMap<String, Option<NodeCancelCreateOutcome>>,
    pub dispositions: BTreeMap<agentrun_identity::Uuid, NodeOperationDisposition>,
    /// What comes of a startup build or a template's publication once a node is sent it.
    pub made: Option<NodeOperationDisposition>,
    pub disposition_reads: usize,
    /// How many reads of a disposition panic.
    pub disposition_panics: usize,
    pub fork_sources: Vec<String>,
    /// How long a capture runs; none, and nobody hears of it.
    pub captures_take: Option<Duration>,
    /// When each capture ends.
    pub captures: BTreeMap<agentrun_identity::Uuid, tokio::time::Instant>,
    pub prepares: Vec<NodeTemplatePrepareRequest>,
    /// What a startup build is refused with, where it is.
    pub prepare_refused: Option<(InternalErrorCode, u16)>,
    pub publish_refused: Option<(InternalErrorCode, u16)>,
    pub publishes: Vec<(String, NodeTemplatePublishRequest)>,
    pub materialize: BTreeMap<(String, u32), Vec<CallResult<NodeMaterializeResult>>>,
    pub materialized: Vec<(String, NodeMaterializeRequest)>,
    pub publication: Option<NodePublicationStatus>,
    pub publications: Vec<(String, NodePublicationRequest)>,
    /// The artifacts the node was told are ready.
    pub readied: Vec<String>,
    pub toolkit_build: Option<CallResult<NodeToolkitBuild>>,
    /// Every toolkit build sent, by node.
    pub toolkit_sends: Vec<(String, NodeToolkitBuildRequest)>,
    /// What comes of a toolkit build once a node is sent it.
    pub toolkit_made: Option<NodeToolkitBuild>,
    /// How a sent toolkit build is answered; none answers it `building`.
    pub toolkit_send: Option<CallResult<NodeToolkitBuild>>,
}

/// Scripted nodes.
#[derive(Clone, Debug, Default)]
pub struct FakeNodes {
    pub state: Arc<Mutex<NodesState>>,
    life: Life,
}

/// What a node says of a fork source: its checkpoint and its record, or that it still captures.
pub fn capture(sealed: bool) -> NodeOperationDisposition {
    if !sealed {
        return NodeOperationDisposition {
            disposition: Disposition::Indeterminate,
            phase: NodeOperationPhase::Checkpointing,
            ..NodeOperationDisposition::default()
        };
    }
    NodeOperationDisposition {
        disposition: Disposition::Applied,
        phase: NodeOperationPhase::Applied,
        fork_source_sealed: Some(NodeForkSourceSealed {
            sandbox_id: "parent".to_owned(),
            artifact: SealedArtifactDescriptor {
                artifact_id: "fork-ck".to_owned(),
                ..SealedArtifactDescriptor::default()
            },
            ..NodeForkSourceSealed::default()
        }),
        sandbox: Some(NodeSandboxRecord::default()),
        ..NodeOperationDisposition::default()
    }
}

impl FakeNodes {
    async fn takes(&self, node: &NodeTarget) {
        let takes = self.state.lock().answers_take.get(&node.node_id).copied();
        if let Some(takes) = takes {
            tokio::time::sleep(takes).await;
        }
    }

    fn answers(&self, node: &NodeTarget) -> CallResult<()> {
        if self.state.lock().silent.contains(&node.node_id) {
            return Err(unanswered());
        }
        Ok(())
    }
}

impl NodeApi for FakeNodes {
    fn holds_token(&self, node_id: &str) -> bool {
        !self.state.lock().without_token.contains(node_id)
    }

    async fn push_targets(
        &self,
        node: &NodeTarget,
        push: &EncodedPush,
    ) -> CallResult<TemplateTargetAck> {
        self.takes(node).await;
        let body = push.body.as_ptr() as usize;
        let push: TemplateTargetPush = serde_json::from_slice(&push.body).unwrap();
        let mut s = self.state.lock();
        if s.push_fails.contains(&node.node_id) {
            return Err(unanswered());
        }
        // As a node does: a push advances, or is the one it holds.
        let advances = s.targets.get(&node.node_id).is_none_or(|held| {
            (push.fence, push.revision) > (held.fence, held.revision) || *held == push
        });
        if !advances {
            return Err(refused(InternalErrorCode::LifecycleConflict, 409));
        }
        s.targets.insert(node.node_id.clone(), push.clone());
        s.pushes.push((node.node_id.clone(), push.clone()));
        s.push_bodies.push(body);
        if s.push_answers_lost.remove(&node.node_id) {
            return Err(unanswered());
        }
        Ok(TemplateTargetAck {
            accepted_fence: push.fence,
            accepted_revision: push.revision,
            refused: Vec::new(),
        })
    }

    async fn restore_status(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        _a: &NodeRestoreAttempt,
    ) -> CallResult<NodeRestoreStatus> {
        *(self.state.lock().asked)
            .entry(node.node_id.clone())
            .or_default() += 1;
        self.takes(node).await;
        match self.state.lock().restore_status.get(sandbox_id) {
            Some(state) => Ok(NodeRestoreStatus {
                state: *state,
                ready: None,
            }),
            None => Err(unanswered()),
        }
    }

    async fn fence_restore(
        &self,
        _node: &NodeTarget,
        sandbox_id: &str,
        _f: &NodeRestoreFence,
    ) -> CallResult<NodeRestoreFenceAnswer> {
        let mut s = self.state.lock();
        s.fences.push(sandbox_id.to_owned());
        if s.fence_fails.contains(sandbox_id) {
            return Err(unanswered());
        }
        let outcome = s
            .fence_answer
            .get(sandbox_id)
            .copied()
            .unwrap_or(NodeRestoreFenceOutcome::Fenced);
        Ok(NodeRestoreFenceAnswer {
            outcome,
            ready: None,
        })
    }

    async fn release_artifact(
        &self,
        node: &NodeTarget,
        artifact_id: &str,
        _r: &NodeArtifactReleaseRequest,
    ) -> CallResult<NodeArtifactReleaseResult> {
        self.life.call().await;
        self.takes(node).await;
        self.answers(node)?;
        let mut s = self.state.lock();
        if s.release_fails {
            return Err(unanswered());
        }
        s.releases
            .push((node.node_id.clone(), artifact_id.to_owned()));
        Ok(NodeArtifactReleaseResult {
            artifact_id: artifact_id.to_owned(),
            dropped: true,
        })
    }

    async fn cancel_create(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        _r: &NodeCancelCreateRequest,
    ) -> CallResult<NodeCancelCreateAnswer> {
        self.life.call().await;
        self.answers(node)?;
        let mut s = self.state.lock();
        s.cancels
            .push((node.node_id.clone(), sandbox_id.to_owned()));
        match s.cancel_answer.get(sandbox_id).copied() {
            Some(None) => Err(unanswered()),
            Some(Some(outcome)) => Ok(NodeCancelCreateAnswer {
                outcome,
                sandbox: None,
            }),
            None => Ok(NodeCancelCreateAnswer {
                outcome: NodeCancelCreateOutcome::Ended,
                sandbox: None,
            }),
        }
    }

    async fn fork_source(
        &self,
        node: &NodeTarget,
        sandbox_id: &str,
        request: &NodeForkSourceRequest,
    ) -> CallResult<NodeOperationAccepted> {
        self.life.call().await;
        self.answers(node)?;
        let mut s = self.state.lock();
        s.fork_sources.push(sandbox_id.to_owned());
        if let Some(takes) = s.captures_take {
            let ends = tokio::time::Instant::now() + takes;
            // Asked again, it goes on with the capture that runs.
            s.captures
                .entry(request.mutation.operation_id)
                .or_insert(ends);
        }
        Ok(NodeOperationAccepted::default())
    }

    async fn prepare_startup(
        &self,
        _node: &NodeTarget,
        request: &NodeTemplatePrepareRequest,
    ) -> CallResult<NodeOperationAccepted> {
        self.life.call().await;
        let mut state = self.state.lock();
        state.prepares.push(request.clone());
        if let Some((code, status)) = state.prepare_refused {
            return Err(refused(code, status));
        }
        if let Some(made) = state.made.clone() {
            state
                .dispositions
                .insert(request.mutation.operation_id, made);
        }
        Ok(NodeOperationAccepted::default())
    }

    async fn publish_template(
        &self,
        _node: &NodeTarget,
        sandbox_id: &str,
        request: &NodeTemplatePublishRequest,
    ) -> CallResult<NodeOperationAccepted> {
        self.life.call().await;
        let mut state = self.state.lock();
        state
            .publishes
            .push((sandbox_id.to_owned(), request.clone()));
        if let Some((code, status)) = state.publish_refused {
            return Err(refused(code, status));
        }
        if let Some(made) = state.made.clone() {
            state
                .dispositions
                .insert(request.mutation.operation_id, made);
        }
        Ok(NodeOperationAccepted::default())
    }

    async fn disposition(
        &self,
        node: &NodeTarget,
        operation_id: agentrun_identity::Uuid,
    ) -> CallResult<NodeOperationDisposition> {
        self.life.call().await;
        let panics = {
            let mut s = self.state.lock();
            s.disposition_reads += 1;
            std::mem::take(&mut s.disposition_panics) > 0
        };
        assert!(!panics, "a pass panics where the test wants it");
        self.answers(node)?;
        let s = self.state.lock();
        if let Some(ends) = s.captures.get(&operation_id) {
            let sealed = *ends <= tokio::time::Instant::now();
            return Ok(capture(sealed));
        }
        let known = s.dispositions.get(&operation_id).cloned();
        known.ok_or_else(|| refused(InternalErrorCode::NotFound, 404))
    }

    async fn materialize(
        &self,
        node: &NodeTarget,
        request: &NodeMaterializeRequest,
    ) -> CallResult<NodeMaterializeResult> {
        self.life.call().await;
        let takes = {
            let mut s = self.state.lock();
            s.materialized.push((node.node_id.clone(), request.clone()));
            let (now, most) = s.starting.entry(node.node_id.clone()).or_default();
            *now += 1;
            *most = (*most).max(*now);
            s.materialize_takes.get(&request.slot).copied()
        };
        if let Some(takes) = takes {
            tokio::time::sleep(takes).await;
        }
        if let Some((now, _)) = self.state.lock().starting.get_mut(&node.node_id) {
            *now -= 1;
        }
        self.answers(node)?;
        let mut s = self.state.lock();
        let key = (node.node_id.clone(), request.slot);
        if let Some(script) = s.materialize.get_mut(&key)
            && !script.is_empty()
        {
            return script.remove(0);
        }
        s.children.insert(request.sandbox_id.clone());
        if let Some(lost) = s.answers_lost.get_mut(&request.slot)
            && *lost > 0
        {
            *lost -= 1;
            return Err(unanswered());
        }
        Ok(NodeMaterializeResult {
            outcome: NodeMaterializeOutcome::Ready,
            slot: request.slot,
            sandbox: None,
            error: None,
        })
    }

    async fn start_publication(
        &self,
        node: &NodeTarget,
        artifact_id: &str,
        request: &NodePublicationRequest,
    ) -> CallResult<NodePublicationStatus> {
        self.life.call().await;
        self.answers(node)?;
        let mut s = self.state.lock();
        if request.ready == Some(true) {
            s.readied.push(artifact_id.to_owned());
        } else {
            s.publications
                .push((artifact_id.to_owned(), request.clone()));
        }
        s.publication.clone().ok_or_else(unanswered)
    }

    async fn publication(
        &self,
        _node: &NodeTarget,
        _artifact_id: &str,
    ) -> CallResult<NodePublicationStatus> {
        self.life.call().await;
        self.state.lock().publication.clone().ok_or_else(unanswered)
    }

    async fn toolkit_build(
        &self,
        _node: &NodeTarget,
        _operation_id: agentrun_identity::Uuid,
    ) -> CallResult<NodeToolkitBuild> {
        self.life.call().await;
        match &self.state.lock().toolkit_build {
            Some(Ok(b)) => Ok(b.clone()),
            Some(Err(e)) if e.is(InternalErrorCode::NotFound) => {
                Err(refused(InternalErrorCode::NotFound, 404))
            }
            _ => Err(unanswered()),
        }
    }

    async fn send_toolkit_build(
        &self,
        node: &NodeTarget,
        request: &NodeToolkitBuildRequest,
    ) -> CallResult<NodeToolkitBuild> {
        self.life.call().await;
        let mut s = self.state.lock();
        s.toolkit_sends
            .push((node.node_id.clone(), request.clone()));
        if let Some(made) = s.toolkit_made.clone() {
            s.toolkit_build = Some(Ok(made));
        }
        match &s.toolkit_send {
            None => Ok(NodeToolkitBuild::new(
                request.operation_id,
                agentrun_internal_api::models::NodeToolkitBuildState::Building,
            )),
            Some(Ok(b)) => Ok(b.clone()),
            Some(Err(e)) => match (e.code(), e.status()) {
                (Some(code), Some(status)) => Err(refused(code, status)),
                _ => Err(unanswered()),
            },
        }
    }
}

#[derive(Debug, Default)]
pub struct ApiState {
    pub resolutions: BTreeMap<String, WarmResolution>,
    /// The tenants asked about, with the servers they were pinned to.
    pub resolves: Vec<(String, u64)>,
    pub creates: Vec<WarmCreateRequest>,
    /// The sandboxes the creates made, each with its tenant and key.
    pub made: Vec<(String, String, String)>,
    pub create_error: Option<(InternalErrorCode, u16)>,
    pub create_unknown: bool,
    /// How the next creates of a warm key are answered, before the settings above.
    pub create_answers: BTreeMap<String, VecDeque<CallResult<WarmCreated>>>,
    /// The tags of the nodes that take creates, in turn.
    pub makers: Vec<agentrun_identity::NodeTag>,
    /// How long a create of a tenant takes, and any other warm call.
    pub creates_take: BTreeMap<String, Duration>,
    pub warm_calls_take: Duration,
    pub listed: BTreeMap<String, Vec<WarmStockListed>>,
    /// A node did not answer: every list says that it is not whole.
    pub list_truncated: bool,
    pub lists: usize,
    pub kills: Vec<WarmStockKillRequest>,
    /// What a kill of a sandbox comes to, where it does not end it.
    pub kill_outcomes: BTreeMap<String, WarmStockKillOutcome>,
    /// The warm calls that run now and the most that ran at once: resolves, lists, all but
    /// resolves.
    pub in_flight: [(usize, usize); 3],
    /// Every warm call that was sent, with when.
    pub warm_calls: Vec<(&'static str, String, tokio::time::Instant)>,
    pub advanced: Vec<agentrun_identity::Uuid>,
    /// The migrations whose advance gets no answer.
    pub advance_fails: BTreeSet<agentrun_identity::Uuid>,
    /// The sandboxes whose restore was asked for.
    pub recovered: Vec<String>,
    /// What each API server says of when it heard a node, by the node: none answers for a server
    /// that is down. A node it does not name, it never heard.
    pub heard: Vec<Option<BTreeMap<String, u64>>>,
    /// The nodes the API servers were asked about, call by call.
    pub heard_asked: Vec<Vec<String>>,
    /// What a restore of a sandbox is refused with.
    pub recover_refused: BTreeMap<String, InternalErrorCode>,
    /// How long an API server takes to answer about a restore or a migration.
    pub answers_take: Duration,
    /// What the start of a migration is refused with.
    pub migrate_refused: Option<InternalErrorCode>,
    /// How the next starts of a migration of a sandbox are answered, before the setting above.
    pub migrate_answers: BTreeMap<String, VecDeque<CallResult<MigrationView>>>,
    pub migrations: BTreeMap<agentrun_identity::Uuid, MigrationView>,
    pub started: Vec<(MigrationRequest, String)>,
}

/// Scripted API servers.
#[derive(Clone, Debug, Default)]
pub struct FakeApi {
    pub state: Arc<Mutex<ApiState>>,
}

fn source_template(source: &WarmSource) -> String {
    match source {
        WarmSource::BootStart(b) => b.template.clone(),
        WarmSource::WarmRestoreStart(r) => r.template.clone(),
    }
}

impl FakeApi {
    async fn takes(&self) {
        let takes = self.state.lock().answers_take;
        if !takes.is_zero() {
            tokio::time::sleep(takes).await;
        }
    }
}

/// Counts a call while it runs, also where it is dropped.
struct InFlight(Arc<Mutex<ApiState>>, &'static [usize]);

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut s = self.0.lock();
        for at in self.1 {
            s.in_flight[*at].0 -= 1;
        }
    }
}

impl FakeApi {
    async fn warm_call(&self, what: &'static str, tenant: &str, counts: &'static [usize]) {
        let takes = {
            let mut s = self.state.lock();
            for at in counts {
                let (now, most) = s.in_flight[*at];
                s.in_flight[*at] = (now + 1, most.max(now + 1));
            }
            let now = tokio::time::Instant::now();
            s.warm_calls.push((what, tenant.to_owned(), now));
            match what {
                "create" => s.creates_take.get(tenant).copied().unwrap_or_default(),
                _ => s.warm_calls_take,
            }
        };
        let _running = InFlight(Arc::clone(&self.state), counts);
        if !takes.is_zero() {
            tokio::time::sleep(takes).await;
        }
    }
}

impl WarmApi for FakeApi {
    async fn resolve(&self, request: &WarmResolveRequest, pin: u64) -> CallResult<WarmResolution> {
        let tenant = request.tenant_id.clone();
        self.state.lock().resolves.push((tenant, pin));
        self.warm_call("resolve", &request.tenant_id, &[0]).await;
        self.state
            .lock()
            .resolutions
            .get(&source_template(&request.source))
            .cloned()
            .ok_or_else(unanswered)
    }

    async fn create(&self, request: &WarmCreateRequest) -> CallResult<WarmCreated> {
        let nth = {
            let mut s = self.state.lock();
            s.creates.push(request.clone());
            s.creates.len()
        };
        self.warm_call("create", &request.tenant_id, &[2]).await;
        let mut s = self.state.lock();
        let script = s.create_answers.get_mut(&request.key);
        if let Some(answer) = script.and_then(VecDeque::pop_front) {
            return answer;
        }
        if s.create_unknown {
            return Err(unanswered());
        }
        if let Some((code, status)) = s.create_error {
            return Err(refused(code, status));
        }
        let sandbox_id = match s.makers.get(nth % s.makers.len().max(1)) {
            None => format!("created-{nth}"),
            Some(maker) => SandboxId::create_attempt(
                TenantId::parse(&request.tenant_id).expect("a tenant"),
                OperationId::from_uuid(request.operation_id),
                InstanceId::from_uuid(agentrun_identity::Uuid::from_bytes([7; 16])),
                *maker,
            )
            .to_string(),
        };
        s.made.push((
            sandbox_id.clone(),
            request.tenant_id.clone(),
            request.key.clone(),
        ));
        Ok(WarmCreated { sandbox_id })
    }

    async fn list(&self, request: &WarmStockListRequest) -> CallResult<WarmStockList> {
        self.warm_call("list", &request.tenant_id, &[1, 2]).await;
        let mut s = self.state.lock();
        s.lists += 1;
        Ok(WarmStockList {
            sandboxes: s.listed.get(&request.key).cloned().unwrap_or_default(),
            truncated: s.list_truncated,
        })
    }

    async fn kill(&self, request: &WarmStockKillRequest) -> CallResult<WarmStockKilled> {
        self.warm_call("kill", &request.tenant_id, &[2]).await;
        let mut s = self.state.lock();
        s.kills.push(request.clone());
        let outcome = |id: &String| s.kill_outcomes.get(id).copied();
        let results = request.sandbox_ids.iter().map(|id| WarmStockKillResult {
            sandbox_id: id.clone(),
            outcome: outcome(id).unwrap_or(WarmStockKillOutcome::Killed),
        });
        Ok(WarmStockKilled {
            results: results.collect(),
        })
    }
}

impl MigratorApi for FakeApi {
    async fn advance(&self, migration_id: agentrun_identity::Uuid) -> CallResult<MigrationView> {
        self.state.lock().advanced.push(migration_id);
        self.takes().await;
        if self.state.lock().advance_fails.contains(&migration_id) {
            return Err(unanswered());
        }
        Ok(MigrationView::default())
    }

    async fn migrate(&self, request: &MigrationRequest, key: &str) -> CallResult<MigrationView> {
        let mut s = self.state.lock();
        s.started.push((request.clone(), key.to_owned()));
        let script = s.migrate_answers.get_mut(&request.sandbox_id);
        if let Some(answer) = script.and_then(VecDeque::pop_front) {
            if let Ok(view) = &answer {
                s.migrations.insert(view.migration_id, view.clone());
            }
            return answer;
        }
        if let Some(code) = s.migrate_refused {
            return Err(retryable(code));
        }
        let id =
            agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1000 + s.started.len() as u128));
        let view = MigrationView {
            migration_id: id,
            sandbox_id: request.sandbox_id.clone(),
            status: OperationStatus::Running,
            ..MigrationView::default()
        };
        s.migrations.insert(id, view.clone());
        Ok(view)
    }

    async fn migration(&self, migration_id: agentrun_identity::Uuid) -> CallResult<MigrationView> {
        self.state
            .lock()
            .migrations
            .get(&migration_id)
            .cloned()
            .ok_or_else(|| refused(InternalErrorCode::NotFound, 404))
    }

    async fn recover(&self, sandbox_id: &str) -> CallResult<()> {
        self.state.lock().recovered.push(sandbox_id.to_owned());
        self.takes().await;
        match self.state.lock().recover_refused.get(sandbox_id) {
            Some(code) => Err(retryable(*code)),
            None => Ok(()),
        }
    }

    async fn heard(
        &self,
        query: &NodeContactQuery,
        _within: Duration,
    ) -> Vec<CallResult<NodesHeard>> {
        let mut s = self.state.lock();
        let names = query.instances.iter().map(|node| node.node_id.clone());
        s.heard_asked.push(names.collect());
        let answer = |heard: &Option<BTreeMap<String, u64>>| {
            let heard = heard.as_ref();
            let heard =
                heard.ok_or_else(|| CallError::transport("ask who heard a node", "down"))?;
            let nodes = query.instances.iter().map(|instance| NodeHeard {
                instance: instance.clone(),
                silent_ms: heard.get(&instance.node_id).copied(),
            });
            Ok(NodesHeard {
                nodes: nodes.collect(),
            })
        };
        s.heard.iter().map(answer).collect()
    }
}

#[derive(Debug, Default)]
pub struct FactsState {
    pub views: Vec<NodeView>,
    pub probes: BTreeMap<NodeIdentity, Probe>,
    /// What a dial of a node finds; nothing can be dialled where it is not named.
    pub dials: BTreeMap<NodeIdentity, Dialled>,
    /// When a frame of a node came, as a tombstone's last look sees it.
    pub heard: BTreeMap<NodeIdentity, i64>,
    pub probed: Vec<NodeIdentity>,
    pub watched: Vec<NodeIdentity>,
    pub released: usize,
}

/// A fact view a test sets.
#[derive(Clone, Debug, Default)]
pub struct FakeFacts {
    pub state: Arc<Mutex<FactsState>>,
}

impl FactView for FakeFacts {
    fn watch(&self, nodes: &[NodeRecord]) {
        self.state.lock().watched = nodes.iter().map(NodeIdentity::of).collect();
    }

    fn views(&self) -> Vec<NodeView> {
        self.state.lock().views.clone()
    }

    async fn probe(&self, node: &NodeIdentity, _timeout: Duration) -> Probe {
        let mut s = self.state.lock();
        s.probed.push(node.clone());
        s.probes.get(node).copied().unwrap_or(Probe::NoStream)
    }

    async fn dial(&self, node: &NodeRecord, _within: Duration) -> Dialled {
        let found = self
            .state
            .lock()
            .dials
            .get(&NodeIdentity::of(node))
            .copied();
        found.unwrap_or(Dialled::Unknown)
    }

    fn heard_at(&self, node: &NodeIdentity) -> Option<i64> {
        self.state.lock().heard.get(node).copied()
    }

    fn release(&self) {
        self.state.lock().released += 1;
    }
}

/// The fakes' ports.
#[derive(Debug)]
pub struct Fake;

impl Ports for Fake {
    type Store = FakeStore;
    type Nodes = FakeNodes;
    type Warm = FakeApi;
    type Migrator = FakeApi;
    type Facts = FakeFacts;
    type Quota = QuotaCounter<MemoryBackend>;
    type Derived = MemoryBackend;
}

/// Everything a test reaches.
pub struct Rig {
    pub clock: Arc<ManualClock>,
    pub store: FakeStore,
    pub nodes: FakeNodes,
    pub api: FakeApi,
    pub facts: FakeFacts,
    pub quota: QuotaCounter<MemoryBackend>,
    pub backend: Arc<MemoryBackend>,
    pub ctx: Arc<Context<Fake>>,
}

impl Rig {
    pub fn new() -> Self {
        Rig::with(Settings::default())
    }

    pub fn with(settings: Settings) -> Self {
        let seal = agentrun_internal_api::seal::SealKeys::default();
        Rig::build(settings, seal, ManualClock::new())
    }

    /// A rig whose clock follows the paused runtime.
    pub fn live(settings: Settings) -> Self {
        let seal = agentrun_internal_api::seal::SealKeys::default();
        Rig::build(settings, seal, ManualClock::following())
    }

    /// A rig whose worker opens toolkit sources sealed under `toolkit_seal`, on `clock`.
    pub fn build(
        settings: Settings,
        toolkit_seal: agentrun_internal_api::seal::SealKeys,
        clock: Arc<ManualClock>,
    ) -> Self {
        let cell = (
            FakeStore::new(clock.clone()),
            Default::default(),
            Default::default(),
            Default::default(),
        );
        Rig::of(settings, toolkit_seal, clock, cell)
    }

    /// Another replica of this rig's worker, in the same cell.
    pub fn replica(&self) -> Self {
        let mut cell = (
            self.store.clone(),
            self.nodes.clone(),
            self.api.clone(),
            self.facts.clone(),
        );
        cell.0.life = Life::default();
        let seal = self.ctx.toolkit_seal.load().as_ref().clone();
        Rig::of(self.ctx.settings.clone(), seal, self.clock.clone(), cell)
    }

    fn of(
        settings: Settings,
        toolkit_seal: agentrun_internal_api::seal::SealKeys,
        clock: Arc<ManualClock>,
        cell: (FakeStore, FakeNodes, FakeApi, FakeFacts),
    ) -> Self {
        let (store, mut nodes, api, facts) = cell;
        nodes.life = store.life.clone();
        let dyn_clock: Arc<dyn Clock> = clock.clone();
        let backend = Arc::new(MemoryBackend::new(T0));
        let quota = QuotaCounter::new(Arc::clone(&backend), DerivedConfig::admin_worker("cp"))
            .expect("the admin worker's derived settings are valid");
        let deadlines =
            DeadlineMirror::new(Arc::clone(&backend), DerivedConfig::admin_worker("cp"));
        let tenure = Tenure::new(
            settings.cell_id.clone(),
            "admin-a".to_owned(),
            settings.lease_ttl,
            dyn_clock.clone(),
        );
        let ctx = Arc::new(Context {
            registry: RegistryFeed::default(),
            settings,
            store: store.clone(),
            nodes: nodes.clone(),
            warm: Some(api.clone()),
            migrator: Some(api.clone()),
            facts: facts.clone(),
            quota: quota.clone(),
            deadlines,
            directory: DirectoryReader::new(
                Arc::clone(&backend),
                DerivedConfig::admin_worker("cp"),
            ),
            clock: dyn_clock,
            tenure,
            // A rig counts for itself: tests run beside each other.
            metrics: Box::leak(Box::new(AdminMetrics::new())),
            toolkit_seal: Arc::new(arc_swap::ArcSwap::from_pointee(toolkit_seal)),
        });
        Rig {
            clock,
            store,
            nodes,
            api,
            facts,
            quota,
            backend,
            ctx,
        }
    }

    /// Claims the tenure for this rig's replica.
    pub async fn hold(&self) -> crate::tenure::Held {
        self.ctx.tenure.claim(&self.store).await;
        self.ctx.tenure.current().expect("the tenure is held")
    }

    /// Another replica takes the tenure over after this one's lease ran out.
    pub fn take_over(&self) {
        let mut s = self.store.state.lock();
        let (_, fence, _, _) = s.tenure.clone().expect("a tenure");
        let now = self.clock.now_ms();
        s.tenure = Some(("admin-b".to_owned(), fence + 1, now + 15_000, now));
    }
}

pub fn operation(kind: OperationKind, id: u128) -> InternalOperationView {
    InternalOperationView {
        requested_completion: match kind {
            OperationKind::Pause => RequestedCompletion::ArchiveCommitted,
            OperationKind::Fork => RequestedCompletion::ChildrenTerminal,
            OperationKind::TemplatePrepare | OperationKind::ToolkitBuild => {
                RequestedCompletion::ArtifactReady
            }
            OperationKind::TemplatePublish => RequestedCompletion::TemplateRegistered,
            OperationKind::Migrate => RequestedCompletion::MigrationSettled,
        },
        operation_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(id)),
        tenant_id: "tenant01".to_owned(),
        kind,
        status: OperationStatus::Accepted,
        phase: OperationPhase::Validating,
        revision: 1,
        created_at: T0,
        updated_at: T0,
        ..InternalOperationView::default()
    }
}

/// A lease held by `holder` at the fake store for `view`'s operation.
pub async fn lease(rig: &Rig, view: &InternalOperationView) -> crate::reconcile::Lease {
    use crate::reconcile::{Acquired, Lease};
    match Lease::acquire(
        &rig.store,
        rig.ctx.clock.clone(),
        view.operation_id,
        "pass-a",
        Duration::from_secs(15),
    )
    .await
    .unwrap()
    {
        Acquired::Held(l) => l,
        Acquired::Elsewhere(_) => panic!("the lease is held elsewhere"),
    }
}

/// A valid sandbox ID of `tenant` (8 base36 characters).
pub fn sid(tenant: &str, n: u128) -> String {
    agentrun_identity::SandboxId::from_uuid(
        agentrun_identity::TenantId::parse(tenant).unwrap(),
        agentrun_identity::Uuid::from_bytes(n.to_be_bytes()),
        agentrun_identity::NodeTag::parse("node0001").unwrap(),
    )
    .to_string()
}

/// The passes of the worker `holder`, which runs beside the test until it is dropped.
pub struct Passes {
    stop: tokio::sync::watch::Sender<bool>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Passes {
    pub fn start(rig: &Rig, holder: &str) -> Self {
        use crate::reconcile::Reconciler;
        let (stop, stopped) = tokio::sync::watch::channel(false);
        let r = Arc::new(Reconciler::new(Arc::clone(&rig.ctx), holder.to_owned()));
        let rounds = Arc::clone(&r);
        let tasks = vec![
            tokio::spawn(async move {
                loop {
                    let _ = rounds.round().await;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }),
            tokio::spawn(async move { r.dispatch(stopped).await }),
        ];
        Passes { stop, tasks }
    }
}

impl Drop for Passes {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Waits until the operation ended; answers it and how many seconds that is after `T0`.
pub async fn ended(rig: &Rig, id: agentrun_identity::Uuid) -> (InternalOperationView, u64) {
    loop {
        let view = rig.store.operation_view(id);
        let now = rig.clock.now_ms();
        if crate::reconcile::terminal(view.status) {
            return (view, (now - T0).unsigned_abs() / 1_000);
        }
        assert!(now < T0 + 3_600_000, "the operation never ends: {view:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Has a worker die at each of its calls in turn, on a new cell of `cell` each time, and another
/// one take the operation over. `check` sees how each cell ends, and when. Answers how many calls
/// the worker made that lived to the end.
pub async fn die_at_each_call(
    cell: impl Fn() -> (Rig, agentrun_identity::Uuid),
    check: impl Fn(&Rig, &InternalOperationView, u64),
) -> usize {
    for calls in 0..1_000 {
        let (rig, id) = cell();
        let life = &rig.store.life;
        life.allow(calls);
        let _first = Passes::start(&rig, "w/1");
        let is_open = || !crate::reconcile::terminal(rig.store.operation_view(id).status);
        while is_open() && !life.is_over() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let has_ended_it = !life.is_over();
        let next = rig.replica();
        let _next = Passes::start(&next, "w/2");
        let (view, after) = ended(&rig, id).await;
        println!(
            "dead after {calls} calls: {:?} after {after} s",
            view.status
        );
        check(&rig, &view, after);
        if has_ended_it {
            return calls;
        }
    }
    panic!("the worker never comes to an end");
}

/// Moves the clock on while this replica keeps its tenure, observing since `T0`.
pub async fn pass_time(rig: &Rig, ms: i64) -> crate::tenure::Held {
    rig.clock.advance(ms);
    let now = rig.clock.now_ms();
    {
        let mut s = rig.store.state.lock();
        let fence = s.tenure.as_ref().map_or(1, |t| t.1);
        s.tenure = Some(("admin-a".to_owned(), fence, now + 15_000, T0));
    }
    rig.hold().await
}

#[path = "testkit.test.rs"]
mod tests;
