//! The production fact view: one `NodeFacts.Subscribe` stream per admitted incarnation, dialled
//! over the process's mutual-TLS pool with that node's own control token, and read by the fact wire's
//! follower. A stream that ends is dialled again after 2 s; a stream whose incarnation leaves the
//! admitted list is cancelled; every stream closes when the tenure ends.
//!
//! Silence ends no stream here: that a node does not answer on a stream it holds is evidence for a
//! reap. The pool ends one all the same, once a ping stays unanswered: such a node is dialled
//! ([`super::dial`]).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_fact_wire::follow::{Ask, FactSink, Outbound, StreamEnd, follow};
use agentrun_fact_wire::node::v1::StateSection;
use agentrun_fact_wire::{DrainProgress, FactConsumer, FactEvent, Facts, RosterSnapshot};
use agentrun_identity::{InstanceId, NodeId, NodeTag};
use agentrun_internal_api::models::NodeRecord;
use agentrun_scheduling::NodeKey;
use agentrun_secret_file::NodeTokens;
use agentrun_tls::{ConnectorSettings, HopIdentity, PeerGuard, PooledConnector, StatedNodes};
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::addresses::NodeAddresses;
use crate::clock::Clock;
use crate::facts::dial::{Dialled, dial};
use crate::facts::{
    Drain, FactView, NodeIdentity, NodeView, Probe, RosterSandbox, RosterState, WarmHolding,
};
use crate::metrics::{FactGap, FactStreamEnd, METRICS};

/// How long a stream that ended waits before it is dialled again.
pub const REDIAL_DELAY: Duration = Duration::from_secs(2);

/// The sections the worker reads.
const SECTIONS: [StateSection; 2] = [StateSection::Host, StateSection::Warm];

/// What a node's stream has said, shared with the rounds that read it: the facts and the roster
/// are pointers to what the reader holds, so no round copies them under this lock.
#[derive(Default)]
struct Shared {
    facts: Facts,
    /// The roster, once a whole one arrived on the stream.
    roster: Option<RosterSnapshot>,
    /// The roster's rows and the idle stock as the rounds read them, made when first asked for
    /// and kept until a change arrives.
    rows: Option<Arc<Vec<RosterSandbox>>>,
    stock: Option<Arc<Vec<WarmHolding>>>,
    outbound: Option<Outbound>,
    last_sequence: u64,
    /// The number of the stream that is followed now.
    number: u64,
    frames: u64,
    last_frame_ms: Option<i64>,
    report_ms: Option<i64>,
}

struct Stream {
    address: String,
    beat_ms: i64,
    shared: Arc<Mutex<Shared>>,
    notify: Arc<Notify>,
    task: JoinHandle<()>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Inner {
    identity: Option<HopIdentity>,
    addresses: Option<NodeAddresses>,
    nodes: Option<Arc<StatedNodes>>,
    pool: Option<PooledConnector<tonic::body::Body>>,
    tokens: NodeTokens,
    consumer_id: String,
    clock: Arc<dyn Clock>,
    streams: Mutex<BTreeMap<NodeIdentity, Stream>>,
    warned_plain: std::sync::atomic::AtomicBool,
}

/// The fact streams the tenure holder holds.
#[derive(Clone)]
pub struct StreamFacts {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for StreamFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamFacts")
            .field("consumer_id", &self.inner.consumer_id)
            .field("streams", &self.inner.streams.lock().len())
            .finish_non_exhaustive()
    }
}

impl StreamFacts {
    /// Streams dialled with the process's TLS `identity` (without one none is), each presenting
    /// the token `tokens` hold for its node and naming itself `consumer_id`, where `addresses`
    /// admits the node.
    pub fn new(
        identity: Option<HopIdentity>,
        addresses: NodeAddresses,
        tokens: NodeTokens,
        consumer_id: String,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let settings = ConnectorSettings::default();
        Self::of(
            identity,
            Some(addresses),
            tokens,
            consumer_id,
            clock,
            settings,
        )
    }

