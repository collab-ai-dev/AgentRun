//! The replica's fact streams: one to each node it may call, on which the node reports itself.
//!
//! What a node says of its sandboxes goes two ways. Its **roster** is kept as the node said it.
//! The **directory** takes from it only what the node may say: an entry at tenancy 0 whose tag is
//! the node's own, and a restored one after an anchor named this node at this tenancy. A roster is
//! kept across a lost stream, so the next one shows what ended meanwhile. What a node says it can
//! serve its peers goes to the provider index, and leaves it when the stream ends.
//!
//! A node that was cut off may come back with runs that their sandboxes have left. The anchors tell
//! them apart, and such a run is ended.
//!
//! Four tasks run it. The supervisor holds one stream to each node of the table. The checker reads
//! the anchors of restored sandboxes that a roster claims. The keeper walks the directory in 256
//! steps: it renews what the rosters hold in the shared directory, and drops what they do not. The
//! last tells the nodes to end the runs that are nobody's any more.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_cp_derived::local_view::{Held, Put, Write};
use agentrun_cp_derived::{Answer, HintState, Owner, Warm};
use agentrun_cp_rules::runs::{Run, Verdict, judge};
use agentrun_fact_wire::follow::{Ask, FactSink, Outbound, Redial, StreamEnd, follow, spread};
use agentrun_fact_wire::node::v1::StateSection;
use agentrun_fact_wire::{
    FactConsumer, FactEvent, RosterEntry, RosterOutcome, RosterSnapshot, gone,
};
use agentrun_identity::{InstanceId, NodeId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models::NodeInstanceKey;
use agentrun_scheduling::NodeKey;
use agentrun_tls::PooledConnector;
use ahash::{AHashMap, AHashSet};
use futures_util::future::join_all;
use parking_lot::Mutex;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::Instant;
use tower::ServiceExt;

use crate::clock::Clock;
use crate::derived::Derived;
use crate::discovery::ProviderIndex;
use crate::metrics::{ClaimLabel, REPLICA_METRICS, RosterFrameLabel, StreamLabel};
use crate::nodes::{NodeClient, NodeEntry, NodeTable, NodeView};
use crate::obsolete::{ObsoleteRun, ObsoleteRuns};
use crate::owner::instance_text;
use crate::store::StoreClient;

/// The sections of a node's state that no other stream of this process carries.
const SECTIONS: [StateSection; 3] = [
    StateSection::Host,
    StateSection::Mounts,
    StateSection::RangeProvider,
];

/// How often the supervisor compares its streams with the node table.
const SUPERVISE: Duration = Duration::from_secs(1);

/// The first and the longest pause before a node is dialled again.
const REDIAL: (Duration, Duration) = (Duration::from_secs(2), Duration::from_secs(15));

/// The nodes dialled at a time.
const DIALS: usize = 64;

/// The nodes above which a replica that starts spreads its dials over a second.
const SPREAD_ABOVE: usize = 256;

/// The claims that wait for their anchor, and the anchors read at a time.
const CLAIMS_MAX: usize = 4_096;
const CLAIMS_AT_ONCE: usize = 8;

/// The first and the longest pause while the store reads no anchor.
const CLAIM_PAUSES: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(60));

/// A node that nothing was heard of for so long may have been given up, and its sandboxes with it,
/// those that no restore ever moved too: as it comes back, the anchor of each is read once.
const GIVEN_UP: Duration = Duration::from_secs(600);

/// The way to a node's fact service.
pub type FactChannel = tower::util::BoxCloneSyncService<
    http::Request<tonic::body::Body>,
    http::Response<tonic::body::Body>,
    tonic::Status,
>;

/// How a replica reaches the fact service of a node.
pub trait FactDialer: Send + Sync + 'static {
    /// The channel to the service at `address` (`host:port`).
    fn channel(&self, address: &str) -> Result<FactChannel, String>;
}

/// The dialer over the process's mutual-TLS pool.
#[derive(Debug)]
pub struct TlsFactDialer {
    pool: PooledConnector<tonic::body::Body>,
}

impl TlsFactDialer {
    /// A dialer over `pool`.
    pub fn new(pool: PooledConnector<tonic::body::Body>) -> Self {
        TlsFactDialer { pool }
    }
}

