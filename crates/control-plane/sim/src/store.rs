//! The control store of a run: the production store's logic layer on an in-memory SQLite
//! database, or on a schema of a PostgreSQL, whose clock is the run's, called in process with the admin worker's routes
//! ([`StoreApi`]). Each call is one transaction of the route the admin worker would have called,
//! with the same answer, and a refusal is the error body the route would have answered.
//!
//! Faults: an outage, or a drawn error, refuses a call before its transaction (`503`, nothing
//! written); a lost reply commits the transaction and answers no reply (the caller cannot tell
//! whether it happened).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use agentrun_cp_admin::CallError;
use agentrun_cp_admin::CallResult;
use agentrun_cp_admin::store::{PolicyRead, StoreApi};
use agentrun_cp_store::backend::postgres::{
    PostgresDatabase, PostgresSettings, SCRATCH_PREFIX, Transport,
};
use agentrun_cp_store::backend::sqlite::SqliteDatabase;
use agentrun_cp_store::backend::{Access, Database, Lock, Row, Tx, Value};
use agentrun_cp_store::logic::{
    anchors, artifacts, disk_versions, evacuations, handoffs, nodes, notices, operations, page,
    retention, templates, tenants, tenures, toolkits,
};
use agentrun_cp_store::schema::Table;
use agentrun_cp_store::{CallBounds, Store, StoreError};
use agentrun_identity::TenantId;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    AnchorCommand, AnchorPruneAnswer, AnchorPruneRequest, AnchorStateQuery, AnchorStates,
    AnchorWrite, ArchivedAnchorCounts, ArtifactReadyAnswer, ArtifactReadyOutcome,
    ArtifactReadyRequest, ArtifactSealRequest, DiskVersionExpiryAnswer, DiskVersionExpiryRequest,
    Evacuation, EvacuationPage, EvacuationProgress, ExpiredOperationPage, HandoffRecoveryPage,
    InternalArtifactRecord, InternalErrorCode, InternalOperationView, NodeContactQuery,
    NodeContactStates, NodeContacts, NodeContactsRecorded, NodeInstanceKey, NodeNotice,
    NodeNoticeBatch, NodeNoticePage, NodeRecord, NodeRegistrySnapshot, NodeWatchBatch,
    OperationEventBatch, OperationFailureRequest, OperationKind, OperationLease,
    OperationLeaseRequest, OperationUpdateRequest, PushedToolkits, ReapLease, ReapLeaseClaim,
    RetiredIncarnations, RetiredRunsRequest, RetiredRunsSettled, SandboxAnchor,
    SandboxAnchorSnapshot, StoreDistributedTemplates, StoreTemplateRecord,
    StoreTemplateRegistration, StoreTemplateStartupRecord, StoreToolkit, StoreWarmFailureRecord,
    StoreWarmProfile, StoreWarmProfileSet, TenantPolicy, TenantPolicySnapshot, TenantRecord,
    ToolkitReadyRequest, ToolsReleases,
};
use agentrun_scheduling::NodeKey;
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::error::{Result, StoreSnafu};
use crate::rng::SimRng;
use crate::time::SimClock;

/// The faults the store's calls meet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoreFaults {
    /// The database is unreachable: every call is refused.
    pub outage: bool,
    /// Parts per million of calls refused before their transaction.
    pub error_ppm: u32,
    /// Parts per million of calls whose reply is lost after their transaction committed.
    pub lost_reply_ppm: u32,
}

/// A tombstone the reap wrote: what an invariant checks of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tombstone {
    /// The sandbox.
    pub sandbox_id: String,
    /// When the store wrote it.
    pub at_ms: i64,
    /// The tenure's fence it carried.
    pub fence: u64,
    /// The incarnation it names.
    pub node_id: String,
    /// Its incarnation.
    pub instance_uid: agentrun_identity::Uuid,
    /// The probe's instant it carried.
    pub probed_at_ms: i64,
}

/// What the store saw, for the report and the invariants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreLog {
    /// Calls made.
    pub calls: u64,
    /// Calls refused by a fault.
    pub refused: u64,
    /// Calls whose reply was lost.
    pub lost: u64,
    /// Calls that the store's own rules refused, by the call and the code of the refusal.
    pub refusals: BTreeMap<(&'static str, InternalErrorCode), u64>,
    /// Tombstones written.
    pub tombstones: Vec<Tombstone>,
    /// Tenure leases answered, by fence: the holder each fence named.
    pub tenures: Vec<(u64, String, i64)>,
}