    /// Streams to nodes at any address, over a pool with `settings`.
    #[cfg(test)]
    fn pooled(
        identity: Option<HopIdentity>,
        tokens: NodeTokens,
        consumer_id: String,
        clock: Arc<dyn Clock>,
        settings: ConnectorSettings,
    ) -> Self {
        Self::of(identity, None, tokens, consumer_id, clock, settings)
    }

    fn of(
        identity: Option<HopIdentity>,
        addresses: Option<NodeAddresses>,
        tokens: NodeTokens,
        consumer_id: String,
        clock: Arc<dyn Clock>,
        settings: ConnectorSettings,
    ) -> Self {
        let nodes = addresses.as_ref().map(NodeAddresses::guard);
        let pool = identity.clone().map(|identity| {
            let guard = nodes.clone().map(|nodes| nodes as Arc<dyn PeerGuard>);
            PooledConnector::guarded(identity, settings, guard)
        });
        StreamFacts {
            inner: Arc::new(Inner {
                identity,
                addresses,
                nodes,
                pool,
                tokens,
                consumer_id,
                clock,
                streams: Mutex::new(BTreeMap::new()),
                warned_plain: std::sync::atomic::AtomicBool::new(false),
            }),
        }
    }
}

/// The writer of a stream's shared half.
struct Sink<'a> {
    shared: &'a Mutex<Shared>,
    notify: &'a Notify,
    clock: &'a dyn Clock,
}

impl FactSink for Sink<'_> {
    fn opened(&mut self, outbound: Outbound) {
        self.shared.lock().outbound = Some(outbound);
    }

    fn frame(&mut self, consumer: &FactConsumer, event: FactEvent, sequence: u64) {
        let now = self.clock.now_ms();
        if let FactEvent::Gap { why, first: true } = &event {
            METRICS.fact_stream_gaps_total.with(FactGap::of(*why)).inc();
        }
        let facts = consumer.facts();
        let roster = matches!(event, FactEvent::Roster(_))
            .then(|| consumer.roster())
            .flatten()
            .filter(|roster| roster.is_initialized())
            .map(agentrun_fact_wire::RosterView::snapshot);
        let mut s = self.shared.lock();
        s.facts = facts;
        if roster.is_some() {
            s.roster = roster;
            s.rows = None;
        }
        s.last_sequence = sequence;
        s.frames = s.frames.saturating_add(1);
        s.last_frame_ms = Some(now);
        if matches!(event, FactEvent::State(_)) {
            s.report_ms = Some(now);
            s.stock = None;
        }
        drop(s);
        self.notify.notify_waiters();
    }
}

fn node_key(node: &NodeIdentity) -> Option<NodeKey> {
    let node_id = NodeId::parse(&node.node_id).ok()?;
    Some(NodeKey::new(
        node_id,
        InstanceId::from_uuid(node.instance_uid),
    ))
}

impl FactView for StreamFacts {
    fn watch(&self, nodes: &[NodeRecord]) {
        let Some(pool) = self.inner.pool.clone() else {
            if !self
                .inner
                .warned_plain
                .swap(true, std::sync::atomic::Ordering::Relaxed)
            {
                tracing::warn!("no TLS identity: no fact stream is dialled, so nothing is reaped");
            }
            return;
        };
        let mut wanted: BTreeMap<NodeIdentity, (String, i64, NodeTag)> = BTreeMap::new();
        for record in nodes.iter().filter(|r| r.admitted) {
            let Some(address) = record.fact_address.clone() else {
                continue;
            };
            let beat_ms = i64::try_from(record.beat_interval_secs.max(1))
                .unwrap_or(5)
                .saturating_mul(1000);
            let Ok(tag) = NodeTag::parse(&record.node_tag) else {
                tracing::warn!(node = %record.instance.node_id, "a registry row holds an invalid tag");
                continue;
            };
            wanted.insert(NodeIdentity::of(record), (address, beat_ms, tag));
        }
        let mut streams = self.inner.streams.lock();
        streams.retain(|node, stream| {
            wanted
                .get(node)
                .is_some_and(|(address, _, _)| *address == stream.address)
        });
        for (node, (address, beat_ms, tag)) in wanted {
            if streams.contains_key(&node) {
                continue;
            }
            let Some(key) = node_key(&node) else {
                tracing::warn!(node = %node.node_id, "a registry row names an invalid node ID");
                continue;
            };
            if self.inner.tokens.of(&node.node_id).is_none() {
                tracing::warn!(node = %node.node_id, "no control token is held for the node: its fact stream is not dialled");
            }
            let shared = Arc::new(Mutex::new(Shared::default()));
            let notify = Arc::new(Notify::new());
            let task = tokio::spawn(run(
                Dial {
                    pool: pool.clone(),
                    nodes: self.inner.nodes.clone(),
                    tokens: self.inner.tokens.clone(),
                    consumer_id: self.inner.consumer_id.clone(),
                    clock: Arc::clone(&self.inner.clock),
                    key,
                    tag,
                    address: address.clone(),
                    beat: Duration::from_millis(beat_ms.unsigned_abs()),
                },
                Arc::clone(&shared),
                Arc::clone(&notify),
            ));
            streams.insert(
                node,
                Stream {
                    address,
                    beat_ms,
                    shared,
                    notify,
                    task,
                },
            );
        }
    }

