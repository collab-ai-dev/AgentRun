//! The cell's node registry as a replica holds it.
//!
//! Two sources name a node. The store's registry says which incarnation is registered, where it
//! answers and what it offers. The configuration says which incarnations this replica may call,
//! and with which tokens. [`NodeTable`] keeps both under one lock and derives the view the routes
//! read from them, so a reload and a registry read can end in either order. A registered node the
//! configuration does not admit stays known: its sandboxes exist, and only this replica cannot
//! ask for them.
//!
//! [`NodeRegistry`] follows the store: the whole registry once, then each second what changed
//! after its cursor. A quiet cell costs one empty answer a second whatever its size.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{NodeId, NodeTag, SandboxId, Uuid};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    NodeInstanceKey, NodeRecord, NodeRegistrySnapshot, NodeWatchBatch,
};
use agentrun_singleflight::{Flight, FlightGroup};
use ahash::{AHashMap, AHashSet};
use arc_swap::ArcSwap;
use parking_lot::Mutex;
use tokio::time::Instant;

use crate::clock::Clock;
use crate::discovery::Members;
use crate::metrics::{API_METRICS, REPLICA_METRICS, RegistryReadLabel, UnknownTagLabel};
use crate::nodes::{NodeAdmissions, NodeEntry};
use crate::store::StoreClient;

/// The most changes one read of the feed asks.
pub const WATCH_PAGE: usize = 256;

/// How long a replica follows the feed before it reads the whole registry again. The feed alone
/// is enough; the whole read finds a defect in it.
const WHOLE_READ_EVERY: Duration = Duration::from_secs(600);

/// How far apart the reads are that an unknown tag asks for.
const ASKED_READ_PAUSE: Duration = Duration::from_secs(1);

/// The oldest table that decides about an ID without a time hint.
const NO_HINT_TABLE_AGE: Duration = Duration::from_secs(10);

/// When a read of the registry was sent: the table then holds every registration the store had
/// answered before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadStart {
    /// On the replica's monotonic clock; `None` for a read of an earlier process.
    pub monotonic_ns: Option<u64>,
    /// On the wall clock, in Unix milliseconds: what the time in an ID is compared with.
    pub unix_ms: u64,
}

impl ReadStart {
    /// A read sent now.
    pub fn now(clock: &dyn Clock) -> Self {
        ReadStart {
            monotonic_ns: Some(clock.monotonic_ns()),
            unix_ms: clock.unix_ms(),
        }
    }
}

/// One snapshot of the node table.
#[derive(Debug, Default)]
pub struct NodeView {
    loaded: bool,
    revision: u64,
    by_id: AHashMap<NodeId, Arc<NodeEntry>>,
    known_since: AHashMap<NodeId, Instant>,
    by_tag: AHashMap<NodeTag, NodeId>,
    unadmitted: AHashMap<NodeTag, NodeId>,
    members: Arc<Members>,
}

impl NodeView {
    /// Whether a registry snapshot has been installed.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// The registry revision this view was derived at. A revision that changed no node of the
    /// view derives no new one.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// A node by ID.
    pub fn get(&self, node: &NodeId) -> Option<&Arc<NodeEntry>> {
        self.by_id.get(node)
    }

    /// Since when this replica knows of the present incarnation of `node`.
    pub fn known_since(&self, node: &NodeId) -> Option<Instant> {
        self.known_since.get(node).copied()
    }

    /// The node incarnation `(node, instance)`, if it is the admitted one.
    pub fn incarnation(&self, node: &str, instance: &Uuid) -> Option<&Arc<NodeEntry>> {
        let id = NodeId::parse(node).ok()?;
        self.by_id
            .get(&id)
            .filter(|entry| entry.instance == *instance)
    }

    /// The node a tag names.
    pub fn by_tag(&self, tag: &NodeTag) -> Option<&Arc<NodeEntry>> {
        self.by_tag.get(tag).and_then(|id| self.by_id.get(id))
    }

    /// Every node this replica may call, by ID.
    pub fn nodes(&self) -> impl Iterator<Item = &Arc<NodeEntry>> {
        self.by_id.values()
    }