struct Inner {
    store: Store,
    clock: SimClock,
    faults: Mutex<(StoreFaults, SimRng)>,
    log: Mutex<StoreLog>,
    /// The PostgreSQL schema the run made, which goes with it.
    scratch: Option<PostgresSettings>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(settings) = self.scratch.take() {
            let schema = settings.schema.clone();
            if let Err(error) = PostgresDatabase::drop_scratch(settings) {
                eprintln!("the schema {schema} is left in the database: {error}");
            }
        }
    }
}

/// The control store of a run. Cloning shares it.
#[derive(Clone)]
pub struct SimStore {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for SimStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SimStore")
            .field("faults", &self.inner.faults.lock().0)
            .finish_non_exhaustive()
    }
}

/// A name no other run on any machine that shares a server is likely to have: this process, the
/// moment, and how many names it drew before.
pub(crate) fn run_name(between: &str) -> String {
    static DRAWN: AtomicU64 = AtomicU64::new(0);
    let moment = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let process = std::process::id();
    let drawn = DRAWN.fetch_add(1, Ordering::Relaxed);
    format!("{process}{between}{moment}{between}{drawn}")
}

/// The error body a route answers for a store error.
pub fn refusal_of(what: &'static str, error: &StoreError) -> CallError {
    CallError::refused(
        what,
        error.http_status(),
        error.wire_code(),
        &error.to_string(),
    )
}

impl SimStore {
    /// An empty store on an in-memory database read by `clock`; faults draw from `rng`.
    pub fn open(clock: SimClock, rng: SimRng) -> Result<Self> {
        let db = SqliteDatabase::open_in_memory(Arc::new(clock.clone())).context(StoreSnafu {
            what: "an in-memory database",
        })?;
        Ok(Self::over(Database::Sqlite(db), None, clock, rng))
    }

    /// An empty store in a schema of its own in the PostgreSQL database at `url`, read by `clock`
    /// too. The schema is dropped with the store.
    pub fn open_on(url: &str, clock: SimClock, rng: SimRng) -> Result<Self> {
        let bounds = CallBounds::default();
        let settings = PostgresSettings {
            url: url.to_owned(),
            transport: Transport::TrustedProxy,
            schema: format!("{SCRATCH_PREFIX}{}", run_name("_")),
            call_threads: bounds.call_threads,
            replicas: 1,
            reserve_connections: 0,
        };
        let db = PostgresDatabase::open(settings.clone()).context(StoreSnafu {
            what: "a PostgreSQL database",
        })?;
        let db = db.with_clock(Arc::new(clock.clone()));
        let db = Database::Postgres(Box::new(db));
        Ok(Self::over(db, Some(settings), clock, rng))
    }

    fn over(db: Database, scratch: Option<PostgresSettings>, clock: SimClock, rng: SimRng) -> Self {
        SimStore {
            inner: Arc::new(Inner {
                store: Store::new(db, CallBounds::default()),
                clock,
                faults: Mutex::new((StoreFaults::default(), rng)),
                log: Mutex::new(StoreLog::default()),
                scratch,
            }),
        }
    }

    /// Sets the faults calls meet from now.
    pub fn set_faults(&self, faults: StoreFaults) {
        self.inner.faults.lock().0 = faults;
    }

    /// The faults calls meet now.
    pub fn faults(&self) -> StoreFaults {
        self.inner.faults.lock().0
    }

    /// What the store saw.
    pub fn log(&self) -> StoreLog {
        self.inner.log.lock().clone()
    }

    /// One transaction with no fault: the simulation's own setup and reads.
    pub fn direct<T>(
        &self,
        access: Access,
        body: &dyn Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<T>,
    ) -> agentrun_cp_store::error::Result<T> {
        self.inner.store.call_blocking(access, body)
    }

