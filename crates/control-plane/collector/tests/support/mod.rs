//! A model of the control store's collection logic, of nodes and of publication, over a real
//! directory origin, for the collection model tests.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime};

use agentrun_cp_collector::{
    AdmittedNode, CallError, CollectionSettings, Collector, ControlStore, Mode, NodeFleet,
    RoundReport, from_unix_ms, object_key, unix_ms,
};
use agentrun_internal_api::models::{
    Condemnation, CondemnationDecisionRequest, CondemnationList, CondemnationMode,
    CondemnationPurgeRequest, CondemnationRecordRequest, CondemnationState, NodeCondemnation,
    NodeCondemnationAck, NodeInstanceKey, ObjectReachAnswer, ObjectReachQuery, ReapLease,
    ReapLeaseClaim,
};
use agentrun_origin::{CopyKey, DirectoryOrigin, ObjectName, Origin, PhysicalCopy};
use bytes::Bytes;
use parking_lot::Mutex;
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

impl agentrun_cp_collector::Clock for TestClock {
    fn now(&self) -> SystemTime {
        from_unix_ms(self.now_ms())
    }
}

fn refuse(code: &str, message: &str) -> CallError {
    let status = match code {
        "not_found" => 404,
        "invalid_request" => 400,
        _ => 409,
    };
    CallError::refused("a store call", status, code, message, false)
}

#[derive(Clone, Debug)]
struct Tenure {
    holder: String,
    fence: u64,
    lease_until: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyState {
    Present,
    Condemned,
    Deleted,
}

#[derive(Clone, Debug)]
struct CopyRow {
    object: String,
    state: CopyState,
}

#[derive(Clone, Debug)]
pub struct Record {
    pub copies: Vec<CopyKey>,
    pub live: bool,
}

#[derive(Default)]
struct State {
    tenures: BTreeMap<String, Tenure>,
    copies: BTreeMap<CopyKey, CopyRow>,
    records: BTreeMap<u64, Record>,
    next_record: u64,
    condemnations: Vec<Condemnation>,
    admitted: Vec<AdmittedNode>,
    claims_by_holder: BTreeMap<String, u32>,
    decisions: u32,
    admit_before_decide: Vec<AdmittedNode>,
}

struct Stall {
    holder: String,
    nth: u32,
    reached: Arc<Notify>,
    release: Arc<Notify>,
}

/// The store's collection logic, kept in memory.
pub struct ModelStore {
    pub clock: Arc<TestClock>,
    state: Mutex<State>,
    stalls: Mutex<Vec<Stall>>,
}

fn rank(mode: CondemnationMode) -> u8 {
    match mode {
        CondemnationMode::DryRun => 0,
        CondemnationMode::Observe => 1,
        CondemnationMode::Enforce => 2,
    }
}

impl State {
    fn check_fence(
        &self,
        origin: &str,
        holder: &str,
        fence: u64,
        now: i64,
    ) -> Result<(), CallError> {
        let name = format!("collector:{origin}");
        match self.tenures.get(&name) {
            Some(t) if t.fence == fence && t.holder == holder && t.lease_until > now => Ok(()),
            Some(t) => Err(refuse(
                "lifecycle_conflict",
                &format!(
                    "fence {fence} of {holder} is not {}'s {}",
                    t.holder, t.fence
                ),
            )),
            None => Err(refuse("lifecycle_conflict", "no tenure")),
        }
    }

    fn reached(&self, object: &str) -> bool {
        self.records
            .values()
            .any(|r| r.live && r.copies.iter().any(|copy| object_key(copy) == object))
    }

    fn set_object(&mut self, object: &str, from: CopyState, to: CopyState) {
        for row in self.copies.values_mut() {
            if row.object == object && row.state == from {
                row.state = to;
            }
        }
    }

    /// Whether `copy`, uploaded at `uploaded_ms`, was taken by an unfinished condemnation.
    fn condemned_upload(&self, copy: &CopyKey, uploaded_ms: i64) -> bool {
        let object = object_key(copy);
        self.condemnations.iter().any(|c| {
            c.state != CondemnationState::Purged
                && c.mode != CondemnationMode::DryRun
                && c.listed_at >= uploaded_ms
                && c.candidates.contains(&object)
                && (c.state == CondemnationState::Recorded || c.doomed.contains(&object))
        })
    }

