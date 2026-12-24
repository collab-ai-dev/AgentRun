//! The placement step of the create boundary, behind a trait: the replica's placement worker in
//! production, a scripted placer in tests.
//!
//! The worker dials each admitted node's placement channel with that node's own control token,
//! read from the node table's admissions at each dial ([`AdmittedTokens`]). A create it does not
//! place carries its attempt ledger, so the boundary names every attempt's sandbox.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_placement::client::{Keyring, NodeDialer, NodeTarget};
use agentrun_cp_placement::engine::{Outcome, PlaceRequest, Reason, Unplaceable};
use agentrun_cp_placement::nodes::NodeList;
use agentrun_cp_placement::planner::{Children, Start, StartAnswer};
use agentrun_cp_placement::takes::{Reservation, StockCount, TakeAnswer};
use agentrun_cp_placement::view::RangeInventory;
use agentrun_cp_placement::worker::{Membership, PlacementWorker, Strays};
use agentrun_identity::{InstanceId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::path::InternalPath;
use agentrun_scheduling::{NodeKey, StockKey, TenantTerms};
use parking_lot::Mutex;

use crate::error::{ApiError, Result};
use crate::nodes::{NodeClient, NodeTable};
use crate::transport::BoxFuture;

/// The placement step.
pub trait Placer: Send + Sync + std::fmt::Debug + 'static {
    /// Queues a create and answers the placed sandbox, or why it was not placed with every node
    /// an attempt of it went to. Past `wait` the create ends, and the answer says whether an
    /// attempt may have left a sandbox. Dropping the future cancels the operation.
    fn place(&self, request: PlaceRequest, wait: Duration) -> BoxFuture<'_, Outcome>;

    /// Whether the engine can run a round: it turned lately and one admitted node is live.
    fn is_ready(&self) -> bool;

    /// Installs a tenant's fairness terms.
    fn set_terms(&self, tenant: TenantId, terms: TenantTerms) -> Result<()>;

    /// Reserves one idle sandbox of `key` for the take of `operation`, at the best node that
    /// holds one and is not among `asked`; none where the step reads no facts. No other take is
    /// given it, and the replacement of a take goes where the take left the stock short.
    fn reserve_stock(
        &self,
        key: &StockKey,
        operation: OperationId,
        asked: &[NodeKey],
    ) -> Option<Reservation> {
        let _ = (key, operation, asked);
        None
    }

    /// What the node of `reservation` answered.
    fn take_answered(&self, reservation: Reservation, answer: TakeAnswer) {
        let _ = (reservation, answer);
    }

    /// The idle stock of `key` the live nodes last reported.
    fn stock_count(&self, key: &StockKey) -> StockCount {
        let _ = key;
        StockCount::default()
    }

    /// The live nodes that report any stock of `key`.
    fn stock_nodes(&self, key: &StockKey) -> Vec<NodeKey> {
        let _ = key;
        Vec::new()
    }

    /// The nodes `start` is tried on, best first, of those `among` admits; none where the step
    /// reads no facts. Its room at the first is held until [`Placer::start_answered`] says what
    /// became of it, or the node's report shows it.
    fn plan_start(&self, start: &Start, among: &dyn Fn(&NodeKey) -> bool) -> Vec<NodeKey> {
        let _ = (start, among);
        Vec::new()
    }

    /// The nodes each child of a fork is tried on, best first, of those `among` admits; none for
    /// a child that fits nowhere.
    fn plan_children(
        &self,
        start: &Start,
        children: Children,
        among: &dyn Fn(&NodeKey) -> bool,
    ) -> Vec<Vec<NodeKey>> {
        let _ = (start, among);
        (0..children.count).map(|_| Vec::new()).collect()
    }

    /// `start` is sent to `node`: its room there is held as the plan's first is.
    fn start_sent(&self, start: &Start, node: &NodeKey) {
        let _ = (start, node);
    }

    /// What became of `start` at `node`.
    fn start_answered(&self, start: &Start, node: &NodeKey, answer: StartAnswer) {
        let _ = (start, node, answer);
    }

    /// Whether the operator's drain of `node` holds, as its live fact stream last stated; none
    /// where the step holds no live stream of the node.
    fn operator_drain(&self, node: &NodeKey) -> Option<bool> {
        let _ = node;
        None
    }

    /// The facts of each node the step's view holds (liveness, free room, origins, holdings);
    /// none where the step reads no facts.
    fn node_facts(&self) -> NodeList {
        NodeList::default()
    }

    /// The provider inventory each node the step's view holds last stated; none where the step
    /// reads no facts.
    fn range_inventories(&self) -> Arc<[Arc<RangeInventory>]> {
        Arc::from([])
    }
}