    /// One call of a route: refused by a fault before its transaction, or run, with its reply
    /// lost by a fault after.
    fn call<T>(
        &self,
        what: &'static str,
        access: Access,
        body: &dyn Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<T>,
    ) -> CallResult<T> {
        let (refuse, lose) = {
            let mut guard = self.inner.faults.lock();
            let (faults, rng) = &mut *guard;
            let refuse = faults.outage || rng.chance(faults.error_ppm);
            let lose = !refuse && rng.chance(faults.lost_reply_ppm);
            (refuse, lose)
        };
        let mut log = self.inner.log.lock();
        log.calls += 1;
        if refuse {
            log.refused += 1;
            return Err(CallError::refused(
                what,
                503,
                InternalErrorCode::Internal,
                "the database is unavailable",
            ));
        }
        drop(log);
        let result = self.inner.store.call_blocking(access, body);
        if lose {
            self.inner.log.lock().lost += 1;
            return Err(CallError::transport(what, "the reply was lost"));
        }
        result.map_err(|e| {
            let mut log = self.inner.log.lock();
            *log.refusals.entry((what, e.wire_code())).or_default() += 1;
            refusal_of(what, &e)
        })
    }

    /// Registers a tenant under an ID the run drew. The store's registration draws a tenant
    /// ID from the operating system's generator, which no seed replays; this writes the row that
    /// registration writes, with the run's ID, and answers the record registration answers.
    pub fn register_tenant(&self, name: &str, id: TenantId) -> Result<TenantRecord> {
        self.direct(Access::Write, &|tx| {
            if let Some(row) = tx.get(Table::Tenants, &[Value::text(id.as_str())], Lock::Share)? {
                return Ok(TenantRecord {
                    tenant_id: row.text("tenant_id")?.to_owned(),
                    name: row.text("name")?.to_owned(),
                    created_at: row.int("created_at")?,
                });
            }
            let now = tx.now_ms()?;
            tx.insert(&Row::new(
                Table::Tenants,
                vec![
                    Value::text(id.as_str()),
                    Value::text(name),
                    Value::Int(now),
                    Value::Int(0),
                ],
            )?)?;
            Ok(TenantRecord {
                tenant_id: id.to_string(),
                name: name.to_owned(),
                created_at: now,
            })
        })
        .context(StoreSnafu {
            what: "a tenant's registration",
        })
    }

    /// Writes a tenant's policy.
    pub fn put_policy(&self, policy: &TenantPolicy) -> Result<TenantPolicy> {
        self.direct(Access::Write, &|tx| tenants::put_policy(tx, policy))
            .context(StoreSnafu {
                what: "a tenant's policy",
            })
    }

    /// Writes a tenant's warm profile.
    pub fn put_profile(
        &self,
        tenant_id: &str,
        profile_id: &str,
        set: &StoreWarmProfileSet,
    ) -> Result<StoreWarmProfile> {
        self.direct(Access::Write, &|tx| {
            tenants::put_profile(tx, tenant_id, profile_id, set)
        })
        .context(StoreSnafu {
            what: "a warm profile",
        })
    }

    /// Registers a node incarnation as the API server does: through faults, as a call.
    pub fn register_node(&self, record: &NodeRecord) -> CallResult<NodeRecord> {
        self.call("register a node", Access::Write, &|tx| {
            nodes::register(tx, record)
        })
    }

    /// Retires a node incarnation, as an operator does: past faults, tried until it took.
    pub fn retire_node(&self, node: &NodeKey) -> Result<NodeRecord> {
        self.direct(Access::Write, &|tx| {
            nodes::retire(
                tx,
                node.node_id.as_str(),
                &node.incarnation.uuid().to_string(),
            )
        })
        .context(StoreSnafu {
            what: "a node's retirement",
        })
    }

    /// The registry, read past faults (the simulation's own view).
    pub fn registry(&self) -> Result<NodeRegistrySnapshot> {
        self.direct(Access::Read, &nodes::snapshot)
            .context(StoreSnafu {
                what: "the registry",
            })
    }

    /// The registry as a replica's membership reads it: through faults.
    pub fn registry_call(&self) -> CallResult<NodeRegistrySnapshot> {
        self.call("read the node registry", Access::Read, &nodes::snapshot)
    }

    /// One anchor, read past faults.
    pub fn anchor_direct(&self, sandbox_id: &str) -> Option<SandboxAnchor> {
        self.direct(Access::Read, &|tx| anchors::get(tx, sandbox_id))
            .ok()
    }