    /// The registered nodes whose incarnation the configuration does not admit.
    pub fn unadmitted(&self) -> impl Iterator<Item = &NodeId> {
        self.unadmitted.values()
    }

    /// The cell's range members: the nodes that registered a peer endpoint.
    pub fn members(&self) -> &Members {
        &self.members
    }

    /// The number of nodes this replica may call.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether this replica may call no node.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

/// What the table says of a tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagNode {
    /// The node, which this replica may call.
    Node(Arc<NodeEntry>),
    /// The node is registered, and this replica's configuration does not admit its incarnation.
    NotCallable(NodeId),
    /// No registered node carries the tag.
    Unknown,
    /// The table may be older than the node.
    Behind,
}

/// What the registry says of an incarnation that an anchor names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incarnation {
    /// It is registered, and this replica may call it.
    Callable(Arc<NodeEntry>),
    /// It is registered, and this replica's configuration does not admit it.
    NotCallable,
    /// It is gone: a later one of its node replaced it, or its node has left. No VM of it runs.
    Withdrawn,
    /// The registry was not read.
    Unknown,
}

/// What the registry says of a node's incarnation that calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registered {
    /// It is the registered one.
    Yes,
    /// It was withdrawn, or a later one took its place: it never registers again.
    Withdrawn,
    /// The store holds nothing of it.
    No,
    /// The table may be older than its registration.
    Behind,
}

/// What became of a page of the feed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// It is applied, and the feed holds nothing more.
    Done,
    /// It is applied, and the feed holds more after it.
    More,
    /// It does not follow from what the table holds: the whole registry is read again.
    Refused(&'static str),
}

/// The registry's rows and the configuration's admissions.
#[derive(Debug, Default)]
struct Held {
    /// The registered incarnation of each node, by its ID.
    rows: BTreeMap<String, Row>,
    /// The latest incarnation of each node that was withdrawn.
    withdrawn: BTreeMap<String, Uuid>,
    admissions: Arc<NodeAdmissions>,
    /// Where the feed is read on from.
    cursor: FeedMark,
    /// The newest read that saw the whole registry.
    read: Option<ReadStart>,
    /// How often the rows changed.
    changes: u64,
}

#[derive(Debug)]
struct Row {
    record: NodeRecord,
    /// `None` where the record does not parse.
    entry: Option<Arc<NodeEntry>>,
    /// When the table first held this incarnation.
    since: Instant,
}

impl Row {
    fn of(record: NodeRecord, before: Option<&Row>) -> Self {
        let entry = NodeEntry::of_record(&record);
        if entry.is_none() {
            tracing::warn!(node = %record.instance.node_id, "a registry record does not parse");
        }
        // Who compares entries compares pointers first: an unchanged node keeps its own.
        let entry = match (entry, before.and_then(|row| row.entry.as_ref())) {
            (Some(new), Some(old)) if new == **old => Some(Arc::clone(old)),
            (new, _) => new.map(Arc::new),
        };
        let same = before.filter(|row| row.record.instance == record.instance);
        let since = same.map_or_else(Instant::now, |row| row.since);
        Row {
            record,
            entry,
            since,
        }
    }
}

