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
use agentrun_cp_placement::delivered::Delivery;
use agentrun_cp_placement::engine::{PlaceRequest, Reason, Unplaceable};
use agentrun_cp_placement::nodes::NodeList;
use agentrun_cp_placement::planner::{Children, Start, StartAnswer};
use agentrun_cp_placement::takes::{Reservation, StockCount, TakeAnswer};
use agentrun_cp_placement::worker::{Membership, PlacementWorker, Strays};
use agentrun_error::PublicCode;
use agentrun_identity::{InstanceId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models::{
    InternalErrorCode, NodeKillRequest, NodeSandboxLifecycle, NodeSandboxRecord,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_scheduling::{NodeKey, StockKey, TenantTerms};
use parking_lot::Mutex;

use crate::error::{ApiError, Result};
use crate::metrics::{API_METRICS, StrayEndLabel};
use crate::nodes::{NodeClient, NodeTable};
use crate::transport::BoxFuture;

/// The placement step.
pub trait Placer: Send + Sync + std::fmt::Debug + 'static {
    /// Queues a create and answers the placed sandbox, or why it was not placed with every node
    /// an attempt of it went to. Past `wait` the create ends, and the answer says whether an
    /// attempt may have left a sandbox. Dropping the future cancels the operation, and a placed
    /// sandbox the caller does not accept is killed at its node.
    fn place(&self, request: PlaceRequest, wait: Duration) -> BoxFuture<'_, Delivery>;

    /// Waits until what became of everything sent for `operation`, whose create was answered or
    /// abandoned, is known: from then on it has no sandbox but one it handed over and a stray it
    /// reported. `false` where nobody will know.
    fn ended(&self, operation: OperationId) -> BoxFuture<'_, bool> {
        let _ = operation;
        Box::pin(async { true })
    }

    /// Whether an attempt left for a node for `operation`, whose create waits or was abandoned.
    /// `true` where that is not known.
    fn is_sent(&self, operation: OperationId) -> bool {
        let _ = operation;
        true
    }

    /// What may still leave a sandbox nobody has: creates whose attempts are not all known to have
    /// ended, and strays not killed yet.
    fn unsettled(&self) -> usize {
        0
    }

    /// Whether the engine can run a round: it turned lately and one admitted node is live.
    fn is_ready(&self) -> bool;

    /// Whether the engine turned lately, with a live node to place on or none.
    fn turns(&self) -> bool;

    /// Why a create of `tenant` that came now would be refused before any node is asked, so that
    /// nothing is charged for it.
    fn admits(&self, tenant: TenantId) -> std::result::Result<(), Reason> {
        let _ = tenant;
        Ok(())
    }

    /// Waits for the end of a task this step cannot go on without, and names it. A step with no
    /// task of its own never answers.
    fn task_ended(&self) -> BoxFuture<'static, &'static str> {
        Box::pin(std::future::pending())
    }

    /// Installs the fairness terms of tenants: all of them, or none where one is refused.
    fn set_terms(&self, terms: &[(TenantId, TenantTerms)]) -> Result<()>;

    /// A tenant's fairness terms: those installed, else the default.
    fn terms(&self, tenant: TenantId) -> TenantTerms {
        let _ = tenant;
        TenantTerms::default()
    }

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

    /// How long ago `node` was last heard on its placement channel; none where the step never had
    /// one.
    fn silent_for(&self, node: &NodeKey) -> Option<Duration> {
        let _ = node;
        None
    }

    /// The facts of each node the step's view holds (liveness, free room, origins, holdings);
    /// none where the step reads no facts.
    fn node_facts(&self) -> NodeList {
        NodeList::default()
    }
}

/// The placement worker as the placement step.
pub struct WorkerPlacer<D: NodeDialer> {
    worker: PlacementWorker<D>,
    strays: Arc<StrayReaper>,
}

impl<D: NodeDialer> std::fmt::Debug for WorkerPlacer<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerPlacer")
            .field("worker", &self.worker)
            .finish()
    }
}

impl<D: NodeDialer> WorkerPlacer<D> {
    /// The step over a started worker, whose strays go to `strays`.
    pub fn new(worker: PlacementWorker<D>, strays: Arc<StrayReaper>) -> Self {
        WorkerPlacer { worker, strays }
    }
}

impl<D: NodeDialer> Placer for WorkerPlacer<D> {
    fn unsettled(&self) -> usize {
        // The worker first: what it lets go of between the two is with the strays by then.
        self.worker.unsettled() + self.strays.waiting()
    }

