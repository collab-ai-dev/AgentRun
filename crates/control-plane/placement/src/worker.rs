//! The placement worker of a scheduler replica: the supervisor that keeps a placement channel to
//! each admitted node, the fact applier, the engine's turns, the dispatch tasks, and the step of
//! the create boundary that turns a create into a placed sandbox.
//!
//! The engine and the fact applier share the node view under one lock. The engine runs one
//! turn at a time: it applies answers and dispatch results (bounded), handles commands
//! (bounded), then, where a tick or an arrival woke it, runs one round. A dispatch task calls
//! its node and waits for its answer up to the call timeout, so a node that does not answer
//! holds one task and one grant, and no other create waits for it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentrun_identity::{OperationId, SchedulerInstanceId};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{
    DomainId, MAX_ANSWERS_PER_TURN, MAX_COMMANDS_PER_TURN, NODE_MAILBOX_CAPACITY, NodeKey,
    PlacementSettings, Round, TenantTerms, Turn, UnixMs, WaitTicket, Wake, WarmKeyText,
    engine_ready,
};
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_stream::wrappers::ReceiverStream;

use crate::board::FaultBoard;
use crate::channel::{ChannelSession, Inbound};
use crate::claims::InFlightClaims;
use crate::client::{CallOutcome, Keyring, NodeClient, NodeDialer, NodeTarget, dial_error};
use crate::engine::{
    Context, DispatchResult, Effect, NodeEvent, Outcome, PlaceRequest, PlacementEngine, Reason,
    TicketsOutcome, Unplaceable,
};
use crate::error::{ChannelEndedSnafu, Result};
use crate::view::{Applied, NodeView};
use agentrun_fact_wire::{DrainProgress, FactEvent, FactPayload};
use agentrun_placement_wire::convert::{NodeRejection, Offer};

/// The admitted nodes, as the control store lists them.
pub trait Membership: Send + Sync + 'static {
    /// Every admitted `(node, incarnation)` with its fact address.
    fn admitted(&self) -> Vec<NodeTarget>;
}

/// The wall clock the worker reads; the engine itself reads none.
pub trait Clock: Send + Sync + 'static {
    /// The instant now.
    fn now(&self) -> UnixMs;
}

/// The system clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> UnixMs {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        UnixMs(u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
    }
}

/// What the worker is told of a ready sandbox an operation went on without: a stray to kill.
pub trait Strays: Send + Sync + 'static {
    /// A stray sandbox at `node`.
    fn stray(&self, node: &NodeKey, operation: OperationId, sandbox: agentrun_identity::SandboxId);
}

/// The worker's configuration.
#[derive(Clone, Debug)]
pub struct WorkerConfig {
    /// The placement settings.
    pub settings: PlacementSettings,
    /// This replica.
    pub scheduler: SchedulerInstanceId,
    /// The domain it places in.
    pub domain: DomainId,
    /// How often the supervisor reads the membership.
    pub supervise_every: Duration,
}

impl WorkerConfig {
    /// The defaults for `scheduler` in `domain`.
    pub fn new(scheduler: SchedulerInstanceId, domain: DomainId) -> Self {
        WorkerConfig {
            settings: PlacementSettings::default(),
            scheduler,
            domain,
            supervise_every: Duration::from_secs(1),
        }
    }
}

/// What a node's channel task is told to send.
#[derive(Clone, Debug)]
enum Command {
    Ticket(Box<WaitTicket>),
    CancelTicket(OperationId, agentrun_identity::WaitTicketId),
    Decline(OperationId, agentrun_identity::OfferId),
}

/// What a ticket dispatch hears from the channels.
#[derive(Debug)]
enum TicketEvent {
    Offer(Box<Offer>),
    Rejected(NodeKey, NodeRejection),
    Terminated(NodeKey),
    Committed(NodeKey, Box<wire::CreateReply>),
    Abort,
}

/// What waits for the engine.
#[derive(Debug)]
enum Turned {
    Result(Box<DispatchResult>),
    Event(Box<NodeEvent>),
}

#[derive(Debug)]
enum EngineCommand {
    Cancel(OperationId),
}

struct Connection<S> {
    client: NodeClient<S>,
    mailbox: mpsc::Sender<Command>,
    epoch: u64,
    task: JoinHandle<()>,
}

