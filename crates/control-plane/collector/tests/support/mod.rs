//! A cell for the collection tests: the control store's own logic over a database in memory, a
//! model of nodes and of publication, and a real directory origin.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use agentrun_cp_collector::{
    AdmittedNode, CallError, CollectionSettings, Collector, ControlStore, Mode, NodeFleet,
    RoundReport, from_unix_ms, object_key, unix_ms,
};
use agentrun_cp_store::backend::sqlite::SqliteDatabase;
use agentrun_cp_store::backend::{Access, Cond, Database, Lock, Select, Tx, Value};
use agentrun_cp_store::logic::{Pushed, artifacts, condemnations, copies, nodes, tenures};
use agentrun_cp_store::schema::Table;
use agentrun_cp_store::{CallBounds, Store, StoreError};
use agentrun_identity::{CopyId, ObjectDigest};
use agentrun_internal_api::models::{
    ArtifactManifest, Condemnation, CondemnationDecisionRequest, CondemnationList,
    CondemnationMode, CondemnationPurgeRequest, CondemnationRecordRequest, CondemnedObject,
    LostArtifactPage, NodeCondemnation, NodeCondemnationAck, NodeInstanceKey, NodeRecord,
    ObjectReachAnswer, ObjectReachQuery, OriginCopiesRequest, OriginCopyPage, OriginMissingAnswer,
    OriginMissingCopies, ReapLease, ReapLeaseClaim,
};
use agentrun_origin::{CopyKey, DirectoryOrigin, ObjectName, Origin, PhysicalCopy, RootCopy};
use bytes::Bytes;
use parking_lot::Mutex;
use serde_json::json;
use tokio::sync::Notify;

pub const DAY: Duration = Duration::from_secs(86_400);

/// A clock the model and the collectors share: the system's, moved by an offset.
#[derive(Debug, Default)]
pub struct TestClock {
    offset_ms: AtomicI64,
}

impl TestClock {
    pub fn advance(&self, by: Duration) {
        self.offset_ms
            .fetch_add(i64::try_from(by.as_millis()).unwrap(), Ordering::SeqCst);
    }

    pub fn now_ms(&self) -> i64 {
        unix_ms(SystemTime::now()) + self.offset_ms.load(Ordering::SeqCst)
    }
}

impl agentrun_cp_store::backend::Clock for TestClock {
    fn now_ms(&self) -> i64 {
        TestClock::now_ms(self)
    }
}

impl agentrun_cp_collector::Clock for TestClock {
    fn now(&self) -> SystemTime {
        from_unix_ms(self.now_ms())
    }
}