    /// Adds a tombstone that no reap wrote.
    #[cfg(test)]
    pub(crate) fn plant_tombstone(&self, tombstone: Tombstone) {
        self.inner.log.lock().tombstones.push(tombstone);
    }

    /// The clock the store reads.
    pub fn clock(&self) -> &SimClock {
        &self.inner.clock
    }
}

impl StoreApi for SimStore {
    async fn claim_tenure(&self, name: &str, claim: &ReapLeaseClaim) -> CallResult<ReapLease> {
        let lease = self.call("claim the tenure", Access::Write, &|tx| {
            tenures::claim(tx, name, claim)
        });
        if let Ok(lease) = &lease {
            self.inner.log.lock().tenures.push((
                lease.fence,
                lease.holder.clone(),
                lease.lease_until,
            ));
        }
        lease
    }

    async fn node_changes(&self, after: &FeedMark, limit: u32) -> CallResult<NodeWatchBatch> {
        self.call("read the node registry", Access::Read, &|tx| {
            nodes::watch(tx, after, i64::from(limit))
        })
    }

    async fn record_contacts(&self, contacts: &NodeContacts) -> CallResult<NodeContactsRecorded> {
        self.call("record contacts", Access::Write, &|tx| {
            nodes::contacts(tx, contacts)
        })
    }

    async fn last_contacts(&self, query: &NodeContactQuery) -> CallResult<NodeContactStates> {
        self.call("read the last contacts", Access::Read, &|tx| {
            nodes::last_contacts(tx, query)
        })
    }

    async fn pending_operations(
        &self,
        kinds: &[OperationKind],
        after: i64,
        limit: u32,
    ) -> CallResult<OperationEventBatch> {
        let limit = page(Some(i64::from(limit)));
        self.call("read pending operations", Access::Read, &|tx| {
            operations::pending(tx, kinds, after, limit)
        })
    }

    async fn expired_operations(
        &self,
        before: i64,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<ExpiredOperationPage> {
        let limit = page(Some(i64::from(limit)));
        self.call("read expired operations", Access::Read, &|tx| {
            let after = after.map(operations::ExpiredAfter::parse).transpose()?;
            operations::expired(tx, &[], before, after.as_ref(), limit)
        })
    }

    async fn operation(
        &self,
        operation_id: agentrun_identity::Uuid,
    ) -> CallResult<InternalOperationView> {
        self.call("read an operation", Access::Read, &|tx| {
            operations::get(tx, &operation_id)
        })
    }

    async fn update_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        update: &OperationUpdateRequest,
    ) -> CallResult<InternalOperationView> {
        self.call("update an operation", Access::Write, &|tx| {
            operations::update(tx, &operation_id, update)
        })
    }