struct Core {
    view: NodeView,
    engine: PlacementEngine,
    last_turn: UnixMs,
    last_round: UnixMs,
}

struct Shared<D: NodeDialer> {
    config: WorkerConfig,
    core: Mutex<Core>,
    board: FaultBoard,
    claims: InFlightClaims,
    dialer: D,
    keyring: Arc<dyn Keyring>,
    membership: Arc<dyn Membership>,
    clock: Arc<dyn Clock>,
    strays: Option<Arc<dyn Strays>>,
    connections: Mutex<BTreeMap<NodeKey, Connection<D::Service>>>,
    dialing: Mutex<BTreeSet<NodeKey>>,
    waiters: Mutex<AHashMap<OperationId, oneshot::Sender<Outcome>>>,
    routes: Mutex<AHashMap<OperationId, mpsc::Sender<TicketEvent>>>,
    results: mpsc::UnboundedSender<Turned>,
    commands: mpsc::UnboundedSender<EngineCommand>,
    arrival: Notify,
    epoch: AtomicU64,
    applier_running: AtomicBool,
}

/// The placement worker.
pub struct PlacementWorker<D: NodeDialer> {
    shared: Arc<Shared<D>>,
    tasks: Vec<JoinHandle<()>>,
}

impl<D: NodeDialer> std::fmt::Debug for PlacementWorker<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlacementWorker")
            .field("scheduler", &self.shared.config.scheduler)
            .finish_non_exhaustive()
    }
}

impl<D: NodeDialer> Drop for PlacementWorker<D> {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
        for (_, connection) in std::mem::take(&mut *self.shared.connections.lock()) {
            connection.task.abort();
        }
    }
}

/// One node's warm stock of one key of a tenant, as the node last reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarmHeld {
    /// The node.
    pub node: NodeKey,
    /// The key.
    pub key: String,
    /// Idle stock ready to take.
    pub ready: u64,
    /// Stock being built.
    pub creating: u64,
}

/// The parts a worker runs over.
pub struct WorkerParts<D> {
    /// The transport.
    pub dialer: D,
    /// Each node's control token.
    pub keyring: Arc<dyn Keyring>,
    /// The admitted nodes.
    pub membership: Arc<dyn Membership>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// Where strays go; `None` logs them.
    pub strays: Option<Arc<dyn Strays>>,
}

impl<D> std::fmt::Debug for WorkerParts<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerParts").finish_non_exhaustive()
    }
}

impl<D: NodeDialer> PlacementWorker<D> {
    /// Starts a worker on the ambient runtime.
    pub fn start(config: WorkerConfig, parts: WorkerParts<D>) -> Result<Self> {
        let engine =
            PlacementEngine::new(config.settings, config.scheduler, config.domain.clone())?;
        let view = NodeView::new(config.domain.clone(), config.settings.node_silent_beats);
        let (results, results_rx) = mpsc::unbounded_channel();
        let (commands, commands_rx) = mpsc::unbounded_channel();
        let now = parts.clock.now();
        let shared = Arc::new(Shared {
            core: Mutex::new(Core {
                view,
                engine,
                last_turn: now,
                last_round: now,
            }),
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            dialer: parts.dialer,
            keyring: parts.keyring,
            membership: parts.membership,
            clock: parts.clock,
            strays: parts.strays,
            connections: Mutex::new(BTreeMap::new()),
            dialing: Mutex::new(BTreeSet::new()),
            waiters: Mutex::new(AHashMap::new()),
            routes: Mutex::new(AHashMap::new()),
            results,
            commands,
            arrival: Notify::new(),
            epoch: AtomicU64::new(0),
            applier_running: AtomicBool::new(true),
            config,
        });
        let engine_task = tokio::spawn(engine_loop(Arc::clone(&shared), results_rx, commands_rx));
        let supervisor = tokio::spawn(supervise(Arc::clone(&shared)));
        Ok(PlacementWorker {
            shared,
            tasks: vec![engine_task, supervisor],
        })
    }

    /// Installs a tenant's terms.
    pub fn set_terms(&self, tenant: agentrun_identity::TenantId, terms: TenantTerms) -> Result<()> {
        self.shared.core.lock().engine.set_terms(tenant, terms)
    }