    fn give_up(&mut self, index: usize, now: i64) {
        let candidates = self.condemnations[index].candidates.clone();
        if self.condemnations[index].mode != CondemnationMode::DryRun {
            for object in &candidates {
                self.set_object(object, CopyState::Condemned, CopyState::Present);
            }
        }
        let c = &mut self.condemnations[index];
        c.state = CondemnationState::Purged;
        c.deleted = false;
        c.purged_at = Some(now);
    }
}

impl ModelStore {
    pub fn new(clock: Arc<TestClock>) -> Self {
        ModelStore {
            clock,
            state: Mutex::new(State {
                next_record: 1,
                ..State::default()
            }),
            stalls: Mutex::new(Vec::new()),
        }
    }

    pub fn admit(&self, node: AdmittedNode) {
        self.state.lock().admitted.push(node);
    }

    pub fn withdraw(&self, instance: &NodeInstanceKey) {
        self.state
            .lock()
            .admitted
            .retain(|n| &n.instance != instance);
    }

    /// Admits `node` just before the next decision reads the admitted incarnations.
    pub fn admit_before_decide(&self, node: AdmittedNode) {
        self.state.lock().admit_before_decide.push(node);
    }

    pub fn admitted(&self) -> Vec<AdmittedNode> {
        self.state.lock().admitted.clone()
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
        self.state
            .lock()
            .condemnations
            .iter()
            .find(|c| c.condemnation_id == id)
            .cloned()
    }

    pub fn condemnations_all(&self) -> Vec<Condemnation> {
        self.state.lock().condemnations.clone()
    }

    pub fn decisions(&self) -> u32 {
        self.state.lock().decisions
    }

    pub fn copy_state(&self, copy: &CopyKey) -> Option<CopyState> {
        self.state.lock().copies.get(copy).map(|r| r.state)
    }

    pub fn records(&self) -> BTreeMap<u64, Record> {
        self.state.lock().records.clone()
    }

    pub fn live_copies(&self) -> BTreeSet<CopyKey> {
        self.state
            .lock()
            .records
            .values()
            .filter(|r| r.live)
            .flat_map(|r| r.copies.iter().copied())
            .collect()
    }

    /// The present copy of `name`, as the store answers a publication.
    pub fn present_copy(&self, name: &ObjectName) -> Option<CopyKey> {
        let object = format!("blobs/{name}");
        self.state
            .lock()
            .copies
            .iter()
            .find(|(_, row)| row.object == object && row.state == CopyState::Present)
            .map(|(copy, _)| *copy)
    }

    /// The ready transition: a record naming `existing` copies (referenced: refused unless
    /// present) and `new` uploads (refused when a condemnation took them).
    pub fn ready(&self, existing: &[CopyKey], new: &[(CopyKey, i64)]) -> Result<u64, String> {
        let mut state = self.state.lock();
        for copy in existing {
            match state.copies.get(copy) {
                Some(row) if row.state == CopyState::Present => {}
                other => return Err(format!("{copy} is not present: {other:?}")),
            }
        }
        for (copy, uploaded) in new {
            if state.copies.contains_key(copy) || state.condemned_upload(copy, *uploaded) {
                return Err(format!("{copy} was condemned"));
            }
        }
        for (copy, _) in new {
            let object = object_key(copy);
            state.copies.insert(
                *copy,
                CopyRow {
                    object,
                    state: CopyState::Present,
                },
            );
        }
        let id = state.next_record;
        state.next_record += 1;
        let copies = existing
            .iter()
            .copied()
            .chain(new.iter().map(|(c, _)| *c))
            .collect();
        state.records.insert(id, Record { copies, live: true });
        Ok(id)
    }

