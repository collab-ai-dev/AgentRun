//! The production fact view: one `NodeFacts.Subscribe` stream per admitted incarnation, dialled
//! over the process's mutual-TLS pool with that node's own control token, decoded by the fact wire's
//! consumer. A stream that ends is dialled again after 2 s; a stream whose incarnation leaves the
//! admitted list is cancelled; every stream closes when the tenure ends.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_fact_wire::FACT_PLANE;
use agentrun_fact_wire::node::v1 as wire;
use agentrun_fact_wire::node::v1::node_facts_client::NodeFactsClient;
use agentrun_fact_wire::{DrainProgress, FactConsumer, FactEvent, RosterOutcome};
use agentrun_identity::{InstanceId, NodeId, SandboxId, Uuid};
use agentrun_internal_api::models::NodeRecord;
use agentrun_scheduling::NodeKey;
use agentrun_tls::PooledConnector;
use parking_lot::Mutex;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use tokio_stream::wrappers::ReceiverStream;

use crate::clock::Clock;
use crate::facts::{
    Drain, FactView, NodeIdentity, NodeView, Probe, RosterSandbox, RosterState, WarmHolding,
};
use crate::keyring::NodeTokens;

/// How long a stream that ended waits before it is dialled again.
pub const REDIAL_DELAY: Duration = Duration::from_secs(2);

/// Frames waiting to go to one node.
const OUTBOUND_QUEUE: usize = 16;