    /// Whether the worker is ready: its engine turned lately, its applier runs, and one admitted
    /// node is live.
    pub fn is_ready(&self) -> bool {
        let now = self.shared.clock.now();
        let core = self.shared.core.lock();
        let live = core
            .view
            .membership()
            .iter()
            .any(|node| core.view.is_live(node));
        live && engine_ready(
            core.last_turn,
            now,
            self.shared.config.settings.round_interval_ms,
            self.shared.applier_running.load(Ordering::Acquire),
        )
    }

    /// The warm stock of `tenant` each live, undrained node last reported, by key.
    pub fn warm_stock(&self, tenant: agentrun_identity::TenantId) -> Vec<WarmHeld> {
        let core = self.shared.core.lock();
        let mut held = Vec::new();
        for node in core.view.membership() {
            if !core.view.is_live(node) {
                continue;
            }
            let Some(state) = core.view.state(node) else {
                continue;
            };
            if state.host().is_some_and(|host| host.draining) {
                continue;
            }
            for ((owner, key), stock) in state.warm() {
                if *owner == tenant {
                    held.push(WarmHeld {
                        node: node.clone(),
                        key: key.as_str().to_owned(),
                        ready: stock.ready,
                        creating: stock.creating,
                    });
                }
            }
        }
        held
    }

    /// Counts one sandbox this replica took of `held`, stock of `tenant` that
    /// [`PlacementWorker::warm_stock`] answered, until its node reports it gone.
    pub fn stock_taken(&self, tenant: agentrun_identity::TenantId, held: &WarmHeld) {
        let now = self.shared.clock.now();
        let core = self.shared.core.lock();
        count_take(&core.view, &self.shared.claims, tenant, held, now);
    }

    /// Whether the operator's drain of `node` holds, as its live stream last stated; none where
    /// the worker holds no live stream of it.
    pub fn operator_drain(&self, node: &NodeKey) -> Option<bool> {
        let core = self.shared.core.lock();
        operator_drain(&core.view, node)
    }

    /// The facts of each opened node of the view, as a round reads them: its liveness, free
    /// room, origins and holdings.
    pub fn node_facts(&self) -> Vec<Arc<agentrun_scheduling::NodeSnapshot>> {
        self.shared.core.lock().view.nodes()
    }

    /// The provider inventory each opened node of the view last stated.
    pub fn range_inventories(&self) -> Vec<crate::view::RangeInventory> {
        self.shared.core.lock().view.range_inventories()
    }

    /// The nodes the worker holds a channel to.
    pub fn connected(&self) -> Vec<NodeKey> {
        self.shared.connections.lock().keys().cloned().collect()
    }

    /// Reads the membership now and dials what is missing, without waiting for the next tick.
    pub async fn supervise_now(&self) {
        supervise_once(&self.shared).await;
    }

    /// The create boundary's placement step: queues the create, and answers the placed sandbox
    /// or why it was not placed. A caller that stops waiting cancels the operation.
    pub async fn place(&self, request: PlaceRequest) -> Outcome {
        let operation = request.operation;
        let (tx, rx) = oneshot::channel();
        self.shared.waiters.lock().insert(operation, tx);
        let now = self.shared.clock.now();
        let submitted = self.shared.core.lock().engine.submit(request, now);
        if let Err(why) = submitted {
            self.shared.waiters.lock().remove(&operation);
            return Err(Unplaceable::before_any_attempt(why));
        }
        self.shared.arrival.notify_one();
        let mut guard = CancelOnDrop {
            operation,
            commands: self.shared.commands.clone(),
            armed: true,
        };
        let outcome = rx.await;
        guard.armed = false;
        outcome.unwrap_or(Err(Unplaceable::before_any_attempt(Reason::Cancelled)))
    }
}

/// Counts a take of `held` in `claims`, unless `view` holds a report that shows it already: one
/// may come before the take's own answer.
fn count_take(
    view: &NodeView,
    claims: &InFlightClaims,
    tenant: agentrun_identity::TenantId,
    held: &WarmHeld,
    now: UnixMs,
) {
    let (Ok(key), Some(state)) = (WarmKeyText::parse(&held.key), view.state(&held.node)) else {
        return;
    };
    let ready = state
        .warm()
        .find(|((owner, of), _)| *owner == tenant && *of == key)
        .map_or(0, |(_, stock)| stock.ready);
    if ready >= held.ready {
        claims.take(&held.node, key, state.state_seq(), now);
    }
}