    fn place(&self, request: PlaceRequest, wait: Duration) -> BoxFuture<'_, Delivery> {
        // The worker's answer carries its attempt ledger: a failed create names each attempt.
        Box::pin(self.worker.place_within(request, wait))
    }

    fn ended(&self, operation: OperationId) -> BoxFuture<'_, bool> {
        Box::pin(self.worker.ended(operation))
    }

    fn is_sent(&self, operation: OperationId) -> bool {
        self.worker.is_sent(operation)
    }

    fn is_ready(&self) -> bool {
        self.worker.is_ready()
    }

    fn turns(&self) -> bool {
        self.worker.turns()
    }

    fn admits(&self, tenant: TenantId) -> std::result::Result<(), Reason> {
        self.worker.admits(tenant)
    }

    fn task_ended(&self) -> BoxFuture<'static, &'static str> {
        Box::pin(self.worker.task_ended())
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

    fn silent_for(&self, node: &NodeKey) -> Option<Duration> {
        self.worker.silent_for(node)
    }

    fn node_facts(&self) -> NodeList {
        self.worker.node_facts()
    }

    fn set_terms(&self, terms: &[(TenantId, TenantTerms)]) -> Result<()> {
        // The worker refuses terms that do not validate and nothing else: checked first, none is
        // refused halfway.
        for (tenant, terms) in terms {
            terms
                .validate()
                .map_err(|error| ApiError::config(format!("the terms of {tenant}: {error}")))?;
        }
        for (tenant, terms) in terms {
            self.worker
                .set_terms(*tenant, *terms)
                .map_err(|source| ApiError::Placement {
                    source,
                    location: snafu::location!(),
                })?;
        }
        Ok(())
    }

    fn terms(&self, tenant: TenantId) -> TenantTerms {
        self.worker.terms(tenant)
    }
}

/// The placement step of a replica that cannot dial a placement channel (one with no transport
/// identity): never ready, and every create answers `capacity_unavailable`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoPlacement;

impl Placer for NoPlacement {
    fn place(&self, _request: PlaceRequest, _wait: Duration) -> BoxFuture<'_, Delivery> {
        Box::pin(async {
            Err(Unplaceable::before_any_attempt(Reason::Unplaced(
                agentrun_scheduling::Unplaced::NoCapacity,
            )))
        })
    }

    fn is_ready(&self) -> bool {
        false
    }

    fn turns(&self) -> bool {
        false
    }

    fn set_terms(&self, _terms: &[(TenantId, TenantTerms)]) -> Result<()> {
        Ok(())
    }
}

/// The stray reaper: a ready sandbox an operation went on without (its caller left, or another
/// attempt answered first) is killed at its node. A kill is asked again with a backoff until the
/// node says that the run ended or that it holds none, and given up where the incarnation is no
/// longer admitted, since its runs died with it. A bounded number of kills runs at once, the
/// oldest strays first; past a bounded backlog the oldest is left to its TTL.
#[derive(Debug)]
pub struct StrayReaper {
    nodes: Arc<NodeTable>,
    client: Arc<NodeClient>,
    runtime: tokio::runtime::Handle,
    backlog: Arc<Mutex<Backlog>>,
}

/// How many times a stray's kill is asked before it is left to its TTL: with the wait doubling to
/// [`STRAY_KILL_BACKOFF_MAX`], most of a minute, which a node that starts again needs.
pub const STRAY_KILL_ATTEMPTS: u32 = 10;

/// The longest wait before a kill is asked again.
pub const STRAY_KILL_BACKOFF_MAX: Duration = Duration::from_secs(10);

/// The kills that run at once: a node that answers none holds its own strays and few others'.
const KILLS_AT_ONCE: usize = 1_024;

/// How the kill of a sandbox ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Killed {
    /// The node ended its run.
    Ended,
    /// The node holds no run of it, or the incarnation that did is gone.
    NotHeld,
    /// The node did not say that it ended: what it last refused with, or none where it never
    /// answered.
    GaveUp(Option<InternalErrorCode>),
}