    fn views(&self) -> Vec<NodeView> {
        let streams = self.inner.streams.lock();
        streams
            .iter()
            .map(|(node, stream)| view_of(node, stream.beat_ms, &mut stream.shared.lock()))
            .collect()
    }

    async fn probe(&self, node: &NodeIdentity, timeout: Duration) -> Probe {
        let (shared, notify) = {
            let streams = self.inner.streams.lock();
            match streams.get(node) {
                Some(s) => (Arc::clone(&s.shared), Arc::clone(&s.notify)),
                None => return Probe::NoStream,
            }
        };
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let (outbound, before, sequence) = {
            let s = shared.lock();
            match (&s.outbound, s.facts.inventory.is_some()) {
                (Some(outbound), true) => (outbound.clone(), s.frames, s.last_sequence),
                _ => return Probe::NoStream,
            }
        };
        // A full queue is this end's: the question was not put.
        if !outbound.ack(sequence) {
            return Probe::NoStream;
        }
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if tokio::time::timeout_at(deadline, notified.as_mut())
                .await
                .is_err()
            {
                return Probe::Unreachable;
            }
            let s = shared.lock();
            if let Some(at_ms) = s.last_frame_ms.filter(|_| s.frames > before) {
                return Probe::Answered { at_ms };
            }
            drop(s);
            notified.set(notify.notified());
            notified.as_mut().enable();
        }
    }

    async fn dial(&self, node: &NodeRecord, within: Duration) -> Dialled {
        match &self.inner.identity {
            Some(identity) => {
                let addresses = self.inner.addresses.as_ref();
                dial(identity, addresses, node, within).await
            }
            None => Dialled::Unknown,
        }
    }

    fn heard_at(&self, node: &NodeIdentity) -> Option<i64> {
        let streams = self.inner.streams.lock();
        streams.get(node)?.shared.lock().last_frame_ms
    }

    fn release(&self) {
        self.inner.streams.lock().clear();
    }
}

fn rows_of(roster: &RosterSnapshot) -> Vec<RosterSandbox> {
    roster
        .iter()
        .map(|e| {
            let c = &e.canonical;
            RosterSandbox {
                sandbox_id: e.sandbox().to_string(),
                tenant_id: c.tenant.as_str().to_owned(),
                tenancy: c.tenancy,
                execution: (c.execution != [0u8; 16])
                    .then(|| agentrun_identity::Uuid::from_bytes(c.execution)),
                state: RosterState::of(c.state),
                expires_at_ms: (c.expiry_bucket > 0).then(|| c.expiry_bucket.saturating_mul(1000)),
                own_tag: e.own_tag,
            }
        })
        .collect()
}

fn stock_of(facts: &Facts) -> Vec<WarmHolding> {
    let warm = facts.state.warm().iter();
    warm.map(|((tenant, key), stock)| WarmHolding {
        tenant_id: tenant.as_str().to_owned(),
        key: key.as_str().to_owned(),
        ready: stock.ready,
        creating: stock.creating,
        oldest_ready_age_secs: stock.oldest_ready_age_secs,
    })
    .collect()
}