    async fn fail_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        failure: &OperationFailureRequest,
    ) -> CallResult<InternalOperationView> {
        self.call("fail an operation", Access::Write, &|tx| {
            operations::fail(tx, &operation_id, failure)
        })
    }

    async fn lease_operation(
        &self,
        operation_id: agentrun_identity::Uuid,
        request: &OperationLeaseRequest,
    ) -> CallResult<OperationLease> {
        self.call("lease an operation", Access::Write, &|tx| {
            operations::lease(tx, &operation_id, request)
        })
    }

    async fn pending_anchors(
        &self,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<SandboxAnchorSnapshot> {
        let limit = page(Some(i64::from(limit)));
        self.call("read pending anchors", Access::Read, &|tx| {
            anchors::pending(tx, after, limit)
        })
    }

    async fn retired_incarnations(&self) -> CallResult<RetiredIncarnations> {
        self.call(
            "read the retired incarnations",
            Access::Read,
            &nodes::unsettled,
        )
    }

    async fn settle_retired(
        &self,
        node: &NodeInstanceKey,
        cell: &str,
        fence: u64,
        after: Option<&str>,
    ) -> CallResult<RetiredRunsSettled> {
        let request = RetiredRunsRequest {
            cell_id: cell.to_owned(),
            fence,
            after: after.map(str::to_owned),
        };
        let instance = node.instance_uid.to_string();
        self.call("settle a retired incarnation", Access::Write, &|tx| {
            nodes::settle_retired(tx, &node.node_id, &instance, &request)
        })
    }

    async fn replicated_anchors(
        &self,
        node_id: &str,
        instance_uid: agentrun_identity::Uuid,
        after: Option<&str>,
        limit: u32,
    ) -> CallResult<SandboxAnchorSnapshot> {
        let limit = page(Some(i64::from(limit)));
        let instance = instance_uid.to_string();
        self.call("read replicated anchors", Access::Read, &|tx| {
            anchors::replicated(tx, node_id, &instance, after, limit)
        })
    }

    async fn anchor(&self, sandbox_id: &str) -> CallResult<SandboxAnchor> {
        self.call("read an anchor", Access::Read, &|tx| {
            anchors::get(tx, sandbox_id)
        })
    }

    async fn put_anchor(
        &self,
        sandbox_id: &str,
        command: &AnchorCommand,
    ) -> CallResult<AnchorWrite> {
        let written = self.call("write an anchor", Access::Write, &|tx| {
            anchors::put(tx, sandbox_id, command)
        });
        if let (Ok(_), AnchorCommand::DeleteAnchorCommand(delete)) = (&written, command)
            && let Some(fence) = &delete.node_fence
        {
            let at_ms = self.inner.clock.now_i64();
            self.inner.log.lock().tombstones.push(Tombstone {
                sandbox_id: sandbox_id.to_owned(),
                at_ms,
                fence: fence.reap_fence,
                node_id: fence.instance.node_id.clone(),
                instance_uid: fence.instance.instance_uid,
                probed_at_ms: fence.probe.probed_at,
            });
        }
        written
    }

    async fn archived_counts(&self) -> CallResult<ArchivedAnchorCounts> {
        self.call(
            "read archived counts",
            Access::Read,
            &anchors::archived_counts,
        )
    }

    async fn anchor_states(&self, query: &AnchorStateQuery) -> CallResult<AnchorStates> {
        self.call("read anchor states", Access::Read, &|tx| {
            anchors::states(tx, query)
        })
    }

    async fn prune(&self, request: &AnchorPruneRequest) -> CallResult<AnchorPruneAnswer> {
        self.call("prune tombstones", Access::Write, &|tx| {
            retention::prune(tx, request)
        })
    }

    async fn expire_disk_versions(
        &self,
        request: &DiskVersionExpiryRequest,
    ) -> CallResult<DiskVersionExpiryAnswer> {
        let grace = i64::try_from(request.grace_secs.saturating_mul(1_000)).unwrap_or(i64::MAX);
        let limit = i64::from(request.limit);
        let due = self.call("find disk versions to end", Access::Read, &|tx| {
            disk_versions::due(tx, grace, request.after.as_ref(), limit)
        })?;
        let mut answer = DiskVersionExpiryAnswer::new(0, 0);
        for place in &due {
            let ended = self.call("end a disk version", Access::Write, &|tx| {
                disk_versions::expire(tx, &place.version, grace)
            });
            match ended {
                Ok(true) => answer.ended += 1,
                Ok(false) => {}
                Err(_) => answer.failed += 1,
            }
        }
        let is_full = i64::try_from(due.len()) == Ok(limit);
        answer.next = due.into_iter().next_back().filter(|_| is_full);
        Ok(answer)
    }

    async fn handoffs(&self, after: Option<&str>, limit: u32) -> CallResult<HandoffRecoveryPage> {
        let limit = page(Some(i64::from(limit)));
        self.call("read handoffs", Access::Read, &|tx| {
            handoffs::list(tx, after, limit)
        })
    }

    async fn evacuations(&self, after: Option<&str>, limit: u32) -> CallResult<EvacuationPage> {
        let limit = page(Some(i64::from(limit)));
        self.call("read evacuations", Access::Read, &|tx| {
            evacuations::list(tx, after, limit)
        })
    }

    async fn evacuation_progress(
        &self,
        node_id: &str,
        progress: &EvacuationProgress,
    ) -> CallResult<Evacuation> {
        self.call("record an evacuation's progress", Access::Write, &|tx| {
            evacuations::progress(tx, node_id, progress)
        })
    }

    async fn notices(&self, after: u64, limit: u32) -> CallResult<NodeNoticePage> {
        let after = i64::try_from(after).unwrap_or(i64::MAX);
        let limit = page(Some(i64::from(limit)));
        self.call("read node notices", Access::Read, &|tx| {
            notices::page(tx, after, limit)
        })
    }

    async fn owe_notices(&self, batch: &NodeNoticeBatch) -> CallResult<()> {
        self.call("owe node notices", Access::Write, &|tx| {
            notices::owe_batch(tx, batch)
        })
    }

    async fn forget_notice(&self, notice: &NodeNotice) -> CallResult<()> {
        let id = i64::try_from(notice.notice_id).unwrap_or(i64::MAX);
        let said = &notice.notice;
        self.call("forget a node notice", Access::Write, &|tx| {
            notices::forget(tx, id, said.kind, &said.subject, &said.node_id)
        })
    }

    async fn artifact(&self, artifact_id: &str) -> CallResult<InternalArtifactRecord> {
        self.call("read an artifact", Access::Read, &|tx| {
            artifacts::read(tx, artifact_id, None, true)
        })
    }

    async fn seal_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactSealRequest,
    ) -> CallResult<InternalArtifactRecord> {
        self.call("seal an artifact", Access::Write, &|tx| {
            artifacts::seal(tx, artifact_id, request)
        })
    }

    async fn ready_artifact(
        &self,
        artifact_id: &str,
        request: &ArtifactReadyRequest,
    ) -> CallResult<ArtifactReadyAnswer> {
        self.call("ready an artifact", Access::Write, &|tx| {
            let record = artifacts::ready(tx, artifact_id, request)?;
            Ok(ArtifactReadyAnswer::new(
                ArtifactReadyOutcome::Ready,
                Some(record),
            ))
        })
    }

    async fn distributed_templates(&self) -> CallResult<StoreDistributedTemplates> {
        self.call(
            "read the distributed templates",
            Access::Read,
            &templates::distributed,
        )
    }

    async fn record_startup(
        &self,
        record: &StoreTemplateStartupRecord,
    ) -> CallResult<StoreTemplateRecord> {
        self.call("record a startup checkpoint", Access::Write, &|tx| {
            templates::record_startup(tx, record)
        })
    }

    async fn register_template(
        &self,
        registration: &StoreTemplateRegistration,
    ) -> CallResult<StoreTemplateRecord> {
        self.call("register a template", Access::Write, &|tx| {
            templates::register(tx, registration).map(|registered| registered.record)
        })
    }

    async fn pushed_toolkits(&self) -> CallResult<PushedToolkits> {
        self.call("read the pushed toolkits", Access::Read, &toolkits::pushed)
    }

    async fn toolkit_ready(
        &self,
        artifact_id: &str,
        request: &ToolkitReadyRequest,
    ) -> CallResult<StoreToolkit> {
        self.call("settle a toolkit ready", Access::Write, &|tx| {
            toolkits::ready(tx, artifact_id, request)
        })
    }

    async fn tools_releases(&self) -> CallResult<ToolsReleases> {
        self.call("read the tools releases", Access::Read, &toolkits::releases)
    }

    async fn policy_snapshot(&self, held: Option<&FeedMark>) -> CallResult<PolicyRead> {
        enum Snapshot {
            Unchanged(i64),
            Full(Box<TenantPolicySnapshot>),
        }
        let read = self.call("read the policy snapshot", Access::Read, &|tx| {
            let (at, generation) = tenants::revision(tx)?;
            if held == Some(&at) {
                return Ok(Snapshot::Unchanged(generation));
            }
            Ok(Snapshot::Full(Box::new(tenants::snapshot(tx)?)))
        })?;
        Ok(match read {
            Snapshot::Unchanged(generation) => PolicyRead::Unchanged {
                template_generation: u64::try_from(generation).unwrap_or(0),
            },
            Snapshot::Full(snapshot) => PolicyRead::Changed(snapshot),
        })
    }

    async fn put_warm_failure(
        &self,
        tenant_id: &str,
        profile_id: &str,
        record: &StoreWarmFailureRecord,
    ) -> CallResult<StoreWarmProfile> {
        self.call("record a warm profile's failure", Access::Write, &|tx| {
            tenants::put_failure(tx, tenant_id, profile_id, record)
        })
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