#[derive(Default)]
struct Shared {
    consumer: Option<FactConsumer>,
    outbound: Option<mpsc::Sender<wire::FactRequest>>,
    last_sequence: u64,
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
    /// Streams over `pool` (none without the process's TLS identity: then no stream is
    /// dialled), each presenting the token `tokens` hold for its node and naming itself
    /// `consumer_id`.
    pub fn new(
        pool: Option<PooledConnector<tonic::body::Body>>,
        tokens: NodeTokens,
        consumer_id: String,
        clock: Arc<dyn Clock>,
    ) -> Self {
        StreamFacts {
            inner: Arc::new(Inner {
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
        let mut wanted: BTreeMap<NodeIdentity, (String, i64)> = BTreeMap::new();
        for record in nodes.iter().filter(|r| r.admitted) {
            let Some(address) = record.fact_address.clone() else {
                continue;
            };
            let beat_ms = i64::try_from(record.beat_interval_secs.max(1))
                .unwrap_or(5)
                .saturating_mul(1000);
            wanted.insert(NodeIdentity::of(record), (address, beat_ms));
        }
        let mut streams = self.inner.streams.lock();
        streams.retain(|node, stream| {
            wanted
                .get(node)
                .is_some_and(|(address, _)| *address == stream.address)
        });
        for (node, (address, beat_ms)) in wanted {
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
                pool.clone(),
                self.inner.tokens.clone(),
                self.inner.consumer_id.clone(),
                Arc::clone(&self.inner.clock),
                key,
                address.clone(),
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
            .map(|(node, stream)| view_of(node, stream.beat_ms, &stream.shared.lock()))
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
        let probed_at_ms = self.inner.clock.now_ms();
        let notified = notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let (outbound, before, sequence) = {
            let s = shared.lock();
            let verified = s.consumer.as_ref().is_some_and(|c| c.inventory().is_some());
            match (&s.outbound, verified) {
                (Some(tx), true) => (tx.clone(), s.frames, s.last_sequence),
                _ => return Probe::NoStream,
            }
        };
        let ack = wire::FactRequest {
            body: Some(wire::fact_request::Body::Ack(wire::FactAck {
                acked_sequence: sequence,
            })),
        };
        if outbound.try_send(ack).is_err() {
            return Probe::Unreachable { probed_at_ms };
        }
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if tokio::time::timeout_at(deadline, notified.as_mut())
                .await
                .is_err()
            {
                return Probe::Unreachable { probed_at_ms };
            }
            let s = shared.lock();
            if s.frames > before {
                return Probe::Answered {
                    at_ms: s.last_frame_ms.unwrap_or(probed_at_ms),
                };
            }
            drop(s);
            notified.set(notify.notified());
            notified.as_mut().enable();
        }
    }

    fn release(&self) {
        self.inner.streams.lock().clear();
    }
}

fn view_of(node: &NodeIdentity, beat_ms: i64, s: &Shared) -> NodeView {
    let consumer = s.consumer.as_ref();
    let verified = consumer.is_some_and(|c| c.inventory().is_some());
    let open = consumer.is_some_and(FactConsumer::is_open);
    let beat_ms = consumer
        .and_then(|c| c.inventory())
        .and_then(|i| i64::try_from(i.beat_ms).ok())
        .filter(|b| *b > 0)
        .unwrap_or(beat_ms);
    let drain = consumer
        .and_then(|c| c.state().host())
        .map(|host| match host.drain_progress {
            DrainProgress::Open if !host.draining => Drain::Open,
            DrainProgress::Empty => Drain::Empty,
            _ => Drain::Draining,
        })
        .unwrap_or_default();
    let roster = consumer.and_then(|c| {
        let view = c.roster()?;
        if !view.is_initialized() {
            return None;
        }
        Some(
            view.entries()
                .map(|e| {
                    let c = &e.canonical;
                    let id = SandboxId::from_uuid(
                        c.tenant,
                        Uuid::from_bytes(c.sandbox_key.to_be_bytes()),
                        c.birth_tag,
                    );
                    RosterSandbox {
                        sandbox_id: id.to_string(),
                        tenant_id: c.tenant.as_str().to_owned(),
                        tenancy: c.tenancy,
                        execution: (c.execution != [0u8; 16])
                            .then(|| agentrun_identity::Uuid::from_bytes(c.execution)),
                        state: RosterState::of(c.state),
                        expires_at_ms: (c.expiry_bucket > 0)
                            .then(|| c.expiry_bucket.saturating_mul(1000)),
                        own_tag: e.own_tag,
                    }
                })
                .collect(),
        )
    });
    let warm = consumer
        .map(|c| {
            c.state()
                .warm()
                .iter()
                .map(|((tenant, key), stock)| WarmHolding {
                    tenant_id: tenant.as_str().to_owned(),
                    key: key.as_str().to_owned(),
                    ready: stock.ready,
                    creating: stock.creating,
                    oldest_ready_age_secs: stock.oldest_ready_age_secs,
                })
                .collect()
        })
        .unwrap_or_default();
    NodeView {
        node: node.clone(),
        verified,
        open,
        last_frame_ms: s.last_frame_ms,
        report_ms: s.report_ms,
        beat_ms,
        drain,
        roster,
        warm,
    }
}

#[allow(clippy::too_many_arguments)]
async fn run(
    pool: PooledConnector<tonic::body::Body>,
    tokens: NodeTokens,
    consumer_id: String,
    clock: Arc<dyn Clock>,
    key: NodeKey,
    address: String,
    shared: Arc<Mutex<Shared>>,
    notify: Arc<Notify>,
) {
    loop {
        // Each dial reads the node's own token; none sends nothing.
        let dialled = match tokens.of(key.node_id.as_str()) {
            Some(token) => {
                subscribe(
                    &pool,
                    &token,
                    &consumer_id,
                    &*clock,
                    &key,
                    &address,
                    &shared,
                    &notify,
                )
                .await
            }
            None => Err("no control token is held for the node".to_owned()),
        };
        if let Err(reason) = dialled {
            tracing::debug!(node = %address, reason, "a fact stream ended");
        }
        {
            // A lost stream drops every fact about the node's condition.
            let mut s = shared.lock();
            s.consumer = None;
            s.outbound = None;
            s.last_sequence = 0;
        }
        notify.notify_waiters();
        tokio::time::sleep(REDIAL_DELAY).await;
    }
}

#[allow(clippy::too_many_arguments)]
async fn subscribe(
    pool: &PooledConnector<tonic::body::Body>,
    token: &str,
    consumer_id: &str,
    clock: &dyn Clock,
    key: &NodeKey,
    address: &str,
    shared: &Mutex<Shared>,
    notify: &Notify,
) -> Result<(), String> {
    let origin = format!("https://{address}")
        .parse::<http::Uri>()
        .map_err(|e| format!("the fact address does not read: {e}"))?;
    let channel = pool.grpc(&origin).map_err(|e| e.to_string())?;
    let mut client = NodeFactsClient::new(channel);
    let (tx, rx) = mpsc::channel(OUTBOUND_QUEUE);
    let open = wire::FactRequest {
        body: Some(wire::fact_request::Body::Subscribe(wire::FactSubscribe {
            version: Some(FACT_PLANE),
            consumer_id: consumer_id.to_owned(),
            roster_cursor: 0,
            sections: vec![
                wire::StateSection::Host as i32,
                wire::StateSection::Warm as i32,
            ],
        })),
    };
    tx.send(open)
        .await
        .map_err(|_| "the stream closed".to_owned())?;
    let mut request = tonic::Request::new(ReceiverStream::new(rx));
    let bearer = format!("Bearer {token}")
        .parse()
        .map_err(|_| "the token is not a metadata value".to_owned())?;
    request.metadata_mut().insert("authorization", bearer);
    let mut frames = client
        .subscribe(request)
        .await
        .map_err(|status| status.to_string())?
        .into_inner();
    {
        let mut s = shared.lock();
        s.consumer = Some(FactConsumer::new(key.clone(), true));
        s.outbound = Some(tx.clone());
    }
    loop {
        let fact = match frames.message().await {
            Ok(Some(fact)) => fact,
            Ok(None) => return Err("the node ended the stream".to_owned()),
            Err(status) => return Err(status.to_string()),
        };
        let now = clock.now_ms();
        let resync = {
            let mut s = shared.lock();
            let Some(consumer) = s.consumer.as_mut() else {
                return Err("the stream was dropped".to_owned());
            };
            let event = consumer.accept(&fact).map_err(|e| e.to_string())?;
            s.last_sequence = fact.sequence;
            s.frames = s.frames.saturating_add(1);
            s.last_frame_ms = Some(now);
            match event {
                FactEvent::State(_) => {
                    s.report_ms = Some(now);
                    false
                }
                FactEvent::Gap(_) => true,
                FactEvent::Roster(RosterOutcome::Gap(why)) => {
                    return Err(format!("a roster gap: {why}"));
                }
                FactEvent::Roster(RosterOutcome::DigestMismatch) => {
                    return Err("a roster digest mismatch".to_owned());
                }
                FactEvent::Roster(_) | FactEvent::Inventory { .. } => false,
            }
        };
        notify.notify_waiters();
        if resync {
            let frame = wire::FactRequest {
                body: Some(wire::fact_request::Body::Resync(wire::StateResync {})),
            };
            if tx.try_send(frame).is_err() {
                return Err("the outbound queue is full".to_owned());
            }
        }
    }
}