impl FactDialer for TlsFactDialer {
    fn channel(&self, address: &str) -> Result<FactChannel, String> {
        let origin = format!("https://{address}")
            .parse::<http::Uri>()
            .map_err(|error| format!("the fact address does not read: {error}"))?;
        let channel = self.pool.grpc(&origin).map_err(|error| error.to_string())?;
        let channel = channel
            .map_response(|answer: http::Response<_>| answer.map(tonic::body::Body::new))
            .map_err(tonic::Status::from_error);
        Ok(FactChannel::new(channel))
    }
}

/// What a node's stream has said, and whether it is still open.
#[derive(Debug)]
struct Said {
    roster: Option<Roster>,
    live: bool,
    /// Since when nothing is heard of it, where `live` is not set.
    lost: Instant,
    /// The sandboxes it came back with whose anchors are still to be read.
    unproven: AHashSet<SandboxId>,
}

impl Said {
    /// Of a node of which nothing was heard, as far back as this replica knows.
    fn unheard(since: Instant) -> Self {
        Said {
            roster: None,
            live: false,
            lost: since,
            unproven: AHashSet::new(),
        }
    }

    fn stop(&mut self) {
        if std::mem::take(&mut self.live) {
            self.lost = Instant::now();
        }
    }
}

#[derive(Clone, Debug)]
struct Roster {
    set: RosterSnapshot,
    /// The node's sequence the set stands at.
    cursor: u64,
}

/// One node incarnation the replica follows.
#[derive(Debug)]
struct Node {
    entry: Arc<NodeEntry>,
    owner: Owner,
    said: Mutex<Said>,
}

/// A restored sandbox that a node's roster claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Claim {
    sandbox: SandboxId,
    tenancy: u64,
}

#[derive(Debug, Default)]
struct Claims {
    queue: VecDeque<(Arc<Node>, Claim)>,
    waiting: AHashSet<(NodeId, Claim)>,
    /// Nodes with claims that found no room: their rosters are read again.
    rescan: AHashSet<NodeId>,
}

/// The replica's fact streams and what they keep.
pub struct FactPlane {
    dialer: Option<Arc<dyn FactDialer>>,
    /// The name this replica gives its streams.
    consumer_id: String,
    table: Arc<NodeTable>,
    client: Arc<NodeClient>,
    store: Arc<StoreClient>,
    derived: Arc<Derived>,
    clock: Arc<dyn Clock>,
    /// Which nodes hold what their peers read.
    providers: ProviderIndex,
    /// The followed nodes, by their IDs: one incarnation of each.
    nodes: Mutex<AHashMap<NodeId, Arc<Node>>>,
    dials: Arc<Semaphore>,
    claims: Mutex<Claims>,
    claimed: Notify,
    obsolete: ObsoleteRuns,
    started: Instant,
}

impl std::fmt::Debug for FactPlane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FactPlane")
            .field("consumer_id", &self.consumer_id)
            .field("nodes", &self.nodes.lock().len())
            .finish_non_exhaustive()
    }
}

/// The hint of a roster entry's state.
pub(crate) fn hint_of(state: u8) -> HintState {
    match state {
        // Creating, restoring, resuming.
        1 | 2 | 7 => HintState::Restoring,
        // Paused, archiving.
        6 | 11 => HintState::Paused,
        _ => HintState::Running,
    }
}

/// The removal of a run at whatever sequence a copy of it has: another replica may hold a copy
/// that is newer than the last this one saw.
fn removal<'a>(owner: &'a Owner, entry: &RosterEntry) -> Write<'a> {
    Write {
        sandbox: entry.sandbox(),
        owner,
        tenancy: entry.canonical.tenancy,
        seq: u64::MAX,
        put: None,
    }
}

impl Node {
    fn publication<'a>(&'a self, entry: &RosterEntry, taken: bool) -> Write<'a> {
        Write {
            sandbox: entry.sandbox(),
            owner: &self.owner,
            tenancy: entry.canonical.tenancy,
            seq: entry.canonical.roster_seq,
            put: Some(Put {
                data_plane_address: &self.entry.data_plane_address,
                state: hint_of(entry.canonical.state),
                warm: taken.then_some(Warm::Taken),
            }),
        }
    }

    /// Whether `held` is this node's run at the tenancy of `entry`: an anchor or this replica's
    /// own verb put it there.
    fn vouched(&self, held: Option<Held<'_>>, tenancy: u64) -> bool {
        held.is_some_and(|held| held.tenancy() == tenancy && *held.owner() == self.owner)
    }
}