/// Whether the operator's drain of `node` holds in `view`; none where it is not live there or
/// has stated no host facts.
fn operator_drain(view: &NodeView, node: &NodeKey) -> Option<bool> {
    let host = view
        .is_live(node)
        .then(|| view.state(node))
        .flatten()?
        .host()?;
    Some(host.drain_progress != DrainProgress::Open)
}

/// Cancels an operation whose caller stopped waiting.
struct CancelOnDrop {
    operation: OperationId,
    commands: mpsc::UnboundedSender<EngineCommand>,
    armed: bool,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.commands.send(EngineCommand::Cancel(self.operation));
        }
    }
}

// ---- The supervisor.

async fn supervise<D: NodeDialer>(shared: Arc<Shared<D>>) {
    let mut tick = tokio::time::interval(shared.config.supervise_every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        supervise_once(&shared).await;
    }
}

async fn supervise_once<D: NodeDialer>(shared: &Arc<Shared<D>>) {
    let targets = shared.membership.admitted();
    let keys: BTreeSet<NodeKey> = targets.iter().map(|target| target.key.clone()).collect();
    let gone = shared.core.lock().view.set_membership(keys.clone());
    // Detach a node that left or changed its incarnation.
    let stale: Vec<NodeKey> = shared
        .connections
        .lock()
        .keys()
        .filter(|key| !keys.contains(*key))
        .cloned()
        .collect();
    for key in stale.iter().chain(gone.iter()) {
        close(shared, key);
    }
    for target in targets {
        let attached = shared.connections.lock().contains_key(&target.key);
        if attached || !shared.dialing.lock().insert(target.key.clone()) {
            continue;
        }
        let shared = Arc::clone(shared);
        tokio::spawn(async move {
            let key = target.key.clone();
            if let Err(error) = connect(&shared, target).await {
                tracing::warn!(node = %key, error = ?error, "cannot open a placement channel");
            }
            shared.dialing.lock().remove(&key);
        });
    }
}

fn close<D: NodeDialer>(shared: &Shared<D>, key: &NodeKey) {
    if let Some(connection) = shared.connections.lock().remove(key) {
        connection.task.abort();
    }
    detached(shared, key);
}

fn detached<D: NodeDialer>(shared: &Shared<D>, key: &NodeKey) {
    shared.core.lock().view.detach(key);
    shared.board.forget(&key.node_id);
    shared.claims.forget(key);
    let _ = shared
        .results
        .send(Turned::Event(Box::new(NodeEvent::Detached {
            node: key.clone(),
        })));
}

async fn connect<D: NodeDialer>(shared: &Arc<Shared<D>>, target: NodeTarget) -> Result<()> {
    let service = shared
        .dialer
        .dial(&target)
        .await
        .map_err(|error| dial_error(&target, error))?;
    let token = shared.keyring.control_token(&target.key);
    let timeout = Duration::from_millis(shared.config.settings.node_request_timeout_ms);
    let client = NodeClient::new(target.key.clone(), service, token.as_deref(), timeout)?;
    let epoch = shared.epoch.fetch_add(1, Ordering::AcqRel) + 1;
    let mut session = ChannelSession::new(target.key.clone(), shared.config.scheduler, epoch)?;
    // The hello takes the first sequence; the loop continues from it.
    let (outbound, outbound_rx) = mpsc::channel(NODE_MAILBOX_CAPACITY);
    let _ = outbound.try_send(session.hello());
    let stream = tokio::time::timeout(
        Duration::from_millis(shared.config.settings.node_connect_timeout_ms),
        client.open_channel(ReceiverStream::new(outbound_rx)),
    )
    .await;
    let stream = match stream {
        Ok(stream) => stream?,
        Err(_) => {
            return crate::error::TimeoutSnafu {
                what: "placement channel",
            }
            .fail();
        }
    };
    let (mailbox, mailbox_rx) = mpsc::channel(NODE_MAILBOX_CAPACITY);
    shared
        .core
        .lock()
        .view
        .attach(target.key.clone(), shared.clock.now());
    // The loop starts once its connection is registered, so its end always finds it.
    let (registered, registered_rx) = oneshot::channel();
    let task = tokio::spawn(channel_loop(
        Arc::clone(shared),
        target.key.clone(),
        session,
        stream,
        outbound,
        mailbox_rx,
        registered_rx,
    ));
    let previous = shared.connections.lock().insert(
        target.key.clone(),
        Connection {
            client,
            mailbox,
            epoch,
            task,
        },
    );
    if let Some(previous) = previous {
        previous.task.abort();
    }
    let _ = registered.send(());
    Ok(())
}