/// The placement worker as the placement step.
pub struct WorkerPlacer<D: NodeDialer> {
    worker: PlacementWorker<D>,
}

impl<D: NodeDialer> std::fmt::Debug for WorkerPlacer<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerPlacer")
            .field("worker", &self.worker)
            .finish()
    }
}

impl<D: NodeDialer> WorkerPlacer<D> {
    /// The step over a started worker.
    pub fn new(worker: PlacementWorker<D>) -> Self {
        WorkerPlacer { worker }
    }
}

impl<D: NodeDialer> Placer for WorkerPlacer<D> {
    fn place(&self, request: PlaceRequest, wait: Duration) -> BoxFuture<'_, Outcome> {
        // The worker's answer carries its attempt ledger: a failed create names each attempt.
        Box::pin(self.worker.place_within(request, wait))
    }

    fn is_ready(&self) -> bool {
        self.worker.is_ready()
    }

    fn reserve_stock(
        &self,
        key: &StockKey,
        operation: OperationId,
        asked: &[NodeKey],
    ) -> Option<Reservation> {
        self.worker.reserve_stock(key, operation, asked)
    }

    fn take_answered(&self, reservation: Reservation, answer: TakeAnswer) {
        self.worker.take_answered(reservation, answer);
    }

    fn stock_count(&self, key: &StockKey) -> StockCount {
        self.worker.stock_count(key)
    }

    fn stock_nodes(&self, key: &StockKey) -> Vec<NodeKey> {
        self.worker.stock_nodes(key)
    }

    fn plan_start(&self, start: &Start, among: &dyn Fn(&NodeKey) -> bool) -> Vec<NodeKey> {
        self.worker.plan_start(start, among)
    }

    fn plan_children(
        &self,
        start: &Start,
        children: Children,
        among: &dyn Fn(&NodeKey) -> bool,
    ) -> Vec<Vec<NodeKey>> {
        self.worker.plan_children(start, children, among)
    }

    fn start_sent(&self, start: &Start, node: &NodeKey) {
        self.worker.start_sent(start, node);
    }

    fn start_answered(&self, start: &Start, node: &NodeKey, answer: StartAnswer) {
        self.worker.start_answered(start, node, answer);
    }

    fn operator_drain(&self, node: &NodeKey) -> Option<bool> {
        self.worker.operator_drain(node)
    }

    fn node_facts(&self) -> NodeList {
        self.worker.node_facts()
    }

    fn range_inventories(&self) -> Arc<[Arc<RangeInventory>]> {
        self.worker.range_inventories()
    }

    fn set_terms(&self, tenant: TenantId, terms: TenantTerms) -> Result<()> {
        self.worker
            .set_terms(tenant, terms)
            .map_err(|source| ApiError::Placement {
                source,
                location: snafu::location!(),
            })
    }
}

/// The placement step of a replica that cannot dial a placement channel (one with no transport
/// identity): never ready, and every create answers `capacity_unavailable`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoPlacement;