impl FactPlane {
    /// A plane over the replica's node table, clients and directory. Without a `dialer` no node is
    /// followed, and every node may hold any tenant.
    pub fn new(
        dialer: Option<Arc<dyn FactDialer>>,
        replica: &str,
        table: Arc<NodeTable>,
        client: Arc<NodeClient>,
        store: Arc<StoreClient>,
        derived: Arc<Derived>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        // The wire takes 64 bytes of a small alphabet.
        let name: String = replica
            .chars()
            .map(|c| match c.to_ascii_lowercase() {
                c @ ('a'..='z' | '0'..='9' | '.' | '_' | '-') => c,
                _ => '-',
            })
            .take(60)
            .collect();
        FactPlane {
            obsolete: ObsoleteRuns::new(Arc::clone(&client), Arc::clone(&table)),
            started: Instant::now(),
            dialer,
            consumer_id: format!("api-{name}"),
            table,
            client,
            store,
            derived,
            clock,
            providers: ProviderIndex::default(),
            nodes: Mutex::default(),
            dials: Arc::new(Semaphore::new(DIALS)),
            claims: Mutex::default(),
            claimed: Notify::new(),
        }
    }

    fn node(&self, id: &NodeId, instance: &Uuid) -> Option<Arc<Node>> {
        let nodes = self.nodes.lock();
        let node = nodes.get(id)?;
        (node.entry.instance == *instance).then(|| Arc::clone(node))
    }

    /// Whether `node` may hold a sandbox of `tenant` that is not idle stock: its roster says so,
    /// or this replica has not read its roster yet. A lost stream leaves the last roster.
    pub fn may_hold(&self, node: &NodeEntry, tenant: &TenantId) -> bool {
        self.may_hold_by(node, tenant, |_| true)
    }

    /// The same for who must miss nothing: a roster whose stream is lost says nothing of what came
    /// since.
    pub fn may_hold_now(&self, node: &NodeEntry, tenant: &TenantId) -> bool {
        self.may_hold_by(node, tenant, |said| said.live)
    }

    fn may_hold_by(
        &self,
        node: &NodeEntry,
        tenant: &TenantId,
        trusts: impl FnOnce(&Said) -> bool,
    ) -> bool {
        self.node(&node.node_id, &node.instance).is_none_or(|node| {
            let said = node.said.lock();
            !trusts(&said)
                || said
                    .roster
                    .as_ref()
                    .is_none_or(|roster| roster.set.holds_beyond_stock(tenant))
        })
    }

    /// Which nodes hold what their peers read.
    pub fn providers(&self) -> &ProviderIndex {
        &self.providers
    }

    /// Holds one stream to each node of the table that states a fact address, until dropped.
    pub async fn supervise(self: Arc<Self>) {
        if self.dialer.is_none() {
            tracing::warn!("no [tls]: no fact stream is dialled, and a list asks every node");
            std::future::pending::<()>().await;
        }
        let mut streams: AHashMap<NodeId, AbortHandle> = AHashMap::new();
        let mut tasks = JoinSet::new();
        let mut tick = tokio::time::interval(SUPERVISE);
        loop {
            tick.tick().await;
            while tasks.try_join_next().is_some() {}
            self.reconcile(&mut streams, &mut tasks);
        }
    }