// ---- A node's placement channel.

async fn channel_loop<D: NodeDialer>(
    shared: Arc<Shared<D>>,
    key: NodeKey,
    mut session: ChannelSession,
    mut stream: tonic::Streaming<wire::NodeFrame>,
    outbound: mpsc::Sender<wire::SchedulerFrame>,
    mut mailbox: mpsc::Receiver<Command>,
    registered: oneshot::Receiver<()>,
) {
    if registered.await.is_err() {
        return;
    }
    let why = loop {
        tokio::select! {
            frame = stream.message() => match frame {
                Ok(Some(frame)) => {
                    if let Err(error) = inbound(&shared, &key, &mut session, &frame, &outbound) {
                        break Some(error);
                    }
                }
                Ok(None) => break None,
                Err(status) => {
                    tracing::info!(node = %key, %status, "placement channel ended");
                    break None;
                }
            },
            command = mailbox.recv() => {
                let Some(command) = command else { break None };
                let frame = match command {
                    Command::Ticket(ticket) => match session.enqueue_ticket(&ticket) {
                        Ok(frame) => frame,
                        Err(error) => break Some(error),
                    },
                    Command::CancelTicket(operation, ticket) => session.cancel_ticket(operation, ticket),
                    Command::Decline(operation, offer) => session.decline_offer(operation, offer),
                };
                if outbound.try_send(frame).is_err() {
                    break Some(ChannelEndedSnafu { node: key.to_string() }.build());
                }
            }
        }
    };
    if let Some(error) = why {
        tracing::warn!(node = %key, %error, "placement channel refused a frame");
    }
    let mine = {
        let mut connections = shared.connections.lock();
        let mine = connections
            .get(&key)
            .is_some_and(|connection| connection.epoch == session.epoch());
        if mine {
            // This task ends itself: dropping its handle does not abort it.
            connections.remove(&key);
        }
        mine
    };
    if mine {
        detached(&shared, &key);
    }
}

fn inbound<D: NodeDialer>(
    shared: &Arc<Shared<D>>,
    key: &NodeKey,
    session: &mut ChannelSession,
    frame: &wire::NodeFrame,
    outbound: &mpsc::Sender<wire::SchedulerFrame>,
) -> Result<()> {
    let now = shared.clock.now();
    let inbound = session.receive(frame)?;
    shared.core.lock().view.heard(key, now);
    match inbound {
        Inbound::HelloAck => {}
        Inbound::Fact(payload) => apply_fact(shared, key, session, &payload, outbound, now)?,
        Inbound::TicketAck { .. } => {}
        Inbound::TicketRejected {
            operation,
            rejection,
        } => route(
            shared,
            operation,
            TicketEvent::Rejected(key.clone(), rejection),
        ),
        Inbound::TicketTerminated { operation, .. } => {
            route(shared, operation, TicketEvent::Terminated(key.clone()));
        }
        Inbound::TicketCommitted { operation, reply } => {
            let sender = shared.routes.lock().get(&operation).cloned();
            match sender {
                Some(sender) => {
                    let _ = sender.try_send(TicketEvent::Committed(key.clone(), reply));
                }
                None => {
                    let _ = shared
                        .results
                        .send(Turned::Event(Box::new(NodeEvent::Settled {
                            node: key.clone(),
                            reply: *reply,
                        })));
                }
            }
        }
        Inbound::Offer(offer) => {
            let operation = offer.operation;
            let offer_id = offer.offer_id;
            let sender = shared.routes.lock().get(&operation).cloned();
            let delivered =
                sender.is_some_and(|sender| sender.try_send(TicketEvent::Offer(offer)).is_ok());
            if !delivered {
                // Nobody waits for it: decline it, one-way.
                let frame = session.decline_offer(operation, offer_id);
                let _ = outbound.try_send(frame);
            }
        }
        Inbound::CreateSettled { reply, .. } => {
            let _ = shared
                .results
                .send(Turned::Event(Box::new(NodeEvent::Settled {
                    node: key.clone(),
                    reply: *reply,
                })));
        }
    }
    Ok(())
}