/// The refusal of a store call, as the collector's client reads it from the store's answer.
fn refused(error: &StoreError) -> CallError {
    let code = serde_json::to_value(error.wire_code()).unwrap();
    let code = code.as_str().unwrap();
    let message = error.to_string();
    CallError::refused(
        "a store call",
        error.http_status(),
        code,
        &message,
        error.retryable(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyState {
    Present,
    Condemned,
    Lost,
    Deleted,
}

/// What the test knows of a record: the copies it named, and whether it was released.
#[derive(Clone, Debug)]
pub struct Record {
    pub copies: Vec<CopyKey>,
    pub root: CopyKey,
    pub live: bool,
}

struct Stall {
    holder: String,
    nth: u32,
    reached: Arc<Notify>,
    release: Arc<Notify>,
}

const TENANT: &str = "tenant01";
const ORIGIN: &str = "o1";

/// The control store itself, on a database in memory and the cell's clock, with what a test needs
/// around it: its own ledger of the records, and calls it can stall.
pub struct CellStore {
    store: Store,
    records: Mutex<BTreeMap<u64, Record>>,
    stalls: Mutex<Vec<Stall>>,
    claims_by_holder: Mutex<BTreeMap<String, u32>>,
    admit_before_decide: Mutex<Vec<AdmittedNode>>,
    admit_after_decide: Mutex<Vec<AdmittedNode>>,
    /// The pages of an origin's copies it answers before it fails.
    pub copy_pages: AtomicUsize,
}

fn node_record(node: &AdmittedNode) -> NodeRecord {
    let body = json!({
        "instance": node.instance,
        "node_tag": format!("{:a<8}", node.instance.node_id.replace('-', "")),
        "control_address": node.control_address,
        "data_plane_address": node.control_address,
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
    });
    serde_json::from_value(body).unwrap()
}

fn artifact_id(n: u64) -> String {
    let id = 0x0190_0000_0000_8000_8000_0000_0000_0000 + u128::from(n);
    let id = agentrun_identity::Uuid::from_bytes(id.to_be_bytes());
    format!("art1-{TENANT}-{id}")
}

fn parts(copy: &CopyKey) -> (String, String) {
    match copy {
        CopyKey::Object(copy) => (copy.name.to_string(), copy.copy.to_string()),
        CopyKey::Root(_) => panic!("a record names its objects"),
    }
}

impl CellStore {
    pub fn new(clock: Arc<TestClock>) -> Self {
        let db = SqliteDatabase::open_in_memory(clock).unwrap();
        CellStore {
            store: Store::new(Database::Sqlite(db), CallBounds::default()),
            records: Mutex::default(),
            stalls: Mutex::default(),
            claims_by_holder: Mutex::default(),
            admit_before_decide: Mutex::default(),
            admit_after_decide: Mutex::default(),
            copy_pages: AtomicUsize::new(usize::MAX),
        }
    }

    fn call<T>(
        &self,
        access: Access,
        body: impl Fn(&mut dyn Tx) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        self.store.call_blocking(access, &body)
    }

    fn answer<T>(
        &self,
        body: impl Fn(&mut dyn Tx) -> Result<T, StoreError>,
    ) -> Result<T, CallError> {
        self.call(Access::Write, body).map_err(|e| refused(&e))
    }

    pub fn admit(&self, node: AdmittedNode) {
        self.call(Access::Write, |tx| nodes::register(tx, &node_record(&node)))
            .unwrap();
    }

    pub fn withdraw(&self, instance: &NodeInstanceKey) {
        let uid = instance.instance_uid.to_string();
        self.call(Access::Write, |tx| {
            nodes::retire(tx, &instance.node_id, &uid)
        })
        .unwrap();
    }

    /// Admits `node` just before the next decision reads the admitted incarnations.
    pub fn admit_before_decide(&self, node: AdmittedNode) {
        self.admit_before_decide.lock().push(node);
    }

    /// Admits `node` just after the next decision committed.
    pub fn admit_after_decide(&self, node: AdmittedNode) {
        self.admit_after_decide.lock().push(node);
    }

    /// Stalls `holder`'s `nth` tenure claim (from 1) until the test releases it.
    pub fn stall_claim(&self, holder: &str, nth: u32) -> (Arc<Notify>, Arc<Notify>) {
        let reached = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        self.stalls.lock().push(Stall {
            holder: holder.to_owned(),
            nth,
            reached: Arc::clone(&reached),
            release: Arc::clone(&release),
        });
        (reached, release)
    }

    pub fn condemnation(&self, id: u64) -> Option<Condemnation> {
        self.condemnations_all()
            .into_iter()
            .find(|c| c.condemnation_id == id)
    }

    pub fn condemnations_all(&self) -> Vec<Condemnation> {
        self.call(Access::Read, |tx| {
            let all = Select::from(Table::Condemnations).asc("condemnation_id");
            tx.select(&all)?
                .iter()
                .map(|row| Ok(serde_json::from_str(row.text("body")?).unwrap()))
                .collect()
        })
        .unwrap()
    }

    pub fn decisions(&self) -> usize {
        let all = self.condemnations_all();
        all.iter().filter(|c| c.decided_at.is_some()).count()
    }

    pub fn copy_state(&self, copy: &CopyKey) -> Option<CopyState> {
        let key = [Value::text(ORIGIN), Value::text(copy.key())];
        self.call(Access::Read, |tx| {
            let row = tx.get(Table::ArtifactCopies, &key, Lock::None)?;
            row.map(|row| {
                Ok(match row.text("state")? {
                    copies::PRESENT => CopyState::Present,
                    copies::CONDEMNED => CopyState::Condemned,
                    copies::DELETED => CopyState::Deleted,
                    copies::LOST => CopyState::Lost,
                    other => panic!("a copy is {other}"),
                })
            })
            .transpose()
        })
        .unwrap()
    }

    pub fn records(&self) -> BTreeMap<u64, Record> {
        self.records.lock().clone()
    }

    pub fn live_copies(&self) -> BTreeSet<CopyKey> {
        self.records
            .lock()
            .values()
            .filter(|r| r.live)
            .flat_map(|r| r.copies.iter().copied())
            .collect()
    }

    /// The root of every record.
    pub fn roots(&self) -> Vec<CopyKey> {
        self.records.lock().values().map(|r| r.root).collect()
    }

    /// The present copy of `name`, as the store answers a publication.
    pub fn present_copy(&self, name: &ObjectName) -> Option<CopyKey> {
        let request = OriginCopiesRequest::new(vec![name.to_string()]);
        let answer = self
            .call(Access::Read, |tx| copies::present(tx, ORIGIN, &request))
            .unwrap();
        let copy = answer.copies[0].copy.as_ref()?;
        CopyKey::parse(&format!("objects/{name}.{copy}"))
    }

    /// The ready transition: a record that names `existing` copies, which it reuses, and `new`
    /// uploads.
    pub fn ready(&self, existing: &[CopyKey], new: &[CopyKey]) -> Result<u64, StoreError> {
        let n = u64::try_from(self.records.lock().len()).unwrap() + 1;
        let named: Vec<CopyKey> = existing.iter().chain(new).copied().collect();
        let (id, operation) = (artifact_id(n), agentrun_identity::Uuid::now_v7());
        let blobs: Vec<_> = named
            .iter()
            .map(|copy| {
                let (name, _) = parts(copy);
                let digest = name.strip_prefix("sha256:").unwrap().to_owned();
                json!({
                    "name": digest, "digest": digest, "size": 5,
                    "media_type": "application/octet-stream"
                })
            })
            .collect();
        let manifest: ArtifactManifest = serde_json::from_value(json!({
            "version": 1, "artifact_id": id, "kind": "snapshot", "tenant_id": TENANT,
            "parent": null, "blobs": blobs
        }))
        .unwrap();
        let root = RootCopy {
            root: ObjectDigest::parse(&format!("sha256:{n:064x}")).unwrap(),
            copy: CopyId::new_v7(),
        };
        let entries: Vec<_> = named
            .iter()
            .map(|copy| {
                let (name, id) = parts(copy);
                json!({"name": name, "copy": id, "new": new.contains(copy)})
            })
            .collect();
        let stage = json!({
            "artifact_id": id, "tenant_id": TENANT, "created_by": "test", "kind": "snapshot",
            "parent_id": null, "operation_id": operation
        });
        let seal = json!({
            "operation_id": operation, "compatibility_fingerprint": "fp", "cpu_template": "t1",
            "restore_format": {"family": "firecracker", "revision": 1}, "agent_wire": "1.0",
            "memory_base": null, "boot_fingerprint": format!("sha256:{:064x}", 1),
            "origin": {"node_id": "node-a", "instance_uid": operation}
        });
        let ready = json!({
            "operation_id": operation, "manifest": manifest,
            "manifest_digest": artifacts::manifest_digest(&manifest).unwrap(),
            "durable_locations": [format!("origin://{ORIGIN}/{}", CopyKey::Root(root).key())],
            "memory_chain": null, "rootfs_chain": null,
            "object_digests": named.iter().map(|c| parts(c).0).collect::<Vec<_>>(),
            "object_count": named.len(), "copies": entries,
            "vcpus": 1, "mem_mib": 512, "disk_mib": 1024
        });
        let stage = serde_json::from_value(stage).unwrap();
        let seal = serde_json::from_value(seal).unwrap();
        let ready = serde_json::from_value(ready).unwrap();
        self.call(Access::Write, |tx| {
            artifacts::stage(tx, &stage, Pushed::default())?;
            artifacts::seal(tx, &id, &seal)?;
            artifacts::ready(tx, &id, &ready)
        })?;
        let record = Record {
            copies: named,
            root: CopyKey::Root(root),
            live: true,
        };
        self.records.lock().insert(n, record);
        Ok(n)
    }

    /// Releases a record, longer ago than a released one still reaches its objects.
    pub fn release(&self, record: u64) {
        let id = artifact_id(record);
        self.call(Access::Write, |tx| {
            artifacts::delete(tx, &id, TENANT)?;
            let long_ago = tx.now_ms()? - condemnations::RELEASE_GRACE_MS - 1;
            tx.update_where(
                Table::Artifacts,
                &[Cond::Eq("artifact_id", Value::text(&id))],
                &[("deleted_at", Value::Int(long_ago))],
            )
        })
        .unwrap();
        if let Some(r) = self.records.lock().get_mut(&record) {
            r.live = false;
        }
    }

    /// The stored state of a record.
    pub fn record_state(&self, record: u64) -> String {
        let id = artifact_id(record);
        self.call(Access::Read, |tx| {
            artifacts::load(tx, &id, Lock::None, false)
        })
        .unwrap()
        .unwrap()
        .state
    }
}

impl ControlStore for CellStore {
    async fn copies(
        &self,
        origin: &str,
        before: i64,
        after: Option<&str>,
    ) -> Result<OriginCopyPage, CallError> {
        let left = |pages: usize| pages.checked_sub(1);
        if self
            .copy_pages
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, left)
            .is_err()
        {
            return Err(CallError::refused(
                "a store call",
                503,
                "store_unavailable",
                "injected",
                true,
            ));
        }
        // Three to a page, so that a comparison reads several.
        self.answer(|tx| copies::page(tx, origin, before, after, 3))
    }

    async fn missing(
        &self,
        origin: &str,
        request: OriginMissingCopies,
    ) -> Result<OriginMissingAnswer, CallError> {
        self.answer(|tx| copies::lose(tx, origin, &request))
    }

    async fn lost_artifacts(
        &self,
        origin: &str,
        after: Option<&str>,
    ) -> Result<LostArtifactPage, CallError> {
        self.answer(|tx| copies::lost_artifacts(tx, origin, after, 2))
    }

    async fn claim_tenure(
        &self,
        name: &str,
        claim: ReapLeaseClaim,
    ) -> Result<ReapLease, CallError> {
        let stall = {
            let mut claims = self.claims_by_holder.lock();
            let count = claims.entry(claim.holder.clone()).or_insert(0);
            *count += 1;
            let n = *count;
            let mut stalls = self.stalls.lock();
            stalls
                .iter()
                .position(|s| s.holder == claim.holder && s.nth == n)
                .map(|i| stalls.remove(i))
        };
        if let Some(stall) = stall {
            stall.reached.notify_one();
            stall.release.notified().await;
        }
        self.answer(|tx| tenures::claim(tx, name, &claim))
    }

    async fn condemnations(&self, origin: &str) -> Result<CondemnationList, CallError> {
        self.answer(|tx| condemnations::list(tx, origin))
    }

    async fn reached(
        &self,
        origin: &str,
        query: ObjectReachQuery,
    ) -> Result<ObjectReachAnswer, CallError> {
        assert!(
            query.keys.len() <= 1000,
            "a reach question names at most 1,000 keys"
        );
        self.answer(|tx| condemnations::reach(tx, origin, &query))
    }

    async fn record(
        &self,
        origin: &str,
        request: CondemnationRecordRequest,
    ) -> Result<Condemnation, CallError> {
        self.answer(|tx| condemnations::record(tx, origin, &request))
    }

    async fn decide(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationDecisionRequest,
    ) -> Result<Condemnation, CallError> {
        for node in std::mem::take(&mut *self.admit_before_decide.lock()) {
            self.admit(node);
        }
        let id = i64::try_from(condemnation).unwrap();
        let decided = self.answer(|tx| condemnations::decide(tx, origin, id, &request))?;
        for node in std::mem::take(&mut *self.admit_after_decide.lock()) {
            self.admit(node);
        }
        Ok(decided)
    }

    async fn purge(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationPurgeRequest,
    ) -> Result<Condemnation, CallError> {
        let id = i64::try_from(condemnation).unwrap();
        self.answer(|tx| condemnations::purge(tx, origin, id, &request))
    }

    async fn admitted_nodes(&self) -> Result<Vec<AdmittedNode>, CallError> {
        let snapshot = self.answer(nodes::snapshot)?;
        let admitted = snapshot.nodes.into_iter().filter(|node| node.admitted);
        Ok(admitted
            .map(|node| AdmittedNode {
                instance: node.instance,
                control_address: node.control_address,
            })
            .collect())
    }
}

/// How a model node answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answering {
    Yes,
    Silent,
    AsAnotherIncarnation,
}

#[derive(Debug)]
pub struct NodeModel {
    pub answering: Answering,
    /// Objects the node may still read.
    pub claims: BTreeSet<String>,
    /// The condemnations it holds: origin and ID to candidates.
    pub held: BTreeMap<(String, u64), (CondemnationMode, Vec<CondemnedObject>)>,
    pub forgotten: Vec<(String, u64)>,
}

/// The cell's nodes.
#[derive(Default)]
pub struct ModelNodes {
    nodes: Mutex<BTreeMap<String, NodeModel>>,
}

fn node_name(instance: &NodeInstanceKey) -> String {
    format!("{}/{}", instance.node_id, instance.instance_uid)
}

impl ModelNodes {
    pub fn add(&self, instance: &NodeInstanceKey) {
        self.nodes.lock().insert(
            node_name(instance),
            NodeModel {
                answering: Answering::Yes,
                claims: BTreeSet::new(),
                held: BTreeMap::new(),
                forgotten: Vec::new(),
            },
        );
    }

    pub fn set_answering(&self, instance: &NodeInstanceKey, answering: Answering) {
        if let Some(n) = self.nodes.lock().get_mut(&node_name(instance)) {
            n.answering = answering;
        }
    }

    /// Starts claiming `object`, unless a held condemnation took it unclaimed: from its answer on
    /// a node reads the current copy instead. Answers whether the claim started.
    pub fn claim(&self, instance: &NodeInstanceKey, object: &str) -> bool {
        let mut nodes = self.nodes.lock();
        let Some(n) = nodes.get_mut(&node_name(instance)) else {
            return false;
        };
        let untrusted = n
            .held
            .values()
            .any(|(_, candidates)| candidates.iter().any(|c| c.key == object));
        if untrusted && !n.claims.contains(object) {
            return false;
        }
        n.claims.insert(object.to_owned());
        true
    }

    pub fn unclaim(&self, instance: &NodeInstanceKey, object: &str) {
        if let Some(n) = self.nodes.lock().get_mut(&node_name(instance)) {
            n.claims.remove(object);
        }
    }

    pub fn claims(&self) -> BTreeMap<String, BTreeSet<String>> {
        self.nodes
            .lock()
            .iter()
            .map(|(k, n)| (k.clone(), n.claims.clone()))
            .collect()
    }

    pub fn held(&self, instance: &NodeInstanceKey) -> Vec<(String, u64)> {
        self.nodes
            .lock()
            .get(&node_name(instance))
            .map(|n| n.held.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn forgotten(&self, instance: &NodeInstanceKey) -> Vec<(String, u64)> {
        self.nodes
            .lock()
            .get(&node_name(instance))
            .map(|n| n.forgotten.clone())
            .unwrap_or_default()
    }
}

impl NodeFleet for ModelNodes {
    async fn hold(
        &self,
        node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
        body: &NodeCondemnation,
    ) -> Result<NodeCondemnationAck, CallError> {
        let mut nodes = self.nodes.lock();
        let Some(n) = nodes.get_mut(&node_name(&node.instance)) else {
            return Err(CallError::timed_out("a delivery", Duration::ZERO));
        };
        match n.answering {
            Answering::Silent => Err(CallError::timed_out("a delivery", Duration::ZERO)),
            Answering::AsAnotherIncarnation => Ok(NodeCondemnationAck::new(
                NodeInstanceKey::new(
                    node.instance.node_id.clone(),
                    agentrun_identity::Uuid::now_v7(),
                ),
                Vec::new(),
            )),
            Answering::Yes => {
                // Recorded before it answers.
                n.held.insert(
                    (origin.to_owned(), condemnation),
                    (body.mode, body.candidates.clone()),
                );
                let claimed = body
                    .candidates
                    .iter()
                    .map(|c| c.key.clone())
                    .filter(|key| n.claims.contains(key))
                    .collect();
                Ok(NodeCondemnationAck::new(node.instance.clone(), claimed))
            }
        }
    }

    async fn forget(
        &self,
        node: &AdmittedNode,
        origin: &str,
        condemnation: u64,
    ) -> Result<(), CallError> {
        let mut nodes = self.nodes.lock();
        let Some(n) = nodes.get_mut(&node_name(&node.instance)) else {
            return Err(CallError::timed_out("a release", Duration::ZERO));
        };
        if n.answering == Answering::Silent {
            return Err(CallError::timed_out("a release", Duration::ZERO));
        }
        n.held
            .retain(|(o, id), _| !(o == origin && *id <= condemnation));
        n.forgotten.push((origin.to_owned(), condemnation));
        Ok(())
    }
}

/// A cell: a directory origin, the store, nodes, and collectors over them.
pub struct Cell {
    pub dir: tempfile::TempDir,
    pub origin: Origin,
    pub directory: DirectoryOrigin,
    pub clock: Arc<TestClock>,
    pub store: Arc<CellStore>,
    pub nodes: Arc<ModelNodes>,
}

pub fn name(n: u32) -> ObjectName {
    ObjectName::parse(&format!("sha256:{:064x}", u128::from(n) + 0xabc0_0000)).unwrap()
}

pub fn blob(n: u32) -> String {
    format!("blobs/{}", name(n))
}

pub fn settings(mode: Mode) -> CollectionSettings {
    CollectionSettings {
        mode,
        interval_secs: 1,
        lease_ttl_secs: 60,
        min_object_age_secs: 3_600,
        max_candidates: 10_000,
        call_timeout_secs: 5,
        delete_concurrency: 16,
        node_concurrency: 4,
    }
}

impl Cell {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let directory = DirectoryOrigin::new("o1", dir.path()).unwrap();
        let clock = Arc::new(TestClock::default());
        Cell {
            origin: Origin::Directory(directory.clone()),
            directory,
            store: Arc::new(CellStore::new(Arc::clone(&clock))),
            nodes: Arc::new(ModelNodes::default()),
            clock,
            dir,
        }
    }

    pub fn add_node(&self, id: &str) -> NodeInstanceKey {
        let instance = NodeInstanceKey::new(id.to_owned(), agentrun_identity::Uuid::now_v7());
        self.store.admit(AdmittedNode {
            instance: instance.clone(),
            control_address: format!("http://{id}.cell:7001"),
        });
        self.nodes.add(&instance);
        instance
    }

    pub fn collector(
        &self,
        holder: &str,
        settings: CollectionSettings,
    ) -> Collector<CellStore, ModelNodes> {
        Collector::new(
            holder.to_owned(),
            settings,
            self.origin.clone(),
            Arc::clone(&self.store),
            Arc::clone(&self.nodes),
            Arc::clone(&self.clock) as Arc<dyn agentrun_cp_collector::Clock>,
        )
    }

    pub fn path_of(&self, copy: &CopyKey) -> PathBuf {
        self.directory.path_of(&copy.key()).unwrap()
    }

    /// Uploads a new copy of `name`, `age` old.
    pub async fn upload(&self, name: ObjectName, age: Duration) -> CopyKey {
        let copy = CopyKey::Object(PhysicalCopy::mint(name));
        self.origin
            .put(&copy.key(), Bytes::from_static(b"bytes"))
            .await
            .unwrap();
        self.set_age(&copy, age);
        copy
    }

    /// Uploads the root of every record that has none on the origin, which [`Cell::publish`] leaves
    /// out: what a comparison with the origin reads.
    pub async fn upload_roots(&self) {
        for root in self.store.roots() {
            if !self.exists(&root) {
                let bytes = Bytes::from_static(b"root");
                self.origin.put(&root.key(), bytes).await.unwrap();
            }
        }
    }

    pub fn set_age(&self, copy: &CopyKey, age: Duration) {
        let file = std::fs::File::options()
            .write(true)
            .open(self.path_of(copy))
            .unwrap();
        // Upload times are on the cell's clock, as the collectors read it.
        file.set_modified(from_unix_ms(self.clock.now_ms()) - age)
            .unwrap();
    }

    /// Makes every stored copy older by `by`.
    pub fn age_all(&self, by: Duration) {
        for copy in self.stored() {
            let path = self.path_of(&copy);
            let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(modified - by).unwrap();
        }
    }

    pub fn exists(&self, copy: &CopyKey) -> bool {
        self.path_of(copy).exists()
    }

    /// Every copy the origin holds.
    pub fn stored(&self) -> BTreeSet<CopyKey> {
        let mut out = BTreeSet::new();
        let objects = self.dir.path().join("objects");
        if let Ok(entries) = std::fs::read_dir(&objects) {
            for entry in entries.flatten() {
                let key = format!("objects/{}", entry.file_name().to_string_lossy());
                if let Some(copy) = CopyKey::parse(&key) {
                    out.insert(copy);
                }
            }
        }
        out
    }

    /// A node's publication of `name`: the present copy if the store answers one, else a new
    /// upload; refused references upload again.
    pub async fn publish(&self, name: ObjectName, age_if_new: Duration) -> (u64, CopyKey) {
        if let Some(copy) = self.store.present_copy(&name)
            && self.exists(&copy)
            && let Ok(id) = self.store.ready(&[copy], &[])
        {
            return (id, copy);
        }
        let mut age = age_if_new;
        loop {
            let copy = self.upload(name, age).await;
            if let Ok(id) = self.store.ready(&[], &[copy]) {
                return (id, copy);
            }
            // The store refused the copy: a new upload, under a new key.
            age = Duration::ZERO;
        }
    }

    pub async fn round(&self, collector: &Collector<CellStore, ModelNodes>) -> RoundReport {
        collector.round().await.unwrap()
    }

    /// The invariant: every copy a live record names exists on the origin.
    pub fn check_live(&self) {
        for copy in self.store.live_copies() {
            assert!(
                self.exists(&copy),
                "a live record's copy {copy} was deleted"
            );
        }
    }
}

pub fn copy_object(copy: &CopyKey) -> String {
    object_key(copy)
}