    fn reconcile(
        self: &Arc<Self>,
        streams: &mut AHashMap<NodeId, AbortHandle>,
        tasks: &mut JoinSet<()>,
    ) {
        let view = self.table.view();
        if !view.is_loaded() {
            return;
        }
        let starting = streams.is_empty() && view.len() > SPREAD_ABOVE;
        let mut left = Vec::new();
        // What a node said stays when only its registry row changed.
        let mut kept: AHashMap<NodeId, Said> = AHashMap::new();
        {
            let mut nodes = self.nodes.lock();
            nodes.retain(|id, node| {
                let now = view.get(id);
                // An entry keeps its pointer while the registry says the same of the node.
                if now.is_some_and(|now| Arc::ptr_eq(now, &node.entry)) {
                    return true;
                }
                if let Some(stream) = streams.remove(id) {
                    stream.abort();
                }
                if now.is_none_or(|now| now.instance != node.entry.instance) {
                    left.push(node.owner.clone());
                } else {
                    let mut said = node.said.lock();
                    said.stop();
                    let said = std::mem::replace(&mut *said, Said::unheard(self.started));
                    kept.insert(id.clone(), said);
                }
                false
            });
            for entry in view.nodes().filter(|entry| entry.fact_address.is_some()) {
                // A task that ended by a panic is started again.
                if streams
                    .get(&entry.node_id)
                    .is_some_and(|stream| !stream.is_finished())
                {
                    continue;
                }
                let node = nodes.entry(entry.node_id.clone()).or_insert_with(|| {
                    Arc::new(Node {
                        entry: Arc::clone(entry),
                        owner: Owner {
                            node_id: entry.node_id.to_string(),
                            instance: instance_text(&entry.instance),
                        },
                        said: Mutex::new(
                            kept.remove(&entry.node_id)
                                .unwrap_or_else(|| Said::unheard(self.started)),
                        ),
                    })
                });
                let wait = if starting {
                    spread(Duration::from_millis(500), 1.0)
                } else {
                    Duration::ZERO
                };
                let stream = Arc::clone(self).follow_node(Arc::clone(node), wait);
                streams.insert(entry.node_id.clone(), tasks.spawn(stream));
            }
        }
        for owner in left {
            let rows = self.derived.view().remove_owner(&owner);
            tracing::info!(node = %owner.node_id, rows, "a node incarnation left the directory");
        }
        self.note_streams();
    }

    /// How many of the followed nodes stated their roster since the replica started, and how many
    /// it follows. While the first is lower, a list or a lookup may miss what a node holds.
    pub fn reported(&self) -> (usize, usize) {
        let nodes = self.nodes.lock();
        let said = |node: &&Arc<Node>| node.said.lock().roster.is_some();
        (nodes.values().filter(said).count(), nodes.len())
    }

    fn note_streams(&self) {
        let (reported, admitted) = self.reported();
        let nodes = self.nodes.lock();
        let open = nodes.values().filter(|node| node.said.lock().live).count();
        for (gauge, count) in [
            (&REPLICA_METRICS.api_nodes_admitted, admitted),
            (&REPLICA_METRICS.api_nodes_reported, reported),
        ] {
            gauge.set(i64::try_from(count).unwrap_or(i64::MAX));
        }
        for (label, count) in [
            (StreamLabel::Open, open),
            (StreamLabel::Closed, nodes.len() - open),
        ] {
            REPLICA_METRICS
                .fact_streams
                .with(label)
                .set(i64::try_from(count).unwrap_or(i64::MAX));
        }
    }

    async fn follow_node(self: Arc<Self>, node: Arc<Node>, wait: Duration) {
        let mut redial = Redial::new(REDIAL.0, REDIAL.1);
        tokio::time::sleep(wait).await;
        loop {
            let opened = AtomicBool::new(false);
            let end = self.stream(&node, &opened).await;
            node.said.lock().stop();
            tracing::debug!(node = %node.entry.node_id, reason = %end, "a fact stream ended");
            match end {
                StreamEnd::DigestMismatch => frame_seen(RosterFrameLabel::DigestMismatch),
                StreamEnd::RosterGap(_) => frame_seen(RosterFrameLabel::Gap),
                _ => {}
            }
            tokio::time::sleep(redial.pause(opened.load(Ordering::Relaxed))).await;
        }
    }