fn route<D: NodeDialer>(shared: &Shared<D>, operation: OperationId, event: TicketEvent) {
    if let Some(sender) = shared.routes.lock().get(&operation) {
        let _ = sender.try_send(event);
    }
}

fn apply_fact<D: NodeDialer>(
    shared: &Arc<Shared<D>>,
    key: &NodeKey,
    session: &mut ChannelSession,
    payload: &FactPayload,
    outbound: &mpsc::Sender<wire::SchedulerFrame>,
    now: UnixMs,
) -> Result<()> {
    let mut core = shared.core.lock();
    let applied = core.view.apply(key, payload, now)?;
    match applied {
        Applied::Applied(FactEvent::Gap(_)) => {
            let silent = u64::from(shared.config.settings.node_silent_beats)
                .saturating_mul(core.view.beat_ms(key).unwrap_or(5_000));
            if core
                .view
                .gap_since(key)
                .is_some_and(|since| now.since(since) >= silent)
            {
                return ChannelEndedSnafu {
                    node: key.to_string(),
                }
                .fail();
            }
            let first = core.view.gap_since(key) == Some(now);
            drop(core);
            if first {
                let _ = outbound.try_send(session.resync());
            }
        }
        Applied::Applied(FactEvent::State(changes)) => {
            if let Some(state) = core.view.state(key) {
                shared.claims.settle_takes(key, state.state_seq());
            }
            // A report that fails the scheduler's checks detaches the node.
            let problem = core.view.inventory(key).and_then(|inventory| {
                core.view
                    .state(key)
                    .and_then(|state| state.check(&inventory.allocatable))
            });
            if let Some(problem) = problem {
                tracing::warn!(node = %key, problem, "inconsistent state report");
                return ChannelEndedSnafu {
                    node: key.to_string(),
                }
                .fail();
            }
            if changes.full {
                drop(core);
                let _ = shared
                    .results
                    .send(Turned::Event(Box::new(NodeEvent::Attached {
                        node: key.clone(),
                    })));
            }
        }
        Applied::Applied(_) | Applied::NotMember | Applied::NotAttached => {}
    }
    Ok(())
}

// ---- The engine's turns.

async fn engine_loop<D: NodeDialer>(
    shared: Arc<Shared<D>>,
    mut results: mpsc::UnboundedReceiver<Turned>,
    mut commands: mpsc::UnboundedReceiver<EngineCommand>,
) {
    let interval = Duration::from_millis(shared.config.settings.round_interval_ms);
    let mut tick = tokio::time::interval(interval);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut pending_results: Vec<Turned> = Vec::new();
    let mut pending_commands: Vec<EngineCommand> = Vec::new();
    loop {
        let mut wake = Wake::default();
        tokio::select! {
            _ = tick.tick() => wake.tick = true,
            () = shared.arrival.notified() => wake.arrival = true,
            turned = results.recv() => match turned {
                Some(turned) => pending_results.push(turned),
                None => break,
            },
            command = commands.recv() => match command {
                Some(command) => pending_commands.push(command),
                None => break,
            },
        }
        while pending_results.len() < MAX_ANSWERS_PER_TURN * 2 {
            match results.try_recv() {
                Ok(turned) => pending_results.push(turned),
                Err(_) => break,
            }
        }
        while let Ok(command) = commands.try_recv() {
            pending_commands.push(command);
        }
        let now = shared.clock.now();
        let effects = {
            let mut core = shared.core.lock();
            let due = Round::is_due(
                core.last_round,
                now,
                shared.config.settings.round_interval_ms,
                wake.arrival,
            );
            let plan = Turn::plan(
                pending_results.len(),
                pending_commands.len(),
                Wake {
                    tick: wake.tick || due,
                    arrival: wake.arrival,
                },
            );
            let core = &mut *core;
            let mut ctx = Context {
                view: &mut core.view,
                board: &shared.board,
                claims: &shared.claims,
            };
            for turned in pending_results.drain(..plan.answers) {
                match turned {
                    Turned::Result(result) => core.engine.apply_result(*result, &mut ctx, now),
                    Turned::Event(event) => core.engine.apply_event(*event, &mut ctx, now),
                }
            }
            for command in pending_commands.drain(..plan.commands.min(MAX_COMMANDS_PER_TURN)) {
                match command {
                    EngineCommand::Cancel(operation) => core.engine.cancel(operation, now),
                }
            }
            if plan.round && due {
                if let Err(error) = core.engine.round(&mut ctx, now) {
                    tracing::error!(%error, "a placement round failed");
                }
                core.last_round = now;
            }
            core.last_turn = now;
            core.engine.take_effects()
        };
        for effect in effects {
            carry_out(&shared, effect);
        }
    }
    shared.applier_running.store(false, Ordering::Release);
}