impl Placer for NoPlacement {
    fn place(&self, _request: PlaceRequest, _wait: Duration) -> BoxFuture<'_, Outcome> {
        Box::pin(async {
            Err(Unplaceable::before_any_attempt(Reason::Unplaced(
                agentrun_scheduling::Unplaced::NoCapacity,
            )))
        })
    }

    fn is_ready(&self) -> bool {
        false
    }

    fn set_terms(&self, _tenant: TenantId, _terms: TenantTerms) -> Result<()> {
        Ok(())
    }
}

/// The stray reaper: a ready sandbox an operation went on without (its caller left, or another
/// attempt answered first) is killed at its node. A kill is asked again with a backoff until the
/// node answers, and given up where the incarnation is no longer admitted, since its runs died
/// with it. A bounded number of kills runs at once, the oldest strays first; past a bounded
/// backlog the oldest is left to its TTL.
#[derive(Debug)]
pub struct StrayReaper {
    nodes: Arc<NodeTable>,
    client: Arc<NodeClient>,
    runtime: tokio::runtime::Handle,
    backlog: Arc<Mutex<Backlog>>,
}

/// How many times a stray's kill is asked before it is left to its TTL.
pub const STRAY_KILL_ATTEMPTS: u32 = 8;

/// The kills that run at once: a node that answers none holds its own strays and few others'.
const KILLS_AT_ONCE: usize = 256;

/// The strays that wait for a kill.
const STRAYS_WAITING: usize = 4_096;

/// A sandbox to kill.
#[derive(Debug)]
struct Stray {
    node: NodeKey,
    operation: OperationId,
    sandbox: SandboxId,
}

/// The strays that wait, oldest first, and the tasks that kill them.
#[derive(Debug, Default)]
struct Backlog {
    waiting: VecDeque<Stray>,
    killing: usize,
}

impl Backlog {
    /// Files a stray: whether a task is to be started for the backlog, and the stray it leaves
    /// to its TTL where it is full.
    fn push(&mut self, stray: Stray) -> (bool, Option<Stray>) {
        let left = (self.waiting.len() >= STRAYS_WAITING)
            .then(|| self.waiting.pop_front())
            .flatten();
        self.waiting.push_back(stray);
        let start = self.killing < KILLS_AT_ONCE;
        self.killing += usize::from(start);
        (start, left)
    }

    /// The next stray of a task that finished its last; the task ends where there is none.
    fn next(&mut self) -> Option<Stray> {
        let next = self.waiting.pop_front();
        self.killing -= usize::from(next.is_none());
        next
    }
}

impl StrayReaper {
    /// The reaper over the node table and its control client, spawning on the current runtime.
    pub fn new(nodes: Arc<NodeTable>, client: Arc<NodeClient>) -> Result<Self> {
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| ApiError::config("the stray reaper starts outside a runtime"))?;
        Ok(StrayReaper {
            nodes,
            client,
            runtime,
            backlog: Arc::default(),
        })
    }

    /// Kills `sandbox` at `node`: answered once the node answers the kill, or once the incarnation
    /// is gone; `false` where every attempt went unanswered.
    pub async fn kill(
        nodes: &NodeTable,
        client: &NodeClient,
        node: &NodeKey,
        operation: OperationId,
        sandbox: SandboxId,
        backoff: Duration,
    ) -> bool {
        let instance = node.incarnation.uuid();
        let Ok(key) = agentrun_domain::IdempotencyKey::parse(&format!("stray-{operation}")) else {
            return false;
        };
        let empty = serde_json::Map::new();
        let Ok((_, mutation)) = crate::service::mutation(
            sandbox.tenant(),
            &sandbox,
            agentrun_identity::DigestRoute::SandboxesKill,
            &empty,
            &key,
        ) else {
            return false;
        };
        let Ok(body) = crate::store::encode(
            "kill",
            &agentrun_internal_api::models::NodeKillRequest {
                mutation,
                run: None,
            },
        ) else {
            return false;
        };
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("kill");
        let mut wait = backoff;
        for _ in 0..STRAY_KILL_ATTEMPTS {
            let Some(entry) = nodes
                .view()
                .incarnation(node.node_id.as_str(), &instance)
                .cloned()
            else {
                tracing::info!(%node, %sandbox, "a stray's incarnation is gone; its run ended with it");
                return true;
            };
            match client
                .send(
                    &entry,
                    http::Method::POST,
                    &path,
                    Some(body.clone()),
                    crate::nodes::VM_WORK,
                )
                .await
            {
                // An answer ends the reap: the kill landed, the run had ended already, or the
                // node refuses for good.
                Ok(reply) if !reply.status.is_server_error() => {
                    tracing::info!(%node, %operation, %sandbox, status = %reply.status, "a stray sandbox is killed");
                    return true;
                }
                Ok(reply) => {
                    tracing::warn!(%node, %sandbox, status = %reply.status, "a stray's kill is refused for now");
                }
                Err(error) => {
                    tracing::warn!(%node, %sandbox, %error, "a stray's kill went unanswered");
                }
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(Duration::from_secs(2));
        }
        false
    }
}