    async fn stream(&self, node: &Arc<Node>, opened: &AtomicBool) -> StreamEnd {
        let entry = &node.entry;
        let failed = |why: String| StreamEnd::Transport(why);
        let (Some(dialer), Some(address)) = (&self.dialer, &entry.fact_address) else {
            return failed("the node states no fact address".to_owned());
        };
        // A reload may have replaced the token since the last dial.
        let admissions = self.client.admissions();
        let Some(token) = admissions.control_token(&entry.node_id, &entry.instance) else {
            return failed("the configuration does not admit the node".to_owned());
        };
        let Ok(permit) = Arc::clone(&self.dials).acquire_owned().await else {
            return failed("the replica stops".to_owned());
        };
        let channel = match dialer.channel(address) {
            Ok(channel) => channel,
            Err(why) => return failed(why),
        };
        let key = NodeKey::new(entry.node_id.clone(), InstanceId::from_uuid(entry.instance));
        let ask = Ask {
            node: &key,
            tag: entry.tag,
            consumer_id: &self.consumer_id,
            sections: &SECTIONS,
            beat: Duration::from_secs(5),
            ends_silent: true,
        };
        let mut reader = Reader {
            plane: self,
            node,
            opened,
            dial: Some(permit),
            stated: None,
        };
        follow(channel, &token, ask, &mut reader).await
    }

    /// Takes a whole roster or a change of one.
    fn take(&self, node: &Arc<Node>, consumer: &FactConsumer, outcome: &RosterOutcome) {
        let Some(view) = consumer.roster().filter(|view| view.is_initialized()) else {
            return;
        };
        let now = Roster {
            set: view.snapshot(),
            cursor: view.cursor(),
        };
        let before = {
            let mut said = node.said.lock();
            if !said.live && said.lost.elapsed() >= GIVEN_UP {
                let own = |entry: &&RosterEntry| {
                    entry.own_tag && entry.canonical.tenancy == 0 && !entry.is_stock()
                };
                said.unproven = now
                    .set
                    .iter()
                    .filter(own)
                    .map(RosterEntry::sandbox)
                    .collect();
            }
            said.live = true;
            said.roster.replace(now.clone())
        };
        let ended;
        let (upserted, removed, whole) = match outcome {
            RosterOutcome::Applied { upserted, removed } => (upserted, removed, false),
            RosterOutcome::Reset { upserted, .. } => {
                // The reader of a new stream held nothing: what the last one left tells what
                // ended meanwhile.
                ended = before
                    .as_ref()
                    .map(|before| gone(&before.set, &now.set))
                    .unwrap_or_default();
                (upserted, &ended, before.is_none())
            }
            _ => return,
        };
        self.publish(node, before.as_ref(), upserted, removed, whole);
    }

    /// Applies a change of a node's roster to the directory, removals first. The shared directory
    /// takes the change as well, but not the `whole` first roster of a node: a replica that starts
    /// would send the cell's every sandbox at once, and the keeper sends them spread in time.
    fn publish(
        &self,
        node: &Arc<Node>,
        before: Option<&Roster>,
        upserted: &[RosterEntry],
        removed: &[RosterEntry],
        whole: bool,
    ) {
        let own = |entry: &&RosterEntry| entry.own_tag || entry.canonical.tenancy > 0;
        let mut writes: Vec<Write<'_>> = Vec::with_capacity(upserted.len() + removed.len());
        writes.extend(
            removed
                .iter()
                .filter(own)
                .map(|entry| removal(&node.owner, entry)),
        );
        let directory = self.derived.view().snapshot();
        let unproven = node.said.lock().unproven.clone();
        let mut claims = Vec::new();
        let mut foreign = 0;
        for entry in upserted {
            let tenancy = entry.canonical.tenancy;
            if tenancy == 0 && !entry.own_tag {
                foreign += 1;
            } else if entry.is_stock() {
                // Idle stock is nobody's sandbox yet: no route leads to it.
            } else if tenancy > 0 && !node.vouched(directory.find(&entry.sandbox()), tenancy) {
                claims.push(Claim {
                    sandbox: entry.sandbox(),
                    tenancy,
                });
            } else {
                let sandbox = entry.sandbox();
                let moved = || {
                    directory
                        .find(&sandbox)
                        .is_some_and(|held| held.tenancy() > 0)
                };
                if tenancy == 0 && (unproven.contains(&sandbox) || moved()) {
                    claims.push(Claim { sandbox, tenancy });
                }
                let taken = before
                    .and_then(|before| before.set.get(&sandbox))
                    .is_some_and(RosterEntry::is_stock);
                writes.push(node.publication(entry, taken));
            }
        }
        if foreign > 0 {
            REPLICA_METRICS.directory_foreign_tag_total.add(foreign);
            tracing::warn!(
                node = %node.entry.node_id,
                sandboxes = foreign,
                "a node reports sandboxes that another node created and nothing moved"
            );
        }
        self.write(node, &writes, !whole);
        self.claim(node, claims);
    }