fn client_of<D: NodeDialer>(shared: &Shared<D>, node: &NodeKey) -> Option<NodeClient<D::Service>> {
    shared
        .connections
        .lock()
        .get(node)
        .map(|connection| connection.client.clone())
}

fn mailbox_of<D: NodeDialer>(shared: &Shared<D>, node: &NodeKey) -> Option<mpsc::Sender<Command>> {
    shared
        .connections
        .lock()
        .get(node)
        .map(|connection| connection.mailbox.clone())
}

fn carry_out<D: NodeDialer>(shared: &Arc<Shared<D>>, effect: Effect) {
    match effect {
        Effect::Settle { operation, outcome } => {
            if let Some(waiter) = shared.waiters.lock().remove(&operation) {
                let _ = waiter.send(outcome);
            }
        }
        Effect::TryCreate {
            operation,
            dispatch,
            node,
            request,
        } => {
            let shared = Arc::clone(shared);
            tokio::spawn(async move {
                let outcome = match client_of(&shared, &node) {
                    Some(client) => client.try_create(*request).await,
                    None => CallOutcome::Unknown(
                        ChannelEndedSnafu {
                            node: node.to_string(),
                        }
                        .build(),
                    ),
                };
                let _ = shared
                    .results
                    .send(Turned::Result(Box::new(DispatchResult::Direct {
                        operation,
                        dispatch,
                        node,
                        outcome,
                    })));
            });
        }
        Effect::Tickets {
            operation,
            dispatch,
            tickets,
            create,
            reprobe_ms,
        } => {
            let (sender, receiver) = mpsc::channel(64);
            shared.routes.lock().insert(operation, sender);
            let shared = Arc::clone(shared);
            tokio::spawn(async move {
                let outcome =
                    collect_offer(&shared, operation, &tickets, &create, reprobe_ms, receiver)
                        .await;
                shared.routes.lock().remove(&operation);
                let _ = shared
                    .results
                    .send(Turned::Result(Box::new(DispatchResult::Tickets {
                        operation,
                        dispatch,
                        outcome,
                    })));
            });
        }
        Effect::Query { node, operation } => {
            let shared = Arc::clone(shared);
            tokio::spawn(async move {
                let answer = match client_of(&shared, &node) {
                    Some(client) => client.query_operation(operation).await,
                    None => ChannelEndedSnafu {
                        node: node.to_string(),
                    }
                    .fail(),
                };
                let _ = shared
                    .results
                    .send(Turned::Event(Box::new(NodeEvent::Query {
                        node,
                        operation,
                        answer,
                    })));
            });
        }
        Effect::Cancel {
            node,
            operation,
            tenant,
        } => {
            let shared = Arc::clone(shared);
            tokio::spawn(async move {
                let answer = match client_of(&shared, &node) {
                    Some(client) => client.cancel_create(operation, tenant).await,
                    None => ChannelEndedSnafu {
                        node: node.to_string(),
                    }
                    .fail(),
                };
                let _ = shared
                    .results
                    .send(Turned::Event(Box::new(NodeEvent::Cancelled {
                        node,
                        operation,
                        answer,
                    })));
            });
        }
        Effect::Abort { operation } => route(shared, operation, TicketEvent::Abort),
        Effect::Stray {
            node,
            operation,
            sandbox,
        } => match &shared.strays {
            Some(strays) => strays.stray(&node, operation, sandbox),
            None => {
                tracing::warn!(node = %node, operation = %operation, sandbox = %sandbox, "a stray sandbox to kill");
            }
        },
    }
}