impl Strays for StrayReaper {
    fn stray(&self, node: &NodeKey, operation: OperationId, sandbox: SandboxId) {
        tracing::info!(%node, %operation, %sandbox, "a stray sandbox to kill");
        let (start, left) = self.backlog.lock().push(Stray {
            node: node.clone(),
            operation,
            sandbox,
        });
        if let Some(Stray {
            node,
            operation,
            sandbox,
        }) = left
        {
            tracing::warn!(%node, %operation, %sandbox, "too many strays wait: this one is left to its TTL");
        }
        if !start {
            return;
        }
        let nodes = Arc::clone(&self.nodes);
        let client = Arc::clone(&self.client);
        let backlog = Arc::clone(&self.backlog);
        self.runtime.spawn(async move {
            loop {
                let next = backlog.lock().next();
                let Some(stray) = next else {
                    return;
                };
                let _ = StrayReaper::kill(
                    &nodes,
                    &client,
                    &stray.node,
                    stray.operation,
                    stray.sandbox,
                    Duration::from_millis(200),
                )
                .await;
            }
        });
    }
}

/// The admitted nodes of the node table, as the placement worker dials them.
#[derive(Debug)]
pub struct TableMembership {
    nodes: Arc<NodeTable>,
}

impl TableMembership {
    /// The membership of `nodes`.
    pub fn new(nodes: Arc<NodeTable>) -> Self {
        TableMembership { nodes }
    }
}

impl Membership for TableMembership {
    fn admitted(&self) -> Vec<NodeTarget> {
        self.nodes
            .view()
            .nodes()
            .filter_map(|node| {
                Some(NodeTarget {
                    key: NodeKey::new(
                        node.node_id.clone(),
                        InstanceId::from_uuid(agentrun_identity::Uuid::from_bytes(
                            *node.instance.as_bytes(),
                        )),
                    ),
                    address: node.fact_address.clone()?,
                })
            })
            .collect()
    }
}

/// Each admitted node's own control token, as the node table's admissions hold it: the worker
/// reads it at each dial, so a channel to a node carries that node's token and no other's.
#[derive(Clone, Debug)]
pub struct AdmittedTokens {
    client: Arc<NodeClient>,
}

impl AdmittedTokens {
    /// The tokens of `client`'s admissions.
    pub fn new(client: Arc<NodeClient>) -> Self {
        AdmittedTokens { client }
    }
}

impl Keyring for AdmittedTokens {
    fn control_token(&self, node: &NodeKey) -> Option<String> {
        let instance = node.incarnation.uuid();
        self.client
            .admissions()
            .control_token(&node.node_id, &instance)
            .map(|token| token.to_string())
    }
}

#[cfg(test)]
#[path = "placement.test.rs"]
mod tests;