    fn write(&self, node: &Node, writes: &[Write<'_>], shared: bool) {
        let answers = self.derived.write(writes, shared);
        let conflicts = answers.iter().filter(|a| **a == Answer::Conflict).count();
        if conflicts > 0 {
            tracing::warn!(
                node = %node.entry.node_id,
                conflicts,
                "two nodes report one run at one tenancy: its anchor decides"
            );
        }
    }

    fn claim(&self, node: &Arc<Node>, claims: Vec<Claim>) {
        if claims.is_empty() {
            return;
        }
        let mut held = self.claims.lock();
        let id = &node.entry.node_id;
        for claim in claims {
            if held.queue.len() >= CLAIMS_MAX {
                held.rescan.insert(id.clone());
                break;
            }
            if held.waiting.insert((id.clone(), claim)) {
                held.queue.push_back((Arc::clone(node), claim));
            }
        }
        drop(held);
        self.claimed.notify_one();
    }

    /// Reads the anchors of the restored sandboxes that rosters claim, until dropped.
    pub async fn check_claims(self: Arc<Self>) {
        let mut pause = CLAIM_PAUSES.0;
        loop {
            let batch = self.next_claims();
            if batch.is_empty() {
                self.claimed.notified().await;
                continue;
            }
            let checks = batch.into_iter().map(|(node, claim)| {
                let this = &self;
                async move {
                    let answered = this.check(&node, claim).await;
                    (node, claim, answered)
                }
            });
            let mut failed = false;
            for (node, claim, answered) in join_all(checks).await {
                if let Err(error) = answered {
                    tracing::debug!(sandbox = %claim.sandbox, %error, "a claim waits for the store");
                    failed = true;
                    self.claim(&node, vec![claim]);
                }
            }
            if failed {
                tokio::time::sleep(spread(pause, 0.25)).await;
                pause = (pause * 2).min(CLAIM_PAUSES.1);
            } else {
                pause = CLAIM_PAUSES.0;
            }
        }
    }

    fn next_claims(&self) -> Vec<(Arc<Node>, Claim)> {
        let mut rescans = Vec::new();
        let batch = {
            let mut held = self.claims.lock();
            if held.queue.is_empty() && !held.rescan.is_empty() {
                rescans.extend(std::mem::take(&mut held.rescan));
            }
            let take = held.queue.len().min(CLAIMS_AT_ONCE);
            let batch: Vec<_> = held.queue.drain(..take).collect();
            for (node, claim) in &batch {
                held.waiting.remove(&(node.entry.node_id.clone(), *claim));
            }
            batch
        };
        if rescans.is_empty() {
            return batch;
        }
        for id in rescans {
            let node = self.nodes.lock().get(&id).cloned();
            let roster = node
                .as_ref()
                .and_then(|node| node.said.lock().roster.clone());
            if let (Some(node), Some(roster)) = (node, roster) {
                let unproven = node.said.lock().unproven.clone();
                let open = |entry: &&RosterEntry| {
                    entry.canonical.tenancy > 0 || unproven.contains(&entry.sandbox())
                };
                let restored: Vec<RosterEntry> = roster.set.iter().filter(open).copied().collect();
                self.publish(&node, None, &restored, &[], true);
            }
        }
        self.next_claims()
    }

    /// Has the nodes end the runs that their sandboxes have left, until dropped.
    pub async fn end_obsolete_runs(self: Arc<Self>) {
        let read_again = |node| {
            self.claims.lock().rescan.insert(node);
            self.claimed.notify_one();
        };
        self.obsolete.end_them(read_again).await;
    }

    /// Publishes the run of `claim` if its anchor names `node` as its owner, and has the node end it
    /// if its sandbox has left it.
    async fn check(&self, node: &Arc<Node>, claim: Claim) -> crate::error::Result<()> {
        let still = || {
            let said = node.said.lock();
            let roster = said.roster.as_ref()?;
            roster
                .set
                .get(&claim.sandbox)
                .filter(|entry| entry.canonical.tenancy == claim.tenancy)
                .copied()
        };
        let proven = || {
            node.said.lock().unproven.remove(&claim.sandbox);
        };
        if still().is_none() {
            proven();
            return Ok(());
        }
        let anchor = self.store.anchor(&claim.sandbox).await?;
        let run = Run {
            owner: NodeInstanceKey {
                node_id: node.owner.node_id.clone(),
                instance_uid: node.entry.instance,
            },
            tenancy: claim.tenancy,
        };
        let verdict = judge(anchor.as_ref(), &run);
        REPLICA_METRICS
            .roster_claims_total
            .with(match verdict {
                Verdict::Current => ClaimLabel::Vouched,
                Verdict::Unknown => ClaimLabel::Refused,
                Verdict::Obsolete(_) => ClaimLabel::Obsolete,
                Verdict::Conflict => ClaimLabel::Conflict,
            })
            .inc();
        // What is obsolete stays unproven until the roster no longer shows it.
        if !matches!(verdict, Verdict::Obsolete(_)) {
            proven();
        }
        // The roster may have moved on while the anchor was read.
        let Some(entry) = still() else {
            return Ok(());
        };
        match verdict {
            Verdict::Current => {
                self.claim_displaced(node, claim.sandbox);
                self.write(node, &[node.publication(&entry, false)], true);
            }
            // A restore under way ends by its own rules, and a run without an execution has not
            // begun: the change that says more of it is checked again.
            Verdict::Obsolete(_)
                if hint_of(entry.canonical.state) == HintState::Restoring
                    || entry.canonical.execution == [0; 16] => {}
            Verdict::Obsolete(why) => self.obsolete.offer(ObsoleteRun {
                node: Arc::clone(&node.entry),
                sandbox: claim.sandbox,
                tenancy: claim.tenancy,
                execution: Uuid::from_bytes(entry.canonical.execution),
                why,
            }),
            Verdict::Conflict => tracing::error!(
                sandbox = %claim.sandbox, node = %node.owner.node_id, tenancy = claim.tenancy,
                "a node runs a sandbox at the tenancy that its anchor gave another node"
            ),
            Verdict::Unknown => {}
        }
        Ok(())
    }

    /// Has the run checked that the directory holds of `sandbox` at another node than `now`, which
    /// was just found to be its owner.
    fn claim_displaced(&self, now: &Node, sandbox: SandboxId) {
        let directory = self.derived.view().snapshot();
        let Some(held) = (directory.find(&sandbox)).filter(|held| *held.owner() != now.owner)
        else {
            return;
        };
        let nodes = self.nodes.lock();
        let before = nodes.values().find(|node| node.owner == *held.owner());
        let before = before.map(Arc::clone);
        drop(nodes);
        if let Some(before) = before {
            let tenancy = held.tenancy();
            self.claim(&before, vec![Claim { sandbox, tenancy }]);
        }
    }

    /// Walks the directory in 256 steps, each `every / 256` after the last, until dropped.
    pub async fn keep_directory(self: Arc<Self>, every: Duration) {
        loop {
            for table in 0..=u8::MAX {
                tokio::time::sleep(spread(every / 256, 0.25)).await;
                self.keep(table);
            }
        }
    }

    /// Judges the rows of one of the directory's 256 tables by the rosters: a row its owner still
    /// holds is renewed in the shared directory, and one it does not hold is removed. A row whose
    /// owner is no node of the table is of no use here; other replicas may still call that node.
    fn keep(&self, table: u8) {
        let directory = self.derived.view().snapshot();
        let nodes = self.table.view();
        let mut owners: AHashMap<&Owner, Judge> = AHashMap::new();
        let (mut renewed, mut ended, mut useless) = (Vec::new(), Vec::new(), Vec::new());
        for held in directory.rows_of(table) {
            let judge = owners
                .entry(held.owner())
                .or_insert_with(|| self.judge(&nodes, held.owner()));
            let verdict = match judge {
                Judge::NoNode => &mut useless,
                Judge::Unknown => continue,
                Judge::Holds(roster) => match roster.set.get(&held.sandbox()) {
                    Some(entry) if entry.canonical.tenancy == held.tenancy() => &mut renewed,
                    // Newer than the roster: a verb of this replica answered before the stream.
                    None if held.seq() > roster.cursor => continue,
                    None => &mut ended,
                    Some(_) => continue,
                },
            };
            verdict.push(held);
        }
        let removals = |rows: &[Held<'_>]| -> Vec<(SandboxId, Owner, u64)> {
            rows.iter()
                .map(|held| (held.sandbox(), held.owner().clone(), held.tenancy()))
                .collect()
        };
        for (rows, shared) in [(removals(&useless), false), (removals(&ended), true)] {
            let writes: Vec<Write<'_>> = rows
                .iter()
                .map(|(sandbox, owner, tenancy)| Write {
                    sandbox: *sandbox,
                    owner,
                    tenancy: *tenancy,
                    seq: u64::MAX,
                    put: None,
                })
                .collect();
            self.derived.write(&writes, shared);
        }
        self.derived.renew(renewed.iter().map(Held::entry));
    }

    fn judge(&self, nodes: &NodeView, owner: &Owner) -> Judge {
        let Ok(instance) = Uuid::parse(&owner.instance) else {
            return Judge::NoNode;
        };
        let Some(entry) = nodes.incarnation(&owner.node_id, &instance) else {
            return Judge::NoNode;
        };
        let node = self.node(&entry.node_id, &entry.instance);
        let said = node.as_ref().map(|node| node.said.lock());
        match said.as_deref() {
            Some(Said {
                roster: Some(roster),
                live: true,
                ..
            }) => Judge::Holds(roster.clone()),
            _ => Judge::Unknown,
        }
    }
}

/// What decides about the rows of one owner.
enum Judge {
    /// The owner is no node that this replica may call.
    NoNode,
    /// Its roster is not known, or its stream is lost.
    Unknown,
    Holds(Roster),
}

fn frame_seen(outcome: RosterFrameLabel) {
    REPLICA_METRICS.roster_frames_total.with(outcome).inc();
}

/// The reader of one stream.
struct Reader<'a> {
    plane: &'a FactPlane,
    node: &'a Arc<Node>,
    opened: &'a AtomicBool,
    /// Held while the node is dialled.
    dial: Option<OwnedSemaphorePermit>,
    /// The number of the provider statement the index has, by the process that made it.
    stated: Option<(u64, u64)>,
}