/// Whether two rows give one entry.
fn alike(a: Option<&Row>, b: Option<&Row>) -> bool {
    match (
        a.and_then(|row| row.entry.as_ref()),
        b.and_then(|row| row.entry.as_ref()),
    ) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl Held {
    /// Whether this replica may call the incarnation of `row`.
    fn callable(&self, row: &Row) -> Incarnation {
        let admitted = row
            .entry
            .as_ref()
            .filter(|entry| self.admissions.instance(&entry.node_id) == Some(entry.instance));
        admitted.map_or(Incarnation::NotCallable, |entry| {
            Incarnation::Callable(Arc::clone(entry))
        })
    }

    /// Takes a registry row; answers whether the view changes with it.
    fn take(&mut self, record: NodeRecord) -> bool {
        let changed = self.replace(record);
        self.changes += u64::from(changed);
        changed
    }

    /// Notes an incarnation that was withdrawn; a later boot has the higher ID.
    fn withdraw(&mut self, record: &NodeRecord) {
        let instance = record.instance.instance_uid;
        self.withdrawn
            .entry(record.instance.node_id.clone())
            .and_modify(|last| *last = (*last).max(instance))
            .or_insert(instance);
    }

    fn replace(&mut self, record: NodeRecord) -> bool {
        let id = record.instance.node_id.clone();
        if !record.admitted {
            self.withdraw(&record);
        }
        let before = self.rows.remove(&id);
        if !record.admitted {
            // The end of an incarnation a newer one replaced already is no news.
            let replaced = before
                .as_ref()
                .is_some_and(|row| row.record.instance != record.instance);
            let changed = before.is_some() && !replaced;
            if let (true, Some(row)) = (replaced, before) {
                self.rows.insert(id, row);
            }
            return changed;
        }
        let row = Row::of(record, before.as_ref());
        let changed = !alike(before.as_ref(), Some(&row));
        self.rows.insert(id, row);
        changed
    }

    /// The view of what is held.
    fn view(&self) -> NodeView {
        let mut view = NodeView {
            loaded: self.read.is_some(),
            revision: self.cursor.revision,
            ..NodeView::default()
        };
        let mut tags: AHashSet<NodeTag> = AHashSet::new();
        let entries = self
            .rows
            .values()
            .filter_map(|row| Some((row.entry.as_ref()?, row.since)));
        for (entry, since) in entries {
            if !tags.insert(entry.tag) {
                tracing::warn!(tag = %entry.tag, "two nodes carry one tag; the first is kept");
                continue;
            }
            if self.admissions.instance(&entry.node_id) == Some(entry.instance) {
                view.by_tag.insert(entry.tag, entry.node_id.clone());
                view.by_id.insert(entry.node_id.clone(), Arc::clone(entry));
                view.known_since.insert(entry.node_id.clone(), since);
            } else {
                view.unadmitted.insert(entry.tag, entry.node_id.clone());
            }
        }
        view.members = Arc::new(Members::of(view.by_id.values()));
        view
    }
}

/// The node table: the registry's rows, the configuration's admissions, and the view of both.
#[derive(Debug, Default)]
pub struct NodeTable {
    view: ArcSwap<NodeView>,
    held: Mutex<Held>,
}

impl NodeTable {
    /// A table that is not loaded.
    pub fn new() -> Self {
        Self::default()
    }

    /// The current snapshot.
    pub fn view(&self) -> Arc<NodeView> {
        self.view.load_full()
    }

    /// The registry the table holds and the start of the newest read that saw all of it.
    pub fn registry(&self) -> Option<(NodeRegistrySnapshot, ReadStart)> {
        let held = self.held.lock();
        let read = held.read?;
        let nodes = held.rows.values().map(|row| row.record.clone()).collect();
        Some((
            NodeRegistrySnapshot {
                epoch: held.cursor.epoch.clone(),
                revision: held.cursor.revision,
                nodes,
            },
            read,
        ))
    }

    /// How often the registry the table holds changed: who keeps a copy keeps this with it.
    pub fn changes(&self) -> u64 {
        self.held.lock().changes
    }

    /// Takes the admissions of a configuration.
    pub fn set_admissions(&self, admissions: Arc<NodeAdmissions>) {
        let mut held = self.held.lock();
        held.admissions = admissions;
        self.publish(&held);
    }

    /// Installs the whole registry as `read` found it. A read that was sent before the newest one
    /// held is dropped: it may have left the store before what the table holds.
    pub fn install(&self, snapshot: NodeRegistrySnapshot, read: ReadStart) {
        let mut held = self.held.lock();
        if held
            .read
            .is_some_and(|newest| read.monotonic_ns < newest.monotonic_ns)
        {
            return;
        }
        let before = std::mem::take(&mut held.rows);
        held.withdrawn.clear();
        for record in snapshot.nodes {
            if record.admitted {
                let id = record.instance.node_id.clone();
                let row = Row::of(record, before.get(&id));
                held.rows.insert(id, row);
            } else {
                held.withdraw(&record);
            }
        }
        let gone = before.keys().filter(|id| !held.rows.contains_key(*id));
        let new = held
            .rows
            .iter()
            .filter(|(id, row)| !alike(before.get(*id), Some(row)));
        let changed = gone.count() + new.count();
        held.changes += u64::from(changed > 0);
        // The feed and the whole read answer the same registry at one revision.
        let found = FeedMark::new(snapshot.epoch, snapshot.revision);
        if changed > 0 && held.read.is_some() && held.cursor == found {
            tracing::warn!(
                nodes = changed,
                revision = snapshot.revision,
                "the registry's feed missed changes the whole registry holds"
            );
        }
        held.cursor = found;
        held.read = Some(read);
        self.publish(&held);
    }

    /// Applies a page of the feed, answered to `read`.
    pub fn apply(&self, batch: NodeWatchBatch, read: ReadStart) -> Applied {
        let mut held = self.held.lock();
        if batch.reset || batch.epoch != held.cursor.epoch {
            return Applied::Refused("the store's database is of another history: it was restored");
        }
        if held.read.is_none() || batch.requested_after != held.cursor.revision {
            return Applied::Refused("the page does not start where the table ends");
        }
        if batch.current_revision < held.cursor.revision {
            return Applied::Refused("the page ends before the table does");
        }
        let mut at = batch.requested_after;
        for event in &batch.events {
            if event.revision < at || event.revision > batch.current_revision {
                return Applied::Refused("the page is out of order");
            }
            at = event.revision;
        }
        let mut changed = false;
        for event in batch.events {
            changed |= held.take(event.node);
        }
        held.cursor.revision = batch.current_revision;
        if !batch.more {
            held.read = Some(read);
        }
        if changed {
            self.publish(&held);
        }
        if batch.more {
            Applied::More
        } else {
            Applied::Done
        }
    }

    /// Takes the row the store answered to a registration, ahead of the feed. A later incarnation
    /// of the node may have come by the feed already, and it stays: a later boot has the higher ID.
    pub fn learn(&self, record: NodeRecord) {
        let mut held = self.held.lock();
        let late = held
            .rows
            .get(&record.instance.node_id)
            .is_some_and(|row| row.record.instance.instance_uid > record.instance.instance_uid);
        if held.read.is_some() && !late && held.take(record) {
            self.publish(&held);
        }
    }

    /// What the table says of the incarnation `instance` of `node`; `None` where it holds neither
    /// it nor a later one.
    fn registered(&self, node: &NodeId, instance: Uuid) -> Option<Registered> {
        let held = self.held.lock();
        let row = held
            .rows
            .get(node.as_str())
            .map(|row| row.record.instance.instance_uid);
        if row == Some(instance) {
            return Some(Registered::Yes);
        }
        row.max(held.withdrawn.get(node.as_str()).copied())
            .is_some_and(|last| last >= instance)
            .then_some(Registered::Withdrawn)
    }

    /// Where the feed is read on from.
    fn cursor(&self) -> FeedMark {
        self.held.lock().cursor.clone()
    }

    /// The start of the newest read that saw the whole registry.
    fn read(&self) -> Option<ReadStart> {
        self.held.lock().read
    }

    fn publish(&self, held: &Held) {
        let view = held.view();
        REPLICA_METRICS
            .nodes_unadmitted
            .set(i64::try_from(view.unadmitted.len()).unwrap_or(i64::MAX));
        self.view.store(Arc::new(view));
    }

    /// What the table holds of `owner`; none where it holds neither that incarnation of the node
    /// nor a later one, which may be news that the table lacks.
    fn of_owner(&self, owner: &NodeInstanceKey) -> Option<Incarnation> {
        let held = self.held.lock();
        let row = held.rows.get(&owner.node_id)?;
        match row.record.instance.instance_uid.cmp(&owner.instance_uid) {
            std::cmp::Ordering::Less => None,
            std::cmp::Ordering::Greater => Some(Incarnation::Withdrawn),
            std::cmp::Ordering::Equal => Some(held.callable(row)),
        }
    }

    /// The incarnation of `node` that the table holds, whichever it is.
    fn newest(&self, node: &str) -> Option<Incarnation> {
        let held = self.held.lock();
        held.rows.get(node).map(|row| held.callable(row))
    }

    /// The node `tag` names in the table; `None` where it names none.
    fn tagged(&self, tag: &NodeTag) -> Option<TagNode> {
        let view = self.view.load();
        if let Some(node) = view.by_tag(tag) {
            return Some(TagNode::Node(Arc::clone(node)));
        }
        view.unadmitted
            .get(tag)
            .map(|node| TagNode::NotCallable(node.clone()))
    }
}

/// The replica's follower of the store's node registry.
#[derive(Debug)]
pub struct NodeRegistry {
    table: Arc<NodeTable>,
    store: Arc<StoreClient>,
    clock: Arc<dyn Clock>,
    /// How far the clock that wrote an ID may be from this replica's.
    clock_skew: Duration,
    reads: FlightGroup<(), Result<(), String>>,
    due: Mutex<Due>,
}

/// When the replica reads what nobody else asks it to, on its monotonic clock.
#[derive(Debug, Default)]
struct Due {
    /// The next read of the whole registry; `None` before the first.
    whole_ns: Option<u64>,
    /// The next read an unknown tag may ask for.
    asked_ns: u64,
}

/// The nanoseconds to the next whole read: 80% to 120% of [`WHOLE_READ_EVERY`], so that replicas
/// that started together do not go on reading together.
fn whole_pause() -> u64 {
    let spread = Uuid::now_v7().as_bytes()[15];
    ns(WHOLE_READ_EVERY.mul_f64(0.8 + 0.4 * f64::from(spread) / 255.0))
}

fn ns(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

impl NodeRegistry {
    /// A follower that keeps `table`.
    pub fn new(
        table: Arc<NodeTable>,
        store: Arc<StoreClient>,
        clock: Arc<dyn Clock>,
        clock_skew: Duration,
    ) -> Self {
        NodeRegistry {
            table,
            store,
            clock,
            clock_skew,
            reads: FlightGroup::new(),
            due: Mutex::default(),
        }
    }

    /// The table.
    pub fn table(&self) -> &Arc<NodeTable> {
        &self.table
    }

    /// How long ago the newest read that saw the whole registry was sent.
    pub fn age(&self) -> Option<Duration> {
        let read = self.table.read()?;
        let now = self.clock.unix_ms();
        Some(Duration::from_millis(now.saturating_sub(read.unix_ms)))
    }

    /// Brings the table up to the store: it then holds every registration the store answered
    /// before this call. One read runs at a time, and callers share one.
    pub async fn refresh(&self) -> Result<(), String> {
        // A read in flight may have left the store before what this caller must see. It waits
        // for that one's end, then takes the answer of the next, which began after its call.
        match self.reads.join(()) {
            Flight::Leader(leader) => return leader.complete(self.follow().await),
            Flight::Follower(earlier) => drop(earlier.await),
        }
        self.reads.run((), || self.follow()).await
    }

    /// Why the whole registry is read next, where it is.
    fn whole_due(&self) -> Option<RegistryReadLabel> {
        let read = self.table.read();
        // What an earlier process read may be of another database: the feed cannot tell.
        if read.is_none_or(|read| read.monotonic_ns.is_none()) {
            return Some(RegistryReadLabel::First);
        }
        let mut due = self.due.lock();
        let now = self.clock.monotonic_ns();
        let at = *due.whole_ns.get_or_insert_with(|| now + whole_pause());
        (now >= at).then_some(RegistryReadLabel::Periodic)
    }

    async fn follow(&self) -> Result<(), String> {
        let mut why = self.whole_due();
        if why.is_none() {
            loop {
                let cursor = self.table.cursor();
                let read = ReadStart::now(self.clock.as_ref());
                let batch = self
                    .store
                    .nodes_watch(&cursor, WATCH_PAGE)
                    .await
                    .map_err(|error| error.to_string())?;
                API_METRICS
                    .node_feed_rows_total
                    .add(batch.events.len() as u64);
                match self.table.apply(batch, read) {
                    Applied::Done => return Ok(()),
                    Applied::More => {}
                    Applied::Refused(reason) => {
                        tracing::warn!(reason, "the node registry is read whole again");
                        why = Some(RegistryReadLabel::Refused);
                        break;
                    }
                }
            }
        }
        let read = ReadStart::now(self.clock.as_ref());
        let snapshot = self
            .store
            .nodes_snapshot()
            .await
            .map_err(|error| error.to_string())?;
        if let Some(why) = why {
            API_METRICS.node_registry_reads_total.with(why).inc();
        }
        self.table.install(snapshot, read);
        self.due.lock().whole_ns = Some(self.clock.monotonic_ns() + whole_pause());
        Ok(())
    }

    /// The node the tag of `sandbox` names. A node registers before it mints an ID, so an ID
    /// older than the table's newest read has its node in the table, or its node has left. Only
    /// an ID that may be younger reads the registry, and at most once a second: a tenant writes
    /// any time into an ID it makes up.
    pub async fn tag_node(&self, sandbox: &SandboxId) -> TagNode {
        // The start is read before the table: the table is then never the older one.
        let read = self.table.read();
        if let Some(node) = self.table.tagged(&sandbox.tag()) {
            return node;
        }
        if self.covers(read, sandbox) {
            API_METRICS
                .unknown_tags_total
                .with(UnknownTagLabel::Absent)
                .inc();
            return TagNode::Unknown;
        }
        let found = if self.may_ask() && self.refresh().await.is_ok() {
            let read = self.table.read();
            self.table
                .tagged(&sandbox.tag())
                .or_else(|| self.covers(read, sandbox).then_some(TagNode::Unknown))
        } else {
            self.table.tagged(&sandbox.tag())
        };
        let node = found.unwrap_or(TagNode::Behind);
        let label = match node {
            TagNode::Unknown => UnknownTagLabel::Absent,
            TagNode::Behind => UnknownTagLabel::Behind,
            TagNode::Node(_) | TagNode::NotCallable(_) => UnknownTagLabel::Found,
        };
        API_METRICS.unknown_tags_total.with(label).inc();
        node
    }

    /// What became of the incarnation `owner`, which an anchor names. A node registers before an
    /// anchor can name it, so a read of the registry begun after the anchor's own that does not
    /// show it proves that it is gone; a table that is merely older proves nothing.
    pub async fn incarnation(&self, owner: &NodeInstanceKey) -> Incarnation {
        if let Some(known) = self.table.of_owner(owner) {
            return known;
        }
        if let Err(error) = self.refresh().await {
            tracing::debug!(node = %owner.node_id, error, "the registry was not read");
            return Incarnation::Unknown;
        }
        self.table.of_owner(owner).unwrap_or(Incarnation::Withdrawn)
    }

    /// The incarnation that `node` has now, for what its disks keep when it starts again; none
    /// where the table holds no such node. Ask it after [`NodeRegistry::incarnation`] of an earlier one.
    pub fn newest(&self, node: &str) -> Option<Incarnation> {
        self.table.newest(node)
    }

    /// What the store holds of the incarnation `instance` of `node`, which calls. A store that
    /// was restored may have lost its registration, and the node cannot know. The table may only
    /// be behind, so a registration it lacks is looked for in the store first, at most once a
    /// second for all nodes.
    pub async fn registered(&self, node: &NodeId, instance: Uuid) -> Registered {
        if let Some(held) = self.table.registered(node, instance) {
            return held;
        }
        if !self.may_ask() || self.refresh().await.is_err() {
            return Registered::Behind;
        }
        self.table
            .registered(node, instance)
            .unwrap_or(Registered::No)
    }

    /// Whether a read sent at `read` saw the node that minted `sandbox`, where it is registered
    /// at all. The time in the ID is a hint its writer chose, and it decides only this.
    fn covers(&self, read: Option<ReadStart>, sandbox: &SandboxId) -> bool {
        let Some(read) = read else {
            return false;
        };
        let skew = u64::try_from(self.clock_skew.as_millis()).unwrap_or(u64::MAX);
        match sandbox.time_hint_ms() {
            Some(minted) => minted <= read.unix_ms.saturating_sub(skew),
            None => self
                .age()
                .is_some_and(|age| age <= NO_HINT_TABLE_AGE.max(self.clock_skew)),
        }
    }

    fn may_ask(&self) -> bool {
        let now = self.clock.monotonic_ns();
        let mut due = self.due.lock();
        if now < due.asked_ns {
            return false;
        }
        due.asked_ns = now.saturating_add(ns(ASKED_READ_PAUSE));
        true
    }
}

#[cfg(test)]
#[path = "registry.test.rs"]
mod tests;