    pub fn release(&self, record: u64) {
        if let Some(r) = self.state.lock().records.get_mut(&record) {
            r.live = false;
        }
    }
}

impl ControlStore for ModelStore {
    async fn claim_tenure(
        &self,
        name: &str,
        claim: ReapLeaseClaim,
    ) -> Result<ReapLease, CallError> {
        let stall = {
            let mut state = self.state.lock();
            let count = state
                .claims_by_holder
                .entry(claim.holder.clone())
                .or_insert(0);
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
        let now = self.clock.now_ms();
        let until = now + i64::try_from(claim.lease_ttl_secs * 1000).unwrap();
        let mut state = self.state.lock();
        let next = match state.tenures.get(name) {
            Some(t) if t.lease_until > now && t.holder == claim.holder => Tenure {
                lease_until: until.max(t.lease_until),
                ..t.clone()
            },
            Some(t) if t.lease_until > now => t.clone(),
            Some(t) => Tenure {
                holder: claim.holder.clone(),
                fence: t.fence + 1,
                lease_until: until,
            },
            None => Tenure {
                holder: claim.holder.clone(),
                fence: 1,
                lease_until: until,
            },
        };
        state.tenures.insert(name.to_owned(), next.clone());
        Ok(ReapLease::new(
            name.to_owned(),
            next.holder,
            next.fence,
            next.lease_until,
            now,
        ))
    }

    async fn condemnations(&self, origin: &str) -> Result<CondemnationList, CallError> {
        let state = self.state.lock();
        let mut out: Vec<Condemnation> = state
            .condemnations
            .iter()
            .filter(|c| c.origin_id == origin && c.state != CondemnationState::Purged)
            .cloned()
            .collect();
        if let Some(latest) = state
            .condemnations
            .iter()
            .filter(|c| c.origin_id == origin && c.state == CondemnationState::Purged)
            .max_by_key(|c| c.condemnation_id)
        {
            out.insert(0, latest.clone());
        }
        Ok(CondemnationList::new(out))
    }

    async fn reached(
        &self,
        _: &str,
        query: ObjectReachQuery,
    ) -> Result<ObjectReachAnswer, CallError> {
        assert!(
            query.keys.len() <= 1000,
            "a reach question names at most 1,000 keys"
        );
        let state = self.state.lock();
        Ok(ObjectReachAnswer::new(
            query
                .keys
                .into_iter()
                .filter(|k| state.reached(k))
                .collect(),
        ))
    }

    async fn record(
        &self,
        origin: &str,
        request: CondemnationRecordRequest,
    ) -> Result<Condemnation, CallError> {
        assert!(request.candidates.len() <= 50_000);
        let now = self.clock.now_ms();
        let mut state = self.state.lock();
        state.check_fence(origin, &request.holder, request.fence, now)?;
        let unfinished: Vec<usize> = (0..state.condemnations.len())
            .filter(|&i| state.condemnations[i].state != CondemnationState::Purged)
            .collect();
        for i in unfinished {
            let c = &state.condemnations[i];
            if c.holder == request.holder
                && c.fence == request.fence
                && c.listed_at == request.listed_at
                && c.mode == request.mode
            {
                return Ok(c.clone());
            }
            if rank(request.mode) < rank(c.mode) {
                state.give_up(i, now);
                continue;
            }
            return Err(refuse("lifecycle_conflict", "a condemnation is unfinished"));
        }
        let candidates: Vec<String> = request
            .candidates
            .iter()
            .filter(|k| !state.reached(k))
            .cloned()
            .collect();
        let id = state
            .condemnations
            .iter()
            .map(|c| c.condemnation_id)
            .max()
            .unwrap_or(0)
            + 1;
        if request.mode != CondemnationMode::DryRun {
            for object in &candidates {
                state.set_object(object, CopyState::Present, CopyState::Condemned);
            }
        }
        let c = Condemnation::new(
            origin.to_owned(),
            id,
            request.fence,
            request.holder.clone(),
            request.mode,
            CondemnationState::Recorded,
            request.listed_at,
            candidates,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            false,
            now,
            None,
            None,
        );
        state.condemnations.push(c.clone());
        Ok(c)
    }

    async fn decide(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationDecisionRequest,
    ) -> Result<Condemnation, CallError> {
        let now = self.clock.now_ms();
        let mut state = self.state.lock();
        let late = std::mem::take(&mut state.admit_before_decide);
        state.admitted.extend(late);
        state.check_fence(origin, &request.holder, request.fence, now)?;
        let index = state
            .condemnations
            .iter()
            .position(|c| c.condemnation_id == condemnation)
            .ok_or_else(|| refuse("not_found", "no such condemnation"))?;
        match state.condemnations[index].state {
            CondemnationState::Decided => return Ok(state.condemnations[index].clone()),
            CondemnationState::Purged => return Err(refuse("lifecycle_conflict", "purged")),
            CondemnationState::Recorded => {}
        }
        let mut admitted: Vec<String> = state
            .admitted
            .iter()
            .map(|n| format!("{}/{}", n.instance.node_id, n.instance.instance_uid))
            .collect();
        admitted.sort();
        let mut acknowledged: Vec<String> = request
            .acknowledged
            .iter()
            .map(|n| format!("{}/{}", n.node_id, n.instance_uid))
            .collect();
        acknowledged.sort();
        acknowledged.dedup();
        if acknowledged != admitted {
            return Err(refuse(
                "lifecycle_conflict",
                "the acknowledgements are not from exactly the admitted incarnations",
            ));
        }
        let candidates = state.condemnations[index].candidates.clone();
        let mut doomed = Vec::new();
        for object in candidates {
            if request.claimed.contains(&object) || state.reached(&object) {
                if state.condemnations[index].mode != CondemnationMode::DryRun {
                    state.set_object(&object, CopyState::Condemned, CopyState::Present);
                }
            } else {
                doomed.push(object);
            }
        }
        state.decisions += 1;
        let c = &mut state.condemnations[index];
        c.doomed = doomed;
        c.acknowledged = request.acknowledged;
        c.state = CondemnationState::Decided;
        c.decided_at = Some(now);
        Ok(c.clone())
    }

    async fn purge(
        &self,
        origin: &str,
        condemnation: u64,
        request: CondemnationPurgeRequest,
    ) -> Result<Condemnation, CallError> {
        let now = self.clock.now_ms();
        let mut state = self.state.lock();
        state.check_fence(origin, &request.holder, request.fence, now)?;
        let index = state
            .condemnations
            .iter()
            .position(|c| c.condemnation_id == condemnation)
            .ok_or_else(|| refuse("not_found", "no such condemnation"))?;
        let c = state.condemnations[index].clone();
        if c.state == CondemnationState::Purged {
            if c.deleted == request.deleted {
                return Ok(c);
            }
            return Err(refuse("lifecycle_conflict", "purged"));
        }
        if !request.deleted {
            state.give_up(index, now);
            return Ok(state.condemnations[index].clone());
        }
        if c.state != CondemnationState::Decided || c.mode != CondemnationMode::Enforce {
            return Err(refuse(
                "lifecycle_conflict",
                "only a decided enforce condemnation deletes",
            ));
        }
        for object in &c.doomed {
            state.set_object(object, CopyState::Condemned, CopyState::Deleted);
        }
        let c = &mut state.condemnations[index];
        c.state = CondemnationState::Purged;
        c.deleted = true;
        c.purged_at = Some(now);
        Ok(c.clone())
    }

    async fn admitted_nodes(&self) -> Result<Vec<AdmittedNode>, CallError> {
        Ok(self.state.lock().admitted.clone())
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
    pub held: BTreeMap<(String, u64), (CondemnationMode, Vec<String>)>,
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
            .any(|(_, candidates)| candidates.iter().any(|c| c == object));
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
                    .filter(|c| n.claims.contains(*c))
                    .cloned()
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

/// A cell: a directory origin, the store model, nodes, and collectors over them.
pub struct Cell {
    pub dir: tempfile::TempDir,
    pub origin: Origin,
    pub directory: DirectoryOrigin,
    pub clock: Arc<TestClock>,
    pub store: Arc<ModelStore>,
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
            store: Arc::new(ModelStore::new(Arc::clone(&clock))),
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
    ) -> Collector<ModelStore, ModelNodes> {
        Collector::new(
            holder.to_owned(),
            settings,
            self.origin.clone(),
            Arc::clone(&self.store),
            Arc::clone(&self.nodes),
            Arc::clone(&self.clock) as Arc<dyn agentrun_cp_collector::Clock>,
        )
    }

    fn path(&self, copy: &CopyKey) -> PathBuf {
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

    pub fn set_age(&self, copy: &CopyKey, age: Duration) {
        let file = std::fs::File::options()
            .write(true)
            .open(self.path(copy))
            .unwrap();
        // Upload times are on the cell's clock, as the collectors read it.
        file.set_modified(from_unix_ms(self.clock.now_ms()) - age)
            .unwrap();
    }

    /// Makes every stored copy older by `by`.
    pub fn age_all(&self, by: Duration) {
        for copy in self.stored() {
            let path = self.path(&copy);
            let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(modified - by).unwrap();
        }
    }

    pub fn uploaded_ms(&self, copy: &CopyKey) -> i64 {
        unix_ms(
            std::fs::metadata(self.path(copy))
                .unwrap()
                .modified()
                .unwrap(),
        )
    }

    pub fn exists(&self, copy: &CopyKey) -> bool {
        self.path(copy).exists()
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
            let uploaded = self.uploaded_ms(&copy);
            if let Ok(id) = self.store.ready(&[], &[(copy, uploaded)]) {
                return (id, copy);
            }
            // The store refused the copy: a new upload, under a new key.
            age = Duration::ZERO;
        }
    }

    pub async fn round(&self, collector: &Collector<ModelStore, ModelNodes>) -> RoundReport {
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