/// Sends the tickets, takes the first valid offer and redeems it; cancels the other tickets
/// and declines the other offers, one-way.
async fn collect_offer<D: NodeDialer>(
    shared: &Arc<Shared<D>>,
    operation: OperationId,
    tickets: &[WaitTicket],
    create: &wire::CreateWithOfferRequest,
    reprobe_ms: u64,
    mut events: mpsc::Receiver<TicketEvent>,
) -> TicketsOutcome {
    let mut outstanding: BTreeSet<NodeKey> = BTreeSet::new();
    let mut refusals = Vec::new();
    for ticket in tickets {
        let node = ticket.parts().node.clone();
        let sent = mailbox_of(shared, &node).is_some_and(|mailbox| {
            mailbox
                .try_send(Command::Ticket(Box::new(ticket.clone())))
                .is_ok()
        });
        if sent {
            outstanding.insert(node);
        }
    }
    let not_after = tickets
        .first()
        .map_or(UnixMs(0), |ticket| ticket.parts().not_after);
    let now = shared.clock.now();
    let wait = reprobe_ms.min(not_after.since(now));
    let deadline = tokio::time::Instant::now() + Duration::from_millis(wait);
    let outcome = loop {
        if outstanding.is_empty() {
            break TicketsOutcome::Dropped {
                refusals: std::mem::take(&mut refusals),
            };
        }
        let event = tokio::select! {
            event = events.recv() => event,
            () = tokio::time::sleep_until(deadline) => break TicketsOutcome::Reprobe {
                refusals: std::mem::take(&mut refusals),
            },
        };
        match event {
            None | Some(TicketEvent::Abort) => break TicketsOutcome::Aborted,
            Some(TicketEvent::Rejected(node, rejection)) => {
                outstanding.remove(&node);
                refusals.push((node, rejection));
            }
            Some(TicketEvent::Terminated(node)) => {
                outstanding.remove(&node);
            }
            Some(TicketEvent::Committed(node, reply)) => {
                outstanding.remove(&node);
                break TicketsOutcome::Committed {
                    node,
                    reply: *reply,
                    refusals: std::mem::take(&mut refusals),
                };
            }
            Some(TicketEvent::Offer(offer)) => {
                let valid = tickets.iter().any(|ticket| {
                    ticket.parts().node == offer.node
                        && ticket.parts().generation == offer.generation
                });
                if !valid || !outstanding.contains(&offer.node) {
                    if let Some(mailbox) = mailbox_of(shared, &offer.node) {
                        let _ = mailbox.try_send(Command::Decline(operation, offer.offer_id));
                    }
                    continue;
                }
                outstanding.remove(&offer.node);
                let mut request = create.clone();
                request.offer = Some(offer.wire.clone());
                let outcome = match client_of(shared, &offer.node) {
                    Some(client) => client.create_with_offer(request).await,
                    None => CallOutcome::Unknown(
                        ChannelEndedSnafu {
                            node: offer.node.to_string(),
                        }
                        .build(),
                    ),
                };
                break TicketsOutcome::Redeemed {
                    offer,
                    outcome,
                    refusals: std::mem::take(&mut refusals),
                };
            }
        }
    };
    // Cancel the tickets still out, one-way: a node's TTL covers a lost cancel.
    for ticket in tickets {
        let node = &ticket.parts().node;
        if outstanding.contains(node)
            && let Some(mailbox) = mailbox_of(shared, node)
        {
            let _ = mailbox.try_send(Command::CancelTicket(operation, ticket.parts().ticket_id));
        }
    }
    // Decline offers that arrive late.
    while let Ok(event) = events.try_recv() {
        if let TicketEvent::Offer(offer) = event
            && let Some(mailbox) = mailbox_of(shared, &offer.node)
        {
            let _ = mailbox.try_send(Command::Decline(operation, offer.offer_id));
        }
    }
    outcome
}

#[cfg(test)]
#[path = "worker.test.rs"]
mod tests;