impl Reader<'_> {
    /// Gives the index what the node states that it can serve its peers, where that is new.
    fn index(&mut self, consumer: &FactConsumer) {
        let stated = consumer.state().range_provider();
        let number = stated.map(|stated| (stated.generation, stated.sequence));
        if number != self.stated {
            self.stated = number;
            let now = i64::try_from(self.plane.clock.unix_ms()).unwrap_or(i64::MAX);
            self.plane.providers.update(&self.node.entry, stated, now);
        }
    }
}

/// Nobody vouches for what a lost stream said, and a stream may also be cut with its task.
impl Drop for Reader<'_> {
    fn drop(&mut self) {
        self.plane.providers.withdraw(&self.node.entry);
    }
}

impl FactSink for Reader<'_> {
    fn opened(&mut self, _: Outbound) {
        self.dial = None;
        self.opened.store(true, Ordering::Relaxed);
        // The node is up, perhaps again: its control routes are dialled before a caller waits.
        let (client, entry) = (Arc::clone(&self.plane.client), Arc::clone(&self.node.entry));
        tokio::spawn(async move { client.open(&entry).await });
    }

    fn frame(&mut self, consumer: &FactConsumer, event: FactEvent, _: u64) {
        let outcome = match event {
            FactEvent::Roster(outcome) => outcome,
            FactEvent::State(_) => return self.index(consumer),
            _ => return,
        };
        frame_seen(match &outcome {
            RosterOutcome::Reset { .. } => RosterFrameLabel::Reset,
            RosterOutcome::Applied { .. } => RosterFrameLabel::Applied,
            _ => RosterFrameLabel::Ignored,
        });
        self.plane.take(self.node, consumer, &outcome);
    }
}

#[cfg(test)]
#[path = "facts.test.rs"]
mod tests;