impl Killed {
    /// Whether the sandbox runs no more.
    pub fn is_over(self) -> bool {
        !matches!(self, Killed::GaveUp(_))
    }
}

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

    /// The strays that are not killed yet.
    pub fn waiting(&self) -> usize {
        let backlog = self.backlog.lock();
        backlog.waiting.len() + backlog.killing
    }

    /// Kills `sandbox` at `node`, and answers how that ended. Only what the node itself says ends
    /// it: any other answer, a proxy's included, and none, has it asked again.
    ///
    /// A repeat after silence carries the operation of the kill before, which may have landed. One
    /// after a refusal is a new operation: a node that could not stop the VM keeps that kill as
    /// failed, and would answer its repeats from the record and not try again.
    pub async fn kill(
        nodes: &NodeTable,
        client: &NodeClient,
        node: &NodeKey,
        operation: OperationId,
        sandbox: SandboxId,
        backoff: Duration,
    ) -> Killed {
        let end = Self::kill_until_over(nodes, client, node, operation, sandbox, backoff).await;
        let label = match end {
            Killed::Ended => StrayEndLabel::Ended,
            Killed::NotHeld => StrayEndLabel::NotHeld,
            Killed::GaveUp(_) => StrayEndLabel::GaveUp,
        };
        API_METRICS.strays_total.with(label).inc();
        match end {
            Killed::GaveUp(refusal) => {
                tracing::warn!(%node, %operation, %sandbox, ?refusal, "a stray sandbox is not killed: it runs until its TTL");
            }
            _ => {
                tracing::info!(%node, %operation, %sandbox, ?end, "a stray sandbox is over");
            }
        }
        end
    }

    async fn kill_until_over(
        nodes: &NodeTable,
        client: &NodeClient,
        node: &NodeKey,
        operation: OperationId,
        sandbox: SandboxId,
        backoff: Duration,
    ) -> Killed {
        let instance = node.incarnation.uuid();
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox)
            .verb("kill");
        let mut wait = backoff;
        let mut refusal = None;
        let mut round = 0;
        for attempt in 0..STRAY_KILL_ATTEMPTS {
            if attempt > 0 {
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(STRAY_KILL_BACKOFF_MAX);
            }
            let Some(entry) = nodes
                .view()
                .incarnation(node.node_id.as_str(), &instance)
                .cloned()
            else {
                return Killed::NotHeld;
            };
            let body = match stray_kill(operation, sandbox, round) {
                Ok(body) => body,
                Err(error) => {
                    tracing::error!(%error, "a stray's kill does not encode");
                    return Killed::GaveUp(None);
                }
            };
            let answer = client
                .verb::<NodeSandboxRecord>(
                    &entry,
                    http::Method::POST,
                    &path,
                    Some(body),
                    crate::nodes::VM_WORK,
                )
                .await;
            match answer {
                Ok(answer)
                    if matches!(
                        answer.body.state,
                        NodeSandboxLifecycle::TerminalLocal | NodeSandboxLifecycle::Killing
                    ) =>
                {
                    return Killed::Ended;
                }
                Ok(answer) => {
                    tracing::warn!(%node, %sandbox, state = ?answer.body.state, "a stray's kill left it running");
                    round += 1;
                }
                Err(ApiError::Answered { code, .. }) => match code {
                    InternalErrorCode::NotFound | InternalErrorCode::Gone => {
                        return Killed::NotHeld;
                    }
                    // Its control token was changed: the next attempt presents the one the
                    // admissions name by then. The node journaled nothing.
                    InternalErrorCode::Unauthenticated | InternalErrorCode::Forbidden => {
                        refusal = Some(code);
                    }
                    code => {
                        tracing::warn!(%node, %sandbox, %code, "a stray's kill is refused");
                        refusal = Some(code);
                        round += 1;
                    }
                },
                Err(error) => {
                    tracing::warn!(%node, %sandbox, %error, "a stray's kill went unanswered");
                }
            }
        }
        Killed::GaveUp(refusal)
    }
}

/// The body of the kill `round` of the stray `sandbox` that `operation` left.
fn stray_kill(operation: OperationId, sandbox: SandboxId, round: u32) -> Result<Vec<u8>> {
    let key = format!("stray-{operation}-{round}");
    let key = agentrun_domain::IdempotencyKey::parse(&key)
        .map_err(|error| ApiError::refused(PublicCode::Internal, error.to_string()))?;
    let (_, mutation) = crate::service::mutation(
        sandbox.tenant(),
        &sandbox,
        agentrun_identity::DigestRoute::SandboxesKill,
        &serde_json::Map::new(),
        &key,
    )?;
    let kill = NodeKillRequest {
        mutation,
        run: None,
    };
    crate::store::encode("kill", &kill)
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
            API_METRICS.strays_total.with(StrayEndLabel::Dropped).inc();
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