fn view_of(node: &NodeIdentity, beat_ms: i64, s: &mut Shared) -> NodeView {
    let beat_ms = s
        .facts
        .inventory
        .as_ref()
        .and_then(|i| i64::try_from(i.beat_ms).ok())
        .filter(|b| *b > 0)
        .unwrap_or(beat_ms);
    let drain = s
        .facts
        .state
        .host()
        .map(|host| match host.drain_progress {
            DrainProgress::Open if !host.draining => Drain::Open,
            DrainProgress::Empty => Drain::Empty,
            _ => Drain::Draining,
        })
        .unwrap_or_default();
    if s.rows.is_none() {
        s.rows = s.roster.as_ref().map(|roster| Arc::new(rows_of(roster)));
    }
    let facts = &s.facts;
    let warm = Arc::clone(s.stock.get_or_insert_with(|| Arc::new(stock_of(facts))));
    NodeView {
        node: node.clone(),
        verified: s.facts.inventory.is_some(),
        open: s.facts.is_open() && s.roster.is_some(),
        stream: s.number,
        last_frame_ms: s.last_frame_ms,
        report_ms: s.report_ms,
        beat_ms,
        drain,
        roster: s.rows.clone(),
        warm,
    }
}

/// What a node's stream is dialled with.
struct Dial {
    pool: PooledConnector<tonic::body::Body>,
    /// Who is expected where, for the names of certificates.
    nodes: Option<Arc<StatedNodes>>,
    tokens: NodeTokens,
    consumer_id: String,
    clock: Arc<dyn Clock>,
    key: NodeKey,
    tag: NodeTag,
    address: String,
    beat: Duration,
}

impl Dial {
    async fn subscribe(&self, sink: &mut Sink<'_>) -> StreamEnd {
        // Each dial reads the node's own token; none sends nothing.
        let Some(token) = self.tokens.of(self.key.node_id.as_str()) else {
            return StreamEnd::Transport("no control token is held for the node".to_owned());
        };
        let origin = format!("https://{}", self.address);
        if let Some(nodes) = &self.nodes {
            nodes.expect(&origin, self.key.node_id.as_str());
        }
        let channel = origin
            .parse::<http::Uri>()
            .map_err(|e| e.to_string())
            .and_then(|origin| self.pool.grpc(&origin).map_err(|e| e.to_string()));
        let channel = match channel {
            Ok(channel) => channel,
            Err(why) => return StreamEnd::Transport(why),
        };
        let ask = Ask {
            node: &self.key,
            tag: self.tag,
            consumer_id: &self.consumer_id,
            sections: &SECTIONS,
            beat: self.beat,
            ends_silent: false,
        };
        follow(channel, &token, ask, sink).await
    }
}

async fn run(dial: Dial, shared: Arc<Mutex<Shared>>, notify: Arc<Notify>) {
    // One count for all nodes: a node that is dialled at another address begins with a new entry.
    static STREAMS: AtomicU64 = AtomicU64::new(0);
    loop {
        shared.lock().number = STREAMS.fetch_add(1, Ordering::Relaxed) + 1;
        let mut sink = Sink {
            shared: &shared,
            notify: &notify,
            clock: &*dial.clock,
        };
        let end = dial.subscribe(&mut sink).await;
        METRICS
            .fact_stream_ended_total
            .with(FactStreamEnd::of(&end))
            .inc();
        // A frame that is refused is a fault of the node, and every stream of it ends the same.
        if let StreamEnd::Refused(reason) = &end {
            tracing::warn!(node = %dial.key, %reason, "a node's fact stream is refused");
        } else {
            tracing::debug!(node = %dial.key, reason = %end, "a fact stream ended");
        }
        {
            // A lost stream drops every fact about the node's condition.
            let mut s = shared.lock();
            s.facts = Facts::default();
            s.roster = None;
            s.rows = None;
            s.stock = None;
            s.outbound = None;
            s.last_sequence = 0;
        }
        notify.notify_waiters();
        tokio::time::sleep(REDIAL_DELAY).await;
    }
}

#[cfg(test)]
#[path = "stream.test.rs"]
mod tests;
