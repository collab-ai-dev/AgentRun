//! The placement worker of a scheduler replica: the supervisor that keeps a placement channel to
//! each admitted node and gives what it reports to the applier, the engine's turns, the dispatch tasks, and the step of
//! the create boundary that turns a create into a placed sandbox.
//!
//! One task owns the engine, and no lock is around it. It runs one turn at a time: it applies
//! answers and dispatch results (bounded), takes what came in at the door, then, where a tick or
//! an arrival woke it, runs one round. The view is shared with whoever applies the nodes'
//! reports: the engine locks it for one result at a time and for the first half of a round, and
//! grants without it. Each grant is a task of its own, which chooses the node, tells the engine,
//! calls the node and waits for its answer up to the call timeout, so a node that does not
//! answer holds one task and one grant, and no other create waits for it.
//!
//! Handlers read what the last round published.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_identity::{OperationId, SchedulerInstanceId};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{
    DomainId, MAX_ANSWERS_PER_TURN, NODE_MAILBOX_CAPACITY, NodeKey, PlacementSettings, Round,
    StockKey, TenantTerms, Turn, UnixMs, WaitTicket, Wake, engine_ready,
};
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use snafu::ResultExt;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_stream::wrappers::ReceiverStream;

use crate::applier::{SharedView, apply_slots};
use crate::board::{FaultBoard, Trial};
use crate::channel::{ChannelSession, Inbound};
use crate::choice::{Choice, Order};
use crate::claims::InFlightClaims;
use crate::client::{CallOutcome, Keyring, NodeClient, NodeDialer, NodeTarget, dial_error};
use crate::create::Create;
use crate::delivered::{Delivered, Delivery};
<<<<<<< mine
use crate::dials::{DIALS_AT_ONCE, Dials};
=======
use crate::dials::Dials;
>>>>>>> theirs
use crate::door::{Door, Left};
use crate::engine::{
    Context, DispatchResult, Effect, NodeEvent, PlaceRequest, PlacementEngine, Reason, Sent,
    TicketsOutcome, Unplaceable, Unsent,
};
use crate::error::{ChannelEndedSnafu, Result, SchedulingSnafu, TimeoutSnafu};
use crate::metrics::{ChannelEnd as EndReason, PLACEMENT_METRICS, Requeue, Resync, TurnPart};
use crate::nodes::{LastList, NodeList};
use crate::planner::{Children, Planner, PlannerSettings, Start, StartAnswer};
use crate::redeem::{Redeem, Redemption};
use crate::slot::{FactReader, Inbox, Read, Slot, Update};
use crate::takes::{Reservation, StockCount, TakeAnswer, TakeBoard};
use crate::view::{NodeView, Pulse};
use crate::wait::{OfferWait, WaitEvent, WaitStep};
use agentrun_fact_wire::Gap;
use agentrun_placement_wire::convert::Offer;

/// How long a caller whose time ended waits for the engine to say what its create left.
const LAST_WORD: Duration = Duration::from_secs(1);

/// How long the way to a node that left is kept: the engine gives its attempts there up in its next
/// round, and tells the node of each once.
const LEAVING_KEPT: Duration = Duration::from_secs(5);

/// The frames that may lie behind a channel's loop.
const FRAMES_AHEAD: usize = 16;

/// The tickets of this replica that may be out at one node: as many as a node with no setting of
/// its own queues for one replica. The next one would only be refused.
const TICKETS_AT_A_NODE: usize =
    agentrun_domain::TicketBounds::DEFAULT.tickets_per_scheduler as usize;

/// The events of one ticket wait that may lie unread.
const WAIT_MAILBOX: usize = 64;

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
    /// What keeps a node from being given starts that read a checkpoint.
    pub planner: PlannerSettings,
}

impl WorkerConfig {
    /// The defaults for `scheduler` in `domain`.
    pub fn new(scheduler: SchedulerInstanceId, domain: DomainId) -> Self {
        WorkerConfig {
            settings: PlacementSettings::default(),
            scheduler,
            domain,
            supervise_every: Duration::from_secs(1),
            planner: PlannerSettings::default(),
        }
    }
}

/// What gives room back at a node, and goes to it before any ticket.
#[derive(Clone, Debug)]
enum Release {
    CancelTicket(OperationId, agentrun_identity::WaitTicketId),
    Decline(OperationId, agentrun_identity::OfferId),
}

/// The way to a node's channel task. A queue that is full takes no more and ends nothing: the
/// node reads slowly, and what it was not sent is a ticket it does not hold, or a release its own
/// timers cover.
#[derive(Clone, Debug)]
struct Mailbox {
    tickets: mpsc::Sender<Box<WaitTicket>>,
    releases: mpsc::Sender<Release>,
}

/// What a channel task sends next, each kind in its order: a resync, then the releases, then the
/// tickets. A frame is made as it leaves, so one that is not sent uses no sequence number.
struct Outgoing {
    tickets: mpsc::Receiver<Box<WaitTicket>>,
    releases: mpsc::Receiver<Release>,
    resync: bool,
    release: Option<Release>,
    ticket: Option<Box<WaitTicket>>,
}

impl Outgoing {
    fn is_empty(&self) -> bool {
        !self.resync && self.release.is_none() && self.ticket.is_none()
    }

    /// Sends the next frame as soon as `outbound` has room for one, or hears what is to be sent;
    /// `false` once the channel is over. A future dropped half way loses nothing.
    async fn turn(
        &mut self,
        outbound: &mpsc::Sender<wire::SchedulerFrame>,
        session: &mut ChannelSession,
    ) -> Result<bool> {
        tokio::select! {
            permit = outbound.reserve(), if !self.is_empty() => {
                let Ok(permit) = permit else { return Ok(false) };
                if let Some(frame) = self.next(session)? {
                    permit.send(frame);
                }
                Ok(true)
            }
            heard = self.hear() => Ok(heard),
        }
    }

    /// Hears what is to be sent next; `false` once nobody can send any more.
    async fn hear(&mut self) -> bool {
        tokio::select! {
            release = self.releases.recv(), if self.release.is_none() => {
                self.release = release;
                self.release.is_some()
            }
            ticket = self.tickets.recv(), if self.ticket.is_none() => {
                self.ticket = ticket;
                self.ticket.is_some()
            }
            // Both are heard already.
            else => std::future::pending().await,
        }
    }

    /// The next frame, if any is owed.
    fn next(&mut self, session: &mut ChannelSession) -> Result<Option<wire::SchedulerFrame>> {
        if std::mem::take(&mut self.resync) {
            return Ok(Some(session.resync()));
        }
        if let Some(release) = self.release.take() {
            return Ok(Some(match release {
                Release::CancelTicket(operation, ticket) => {
                    session.cancel_ticket(operation, ticket)
                }
                Release::Decline(operation, offer) => session.decline_offer(operation, offer),
            }));
        }
        let Some(ticket) = self.ticket.take() else {
            return Ok(None);
        };
        session.enqueue_ticket(&ticket).map(Some)
    }
}

/// What a ticket dispatch hears.
#[derive(Debug)]
enum TicketEvent {
    /// Something a channel brought.
    Heard(WaitEvent),
    /// The caller left.
    Abort,
}

/// Who waits on tickets: the wait of each operation, and the operations that wait at each node.
#[derive(Debug, Default)]
struct Routes {
    waits: AHashMap<OperationId, Route>,
    at_node: AHashMap<NodeKey, AHashSet<OperationId>>,
}

#[derive(Debug)]
struct Route {
    dispatch: u64,
    nodes: Vec<NodeKey>,
    sender: mpsc::Sender<TicketEvent>,
}

impl Routes {
    /// Opens the wait of `operation`. Answers the nodes of it where so many tickets of this replica
    /// are out that the next one would only be refused: none is sent there.
    fn open(&mut self, operation: OperationId, mut route: Route) -> Vec<NodeKey> {
        self.close(operation, None);
        let mut full = Vec::new();
        route.nodes.retain(|node| {
            let at = self.at_node.entry(node.clone()).or_default();
            let has_place = at.len() < TICKETS_AT_A_NODE;
            if has_place {
                at.insert(operation);
            } else {
                full.push(node.clone());
            }
            has_place
        });
        self.waits.insert(operation, route);
        full
    }

    /// Closes the wait of `operation`, where it is that of `dispatch` or none is named.
    fn close(&mut self, operation: OperationId, dispatch: Option<u64>) {
        if dispatch.is_some_and(|dispatch| {
            self.waits
                .get(&operation)
                .is_none_or(|route| route.dispatch != dispatch)
        }) {
            return;
        }
        let Some(route) = self.waits.remove(&operation) else {
            return;
        };
        for node in route.nodes {
            self.leave(operation, &node);
        }
    }

    /// The wait of `operation`, where it is that of `dispatch`, has no ticket at a node `waits`
    /// does not name: its place there is another's.
    fn keep_at(&mut self, operation: OperationId, dispatch: u64, waits: &[&NodeKey]) {
        let Some(route) = self.waits.get_mut(&operation) else {
            return;
        };
        if route.dispatch != dispatch {
            return;
        }
        let (kept, left) = std::mem::take(&mut route.nodes)
            .into_iter()
            .partition(|node| waits.contains(&node));
        route.nodes = kept;
        let left: Vec<NodeKey> = left;
        for node in left {
            self.leave(operation, &node);
        }
    }

    fn leave(&mut self, operation: OperationId, node: &NodeKey) {
        if let Some(waiting) = self.at_node.get_mut(node) {
            waiting.remove(&operation);
            if waiting.is_empty() {
                self.at_node.remove(node);
            }
        }
    }

    /// Hands `event` to the wait of `operation`; answers it back where nobody waits. A wait whose
    /// queue is full lost an event, and with it perhaps its end: it hears what is queued and no
    /// more, and its nodes are asked anew.
    fn send(&mut self, operation: OperationId, event: TicketEvent) -> Option<TicketEvent> {
        let Some(route) = self.waits.get(&operation) else {
            return Some(event);
        };
        match route.sender.try_send(event) {
            Ok(()) => None,
            Err(mpsc::error::TrySendError::Closed(event)) => Some(event),
            Err(mpsc::error::TrySendError::Full(event)) => {
                PLACEMENT_METRICS.wait_events_lost_total.inc();
                self.close(operation, None);
                Some(event)
            }
        }
    }

    /// Tells every wait at `node` that its channel ended.
    fn channel_ended(&mut self, node: &NodeKey) {
        let waiting: Vec<OperationId> = self
            .at_node
            .get(node)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        for operation in waiting {
            let _ = self.send(
                operation,
                TicketEvent::Heard(WaitEvent::ChannelEnded { node: node.clone() }),
            );
        }
    }
}

/// What waits for the engine.
#[derive(Debug)]
enum Turned {
    Result(Box<DispatchResult>),
    Event(Box<NodeEvent>),
}

/// The way to a node whose channel is closed.
struct Leaving<S> {
    client: NodeClient<S>,
    since: tokio::time::Instant,
}

struct Connection<S> {
    /// Where the node was dialled: another address is dialled anew.
    address: String,
    client: NodeClient<S>,
    mailbox: Mailbox,
    pulse: Pulse,
    task: JoinHandle<()>,
}

/// What handlers read: the state of the last round, and whether the engine turns.
struct Published {
    nodes: LastList,
    live: AtomicUsize,
    last_turn: AtomicU64,
}

impl Published {
    fn node(&self, key: &NodeKey) -> Option<Arc<agentrun_scheduling::NodeSnapshot>> {
        self.nodes.get().get(key).cloned()
    }
}

/// Goes with a task no replica places without, and tells of its end, however it ends: the replica
/// stops being ready, and its process ends. No such task is started again in place: the engine's
/// charges ended with it, and one that ended by a defect ends so again.
struct Essential<D: NodeDialer> {
    shared: Arc<Shared<D>>,
    task: &'static str,
}

impl<D: NodeDialer> Drop for Essential<D> {
    fn drop(&mut self) {
        self.shared.ended.send_if_modified(|ended| {
            let first = ended.is_none();
            ended.get_or_insert(self.task);
            first
        });
        if std::thread::panicking() {
            tracing::error!(
                task = self.task,
                "a placement task ended by a panic; the replica must be replaced"
            );
        }
    }
}

/// The engine's own: nobody waits any more for what it would have answered.
struct Closes<D: NodeDialer>(Essential<D>);

impl<D: NodeDialer> Drop for Closes<D> {
    fn drop(&mut self) {
        let shared = &self.0.shared;
        shared.door.close();
        shared.published.last_turn.store(0, Ordering::Release);
        shared.published.live.store(0, Ordering::Release);
    }
}

struct Shared<D: NodeDialer> {
    config: WorkerConfig,
    view: SharedView,
    door: Door,
    published: Published,
    board: FaultBoard,
    claims: InFlightClaims,
    /// Held while a start chooses its nodes and takes its room: two that chose at once would
    /// each count the room without the other.
    plans: Mutex<()>,
    takes: TakeBoard,
    dialer: D,
    keyring: Arc<dyn Keyring>,
    membership: Arc<dyn Membership>,
    clock: Arc<dyn Clock>,
    strays: Option<Arc<dyn Strays>>,
    connections: Mutex<BTreeMap<NodeKey, Connection<D::Service>>>,
<<<<<<< mine
    /// The way to each node whose channel the supervisor closed, and since when: the engine learns
    /// afterwards that the node left, and the last cancels it orders still have to go there.
    leaving: Mutex<BTreeMap<NodeKey, Leaving<D::Service>>>,
    dials: Mutex<Dials>,
    /// One for each dial that may be open.
    may_dial: tokio::sync::Semaphore,
    /// The first essential task that ended.
    ended: watch::Sender<Option<&'static str>>,
=======
    dials: Arc<Dials>,
>>>>>>> theirs
    routes: Mutex<Routes>,
    results: mpsc::UnboundedSender<Turned>,
    inbox: Inbox,
    epoch: AtomicU64,
}

impl<D: NodeDialer> Shared<D> {
    fn new(
        config: WorkerConfig,
        parts: WorkerParts<D>,
    ) -> (
        Arc<Self>,
        mpsc::UnboundedReceiver<Turned>,
        mpsc::UnboundedReceiver<Arc<Slot>>,
    ) {
        let view = NodeView::new(config.domain.clone(), config.settings.node_silent_beats);
        let (results, heard) = mpsc::unbounded_channel();
        let (inbox, waiting) = Inbox::new();
        let now = parts.clock.now();
        let shared = Arc::new(Shared {
            view: SharedView::new(view),
            door: Door::new(),
            published: Published {
                nodes: LastList::default(),
                live: AtomicUsize::new(0),
                last_turn: AtomicU64::new(now.0),
            },
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            plans: Mutex::new(()),
            takes: TakeBoard::new(),
            dialer: parts.dialer,
            keyring: parts.keyring,
            membership: parts.membership,
            clock: parts.clock,
            strays: parts.strays,
            connections: Mutex::new(BTreeMap::new()),
<<<<<<< mine
            leaving: Mutex::new(BTreeMap::new()),
            dials: Mutex::new(Dials::default()),
            may_dial: tokio::sync::Semaphore::new(DIALS_AT_ONCE),
            ended: watch::Sender::new(None),
=======
            dials: Dials::new(config.supervise_every),
>>>>>>> theirs
            routes: Mutex::new(Routes::default()),
            results,
            inbox,
            epoch: AtomicU64::new(0),
            config,
        });
        (shared, heard, waiting)
    }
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
        let (shared, results, waiting) = Shared::new(config, parts);
        // The guard goes in with the task: one that ends before its first turn closes the door
        // too.
        let essential = |task| Essential {
            shared: Arc::clone(&shared),
            task,
        };
        let closes = Closes(essential("placement engine"));
        let engine_task = tokio::spawn(engine_loop(closes, engine, results));
        let supervisor = tokio::spawn(supervise(essential("placement supervisor")));
        let applier = tokio::spawn(apply_facts(essential("fact applier"), waiting));
        Ok(PlacementWorker {
            shared,
            tasks: vec![engine_task, supervisor, applier],
        })
    }

    /// Installs a tenant's terms, for the next create on.
    pub fn set_terms(&self, tenant: agentrun_identity::TenantId, terms: TenantTerms) -> Result<()> {
        let terms = terms.validate().context(SchedulingSnafu)?;
        self.shared.door.set_terms(tenant, terms);
        Ok(())
    }

    /// The terms of a tenant: those installed, else the default.
    pub fn terms(&self, tenant: agentrun_identity::TenantId) -> TenantTerms {
        self.shared.door.terms(tenant)
    }

    /// The first task to end of those no replica places without: its engine, the supervisor of its
    /// channels, and the applier of its nodes' reports. The process ends then: its peers place for
    /// the cell better than a replica that no longer sees it.
    pub fn task_ended(&self) -> impl Future<Output = &'static str> + Send + use<D> {
        let mut ended = self.shared.ended.subscribe();
        async move {
            match ended.wait_for(Option::is_some).await {
                Ok(task) => task.unwrap_or_default(),
                // The worker is gone, and every task with it.
                Err(_) => "placement worker",
            }
        }
    }

    /// Whether the worker is ready: its tasks run, its engine turned lately, and one admitted node
    /// was live in its last round.
    pub fn is_ready(&self) -> bool {
        let published = &self.shared.published;
        published.live.load(Ordering::Acquire) > 0
            && engine_ready(
                UnixMs(published.last_turn.load(Ordering::Acquire)),
                self.shared.clock.now(),
                self.shared.config.settings.round_interval_ms,
                self.shared.ended.borrow().is_none(),
            )
    }

    /// Reserves one sandbox of `key` for the take of `operation` at the best node that holds one
    /// and is not among `asked`; its answer is told with [`PlacementWorker::take_answered`].
    pub fn reserve_stock(
        &self,
        key: &StockKey,
        operation: OperationId,
        asked: &[NodeKey],
    ) -> Option<Reservation> {
        let shared = &self.shared;
        let now = shared.clock.now();
        shared
            .takes
            .reserve(&shared.board, key, &operation, asked, now)
    }

    /// What the node of `reservation` answered the take it was made for.
    pub fn take_answered(&self, reservation: Reservation, answer: TakeAnswer) {
        let shared = &self.shared;
        shared
            .takes
            .answered(&shared.board, reservation, answer, shared.clock.now());
    }

    /// The idle stock of `key` the live, undrained nodes last reported.
    pub fn stock_count(&self, key: &StockKey) -> StockCount {
        self.shared.takes.count(key, self.shared.clock.now())
    }

    /// The live, undrained nodes that report any stock of `key`.
    pub fn stock_nodes(&self, key: &StockKey) -> Vec<NodeKey> {
        self.shared.takes.nodes(key, self.shared.clock.now())
    }

    /// Runs `plan` with what a start is planned by.
    fn planner<T>(&self, plan: impl FnOnce(&Planner<'_>) -> T) -> T {
        let shared = &self.shared;
        let nodes = self.node_facts();
        plan(&Planner {
            nodes: &nodes,
            board: &shared.board,
            claims: &shared.claims,
            settings: &shared.config.planner,
            domain: &shared.config.domain,
            now: shared.clock.now(),
        })
    }

    /// The nodes `start` is tried on, best first, of those `among` admits. Its room at the first
    /// is taken until the node's report shows it or [`PlacementWorker::start_answered`] says what
    /// became of it.
    pub fn plan_start(&self, start: &Start, among: &dyn Fn(&NodeKey) -> bool) -> Vec<NodeKey> {
        let _planning = self.shared.plans.lock();
        self.planner(|planner| {
            let targets = planner.targets(start, among);
            if let Some(first) = targets.first() {
                planner.claim(start, first, 1);
            }
            targets
        })
    }

    /// The nodes each child of a fork is tried on, best first, of those `among` admits; none for
    /// a child that fits nowhere. The children take their room as a planned start does.
    pub fn plan_children(
        &self,
        start: &Start,
        children: Children,
        among: &dyn Fn(&NodeKey) -> bool,
    ) -> Vec<Vec<NodeKey>> {
        let _planning = self.shared.plans.lock();
        self.planner(|planner| {
            let laid = planner.children(start, children, among);
            let mut at: BTreeMap<&NodeKey, u32> = BTreeMap::new();
            for first in laid.iter().filter_map(|nodes| nodes.first()) {
                *at.entry(first).or_default() += 1;
            }
            for (node, copies) in at {
                planner.claim(start, node, copies);
            }
            laid
        })
    }

    /// `start` is sent to `node`: its room there is taken.
    pub fn start_sent(&self, start: &Start, node: &NodeKey) {
        self.planner(|planner| planner.claim(start, node, 1));
    }

    /// What became of `start` at `node`.
    pub fn start_answered(&self, start: &Start, node: &NodeKey, answer: StartAnswer) {
        self.planner(|planner| planner.answered(start, node, answer));
    }

    /// Whether the operator's drain of `node` held in the last round, as its live stream stated
    /// it; none where the worker holds no live stream of it.
    pub fn operator_drain(&self, node: &NodeKey) -> Option<bool> {
        self.shared
            .published
            .node(node)
            .filter(|node| node.live)
            .map(|node| node.operator_drain)
    }

    /// The facts of each opened node of the view in the last round: its liveness, free room,
    /// origins and holdings. In the order of the nodes' keys.
    pub fn node_facts(&self) -> NodeList {
        self.shared.published.nodes.get()
    }

    /// The nodes the worker holds a channel to.
    pub fn connected(&self) -> Vec<NodeKey> {
        self.shared.connections.lock().keys().cloned().collect()
    }

<<<<<<< mine
    /// Reads the membership now and dials what is missing, without waiting for the next tick.
    pub fn supervise_now(&self) {
        supervise_once(&self.shared);
=======
    /// Reads the membership now and dials what is due, without waiting for the next tick.
    pub async fn supervise_now(&self) {
        supervise_once(&self.shared).await;
>>>>>>> theirs
    }

    /// The create boundary's placement step: queues the create, and answers the placed sandbox
    /// or why it was not placed. A caller that stops waiting cancels the operation.
    ///
    /// A placed sandbox is the caller's once it accepts it: one it drops is killed at its node.
    pub async fn place(&self, request: PlaceRequest) -> Delivery {
        let operation = request.operation;
        let (waiter, guard) = self.submit(request)?;
        let outcome = waiter.await;
        guard.answered();
        outcome.unwrap_or_else(|_| self.unsaid(operation))
    }

    /// [`PlacementWorker::place`] for at most `wait`. Past it the answer says what the create may
    /// have left: with an attempt whose end is not known it is ambiguous, and names the attempt.
    pub async fn place_within(&self, request: PlaceRequest, wait: Duration) -> Delivery {
        let operation = request.operation;
        let deadline = tokio::time::Instant::now() + wait;
        let (mut waiter, guard) = self.submit(request)?;
        if let Ok(outcome) = tokio::time::timeout_at(deadline, &mut waiter).await {
            guard.answered();
            return outcome.unwrap_or_else(|_| self.unsaid(operation));
        }
        guard.expire();
        match tokio::time::timeout(LAST_WORD, waiter).await {
            Ok(outcome) => outcome.unwrap_or_else(|_| self.unsaid(operation)),
            Err(_) => self.unsaid(operation),
        }
    }

    /// Waits until what became of every attempt of an answered or abandoned `operation` is
    /// known: from then on, it has no sandbox but one that was handed to its caller or is a stray
    /// to kill. `false` where the engine ended first, so nobody will know.
    pub async fn ended(&self, operation: OperationId) -> bool {
        match self.shared.door.end_of(operation) {
            Some(end) => end.await.is_ok(),
            None => !self.shared.door.is_closed(),
        }
    }

    /// The answer to a caller whose engine did not say how its create ended: a sandbox may exist,
    /// and the attempts that left name it.
    fn unsaid(&self, operation: OperationId) -> Delivery {
        let mut why = Unplaceable::stopped(self.shared.door.sent(operation));
        why.reason = Reason::Unplaced(agentrun_scheduling::Unplaced::OutcomeAmbiguous);
        Err(why)
    }

    fn submit(
        &self,
        request: PlaceRequest,
    ) -> std::result::Result<(oneshot::Receiver<Delivery>, Leaves<D>), Unplaceable> {
        let operation = request.operation;
        // Checked and digested here, on the caller's task, before any lock.
        let waiter = Create::new(request, self.shared.clock.now())
            .and_then(|create| self.shared.door.submit(create))
            .map_err(Unplaceable::before_any_attempt)?;
        Ok((
            waiter,
            Leaves {
                operation,
                shared: Arc::clone(&self.shared),
                armed: true,
            },
        ))
    }
}

/// Tells the door when a caller stops waiting, however it stops.
struct Leaves<D: NodeDialer> {
    operation: OperationId,
    shared: Arc<Shared<D>>,
    armed: bool,
}

impl<D: NodeDialer> Leaves<D> {
    /// The caller's time ended: the engine ends the operation and answers what it left.
    fn expire(mut self) {
        self.armed = false;
        self.shared.door.leave(self.operation, Left::Expired);
    }

    /// The caller has its answer.
    fn answered(mut self) {
        self.armed = false;
    }
}

impl<D: NodeDialer> Drop for Leaves<D> {
    fn drop(&mut self) {
        if self.armed {
            self.shared.door.leave(self.operation, Left::Cancelled);
        }
    }
}

// ---- The supervisor.

async fn supervise<D: NodeDialer>(essential: Essential<D>) {
    let shared = &essential.shared;
    // The first pass is at once: a replica that starts has no node.
    let mut tick = tokio::time::interval(shared.config.supervise_every);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tick.tick().await;
        supervise_once(shared);
    }
}

fn supervise_once<D: NodeDialer>(shared: &Arc<Shared<D>>) {
    let targets = shared.membership.admitted();
    let keys: BTreeSet<NodeKey> = targets.iter().map(|target| target.key.clone()).collect();
    let gone = shared.view.with(|view| view.set_membership(keys));
    // Detach a node that left, changed its incarnation, or is reached elsewhere now.
    let mut stale: BTreeSet<NodeKey> = gone.into_iter().collect();
    {
        let addresses: BTreeMap<&NodeKey, &str> = targets
            .iter()
            .map(|target| (&target.key, target.address.as_str()))
            .collect();
        for (key, connection) in &*shared.connections.lock() {
            if addresses.get(key) != Some(&connection.address.as_str()) {
                stale.insert(key.clone());
            }
        }
    }
    shared
        .leaving
        .lock()
        .retain(|_, leaving| leaving.since.elapsed() < LEAVING_KEPT);
    for key in &stale {
        close(shared, key);
    }
<<<<<<< mine
    let missing = {
        let connections = shared.connections.lock();
        let mut missing = targets;
        missing.retain(|target| !connections.contains_key(&target.key));
        missing
    };
    let due = shared
        .dials
        .lock()
        .take(missing, tokio::time::Instant::now());
    for target in due {
        tokio::spawn(dial(Arc::clone(shared), target));
    }
}

/// Opens the channel to `target` when its turn comes.
async fn dial<D: NodeDialer>(shared: Arc<Shared<D>>, target: NodeTarget) {
    let dialing = Dialing {
        shared: &shared,
        target: &target,
        ended: None,
    };
    let Ok(_permit) = shared.may_dial.acquire().await else {
        return;
    };
    // It may have left while it waited for its turn.
    let member = shared
        .view
        .with(|view| view.membership().contains(&target.key));
    if !member {
        dialing.ends(Ok(()));
        return;
    }
    let opened = connect(&shared, target.clone()).await;
    dialing.ends(opened);
}

/// A dial under way. It ends with its task, however that ends: a node whose dial never ended would
/// not be dialled again.
struct Dialing<'a, D: NodeDialer> {
    shared: &'a Shared<D>,
    target: &'a NodeTarget,
    ended: Option<Result<()>>,
}

impl<D: NodeDialer> Dialing<'_, D> {
    fn ends(mut self, how: Result<()>) {
        self.ended = Some(how);
    }
}

impl<D: NodeDialer> Drop for Dialing<'_, D> {
    fn drop(&mut self) {
        let mut dials = self.shared.dials.lock();
        let error = match self.ended.take() {
            Some(Ok(())) => return dials.opened(self.target),
            Some(Err(error)) => error.to_string(),
            None => "the dial ended by a panic".to_owned(),
        };
        PLACEMENT_METRICS.dials_failed_total.inc();
        let node = &self.target.key;
        if dials.failed(self.target, error.clone(), tokio::time::Instant::now()) {
            tracing::warn!(%node, %error, "cannot open a placement channel");
        } else {
            tracing::debug!(%node, %error, "cannot open a placement channel yet");
        }
=======
    let attached = |key: &NodeKey| shared.connections.lock().contains_key(key);
    let due = shared
        .dials
        .take(targets, attached, shared.config.supervise_every);
    for (target, dialling) in due {
        let shared = Arc::clone(shared);
        tokio::spawn(async move {
            let Some(_place) = dialling.turn().await else {
                return;
            };
            let key = target.key.clone();
            match connect(&shared, target).await {
                Ok(()) => dialling.opened(),
                Err(error) => {
                    tracing::warn!(node = %key, error = ?error, "cannot open a placement channel");
                }
            }
        });
>>>>>>> theirs
    }
}

/// Ends the channel to a node that left the membership or is reached elsewhere now.
fn close<D: NodeDialer>(shared: &Shared<D>, key: &NodeKey) {
    let connection = shared.connections.lock().remove(key);
    if let Some(connection) = connection {
        connection.task.abort();
        shared.leaving.lock().insert(
            key.clone(),
            Leaving {
                client: connection.client,
                since: tokio::time::Instant::now(),
            },
        );
    }
    shared.view.with(|view| {
        view.detach(key);
        shared.takes.withdraw(key);
        forget(shared, key);
    });
    shared.routes.lock().channel_ended(key);
}

/// Lets go of what is held at a node and against it, and tells the engine. It is done under the
/// view's lock, so all of it is of the channel that ended: the node's next one opens after it, and
/// what the engine hears of a node is in the order of what the view went through.
fn forget<D: NodeDialer>(shared: &Shared<D>, key: &NodeKey) {
    shared.board.forget(&key.node_id);
    shared.claims.forget(key);
    let _ = shared
        .results
        .send(Turned::Event(Box::new(NodeEvent::Detached {
            node: key.clone(),
        })));
}

/// Gives a channel up when its task ends, however it ends: the supervisor dials the node again.
struct ChannelEnd<D: NodeDialer> {
    shared: Arc<Shared<D>>,
    slot: Arc<Slot>,
}

impl<D: NodeDialer> Drop for ChannelEnd<D> {
    fn drop(&mut self) {
        let (shared, slot) = (&self.shared, &self.slot);
        {
            let mut connections = shared.connections.lock();
            if !connections
                .get(&slot.node)
                .is_some_and(|connection| connection.pulse.is(&slot.pulse))
            {
                // The supervisor closed it, or another took its place.
                return;
            }
            // This task ends itself: dropping its handle does not abort it.
            connections.remove(&slot.node);
        }
        let current = shared.view.with(|view| {
            let current = view.ended(&slot.node, &slot.pulse);
            if current {
                shared.takes.withdraw(&slot.node);
                forget(shared, &slot.node);
            }
            current
        });
        if current {
            shared.routes.lock().channel_ended(&slot.node);
        }
    }
}

async fn connect<D: NodeDialer>(shared: &Arc<Shared<D>>, target: NodeTarget) -> Result<()> {
    // One bound for the dial and the opening: a node that takes connections and answers nothing
    // is given up like one that takes none.
    let opens_by = tokio::time::Instant::now()
        + Duration::from_millis(shared.config.settings.node_connect_timeout_ms);
    let too_long = |_| {
        TimeoutSnafu {
            what: "placement channel",
        }
        .build()
    };
    let service = tokio::time::timeout_at(opens_by, shared.dialer.dial(&target))
        .await
        .map_err(too_long)?
        .map_err(|error| dial_error(&target, error))?;
    let token = shared.keyring.control_token(&target.key);
    let timeout = Duration::from_millis(shared.config.settings.node_request_timeout_ms);
    let client = NodeClient::new(target.key.clone(), service, token.as_deref(), timeout)?;
    let epoch = shared.epoch.fetch_add(1, Ordering::AcqRel) + 1;
    let mut session = ChannelSession::new(target.key.clone(), shared.config.scheduler, epoch)?;
    // The hello takes the first sequence; the loop continues from it. The queues are before the
    // loop, which knows what goes first; few frames wait behind it.
    let (outbound, outbound_rx) = mpsc::channel(FRAMES_AHEAD);
    let _ = outbound.try_send(session.hello());
    let stream = tokio::time::timeout_at(
        opens_by,
        client.open_channel(ReceiverStream::new(outbound_rx)),
    )
    .await
    .map_err(too_long)??;
    let (tickets, tickets_rx) = mpsc::channel(NODE_MAILBOX_CAPACITY);
    let (releases, releases_rx) = mpsc::channel(NODE_MAILBOX_CAPACITY);
    let outgoing = Outgoing {
        tickets: tickets_rx,
        releases: releases_rx,
        resync: false,
        release: None,
        ticket: None,
    };
    let pulse = shared.view.with(|view| {
        let pulse = view.attach(target.key.clone(), shared.clock.now());
        shared.takes.open(target.key.clone(), pulse.clone());
        pulse
    });
    // The loop starts once its connection is registered, so its end always finds it.
    let (registered, registered_rx) = oneshot::channel();
    let end = ChannelEnd {
        shared: Arc::clone(shared),
        slot: Slot::new(target.key.clone(), pulse.clone()),
    };
    let task = tokio::spawn(channel_loop(
        end,
        session,
        stream,
        outbound,
        outgoing,
        registered_rx,
    ));
    let previous = shared.connections.lock().insert(
        target.key.clone(),
        Connection {
            address: target.address,
            client,
            mailbox: Mailbox { tickets, releases },
            pulse,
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
    end: ChannelEnd<D>,
    mut session: ChannelSession,
    mut stream: tonic::Streaming<wire::NodeFrame>,
    outbound: mpsc::Sender<wire::SchedulerFrame>,
    mut outgoing: Outgoing,
    registered: oneshot::Receiver<()>,
) {
    let (shared, slot) = (&end.shared, &end.slot);
    let mut reader = FactReader::new(slot.node.clone());
    if registered.await.is_err() {
        return;
    }
    let (why, error) = loop {
        tokio::select! {
            frame = stream.message() => match frame {
                Ok(Some(frame)) => {
                    // Before it is read: a node is not silent because this replica is busy.
                    slot.pulse.beat(shared.clock.now());
                    match inbound(shared, slot, &mut session, &mut reader, &frame) {
                        Ok(resync) => outgoing.resync |= resync,
                        Err(error) => break (EndReason::of(&error), Some(error)),
                    }
                }
                Ok(None) => break (EndReason::Closed, None),
                Err(status) => {
                    tracing::info!(node = %slot.node, %status, "placement channel ended");
                    break (EndReason::Transport, None);
                }
            },
            // A node that reads slowly holds its frames up, and its own frames are read meanwhile.
            sent = outgoing.turn(&outbound, &mut session) => match sent {
                Ok(true) => {}
                Ok(false) => break (EndReason::Closed, None),
                Err(error) => break (EndReason::of(&error), Some(error)),
            },
        }
    };
    PLACEMENT_METRICS.channels_ended_total.with(why).inc();
    if let Some(error) = error {
        tracing::warn!(node = %slot.node, ?error, "placement channel refused a frame");
    }
}

/// Takes in a frame; answers whether a full report is to be asked for.
fn inbound<D: NodeDialer>(
    shared: &Arc<Shared<D>>,
    slot: &Arc<Slot>,
    session: &mut ChannelSession,
    reader: &mut FactReader,
    frame: &wire::NodeFrame,
) -> Result<bool> {
    let (now, key) = (shared.clock.now(), &slot.node);
    let inbound = session.receive(frame)?;
    match inbound {
        Inbound::HelloAck => {}
        Inbound::Fact(payload) => match reader.read(&payload)? {
            Read::Update(update) => slot.put(update, now, &shared.inbox),
            Read::Resync(gap) => {
                let reason = match gap {
                    Gap::Base(_) => Resync::Gap,
                    Gap::Digest(_) => Resync::Digest,
                    Gap::Entry(_) => Resync::UnknownEntry,
                };
                PLACEMENT_METRICS.state_resyncs_total.with(reason).inc();
                tracing::debug!(node = %key, ?gap, "asking for a full report");
                return Ok(true);
            }
            Read::Waiting => {}
        },
        Inbound::TicketAck {
            operation, ticket, ..
        } => {
            let _ = shared
                .routes
                .lock()
                .send(operation, TicketEvent::Heard(WaitEvent::Queued { ticket }));
        }
        Inbound::TicketRejected {
            operation,
            ticket,
            rejection,
        } => {
            let _ = shared.routes.lock().send(
                operation,
                TicketEvent::Heard(WaitEvent::Rejected {
                    node: key.clone(),
                    ticket,
                    rejection,
                }),
            );
        }
        Inbound::TicketTerminated {
            operation,
            ticket,
            reason,
        } => {
            let _ = shared.routes.lock().send(
                operation,
                TicketEvent::Heard(WaitEvent::Terminated { ticket, reason }),
            );
        }
        Inbound::TicketCommitted { operation, reply } => {
            let unheard = shared.routes.lock().send(
                operation,
                TicketEvent::Heard(WaitEvent::Committed {
                    node: key.clone(),
                    reply,
                }),
            );
            if let Some(TicketEvent::Heard(WaitEvent::Committed { node, reply })) = unheard {
                let _ = shared
                    .results
                    .send(Turned::Event(Box::new(NodeEvent::Settled {
                        node,
                        reply: *reply,
                    })));
            }
        }
        Inbound::Offer(offer) => {
            let operation = offer.operation;
            let unheard = shared.routes.lock().send(
                operation,
                TicketEvent::Heard(WaitEvent::Offer { offer, at: now }),
            );
            if let Some(TicketEvent::Heard(WaitEvent::Offer { offer, .. })) = unheard {
                // Nobody waits for it: decline it, one-way.
                if let Some(mailbox) = mailbox_of(shared, key) {
                    let _ = mailbox
                        .releases
                        .try_send(Release::Decline(operation, offer.offer_id));
                }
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
    Ok(false)
}

// ---- What the nodes reported.

async fn apply_facts<D: NodeDialer>(
    essential: Essential<D>,
    inbox: mpsc::UnboundedReceiver<Arc<Slot>>,
) {
    let shared = &essential.shared;
    let now = || shared.clock.now();
    apply_slots(inbox, now, |slot, update| {
        apply_update(shared, slot, update);
    })
    .await;
}

fn apply_update<D: NodeDialer>(shared: &Shared<D>, slot: &Slot, update: Update) {
    let full = update.full;
    let stock = shared.view.with(|view| {
        if !view.put(&slot.node, &slot.pulse, update, shared.clock.now()) {
            return None;
        }
        if full {
            let _ = shared
                .results
                .send(Turned::Event(Box::new(NodeEvent::Attached {
                    node: slot.node.clone(),
                })));
        }
        view.stock_view(&slot.node)
    });
    if let Some(stock) = stock {
        shared.takes.publish(&slot.node, stock);
    }
}

// ---- The engine's turns.

async fn engine_loop<D: NodeDialer>(
    closes: Closes<D>,
    mut engine: PlacementEngine,
    results: mpsc::UnboundedReceiver<Turned>,
) {
    let shared = &closes.0.shared;
    let interval = Duration::from_millis(shared.config.settings.round_interval_ms);
    let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_round = shared.clock.now();
    let mut answers = Answers {
        results,
        taken: VecDeque::new(),
    };
    loop {
        let mut wake = Wake::default();
        tokio::select! {
            // A caller that left, then what came of the dispatches: both free room for the
            // creates that wait.
            biased;
            () = shared.door.leaving.notified() => {}
            turned = answers.results.recv() => match turned {
                Some(turned) => answers.taken.push_back(turned),
                None => break,
            },
            () = shared.door.arrival.notified() => wake.arrival = true,
            _ = tick.tick() => wake.tick = true,
        }
        answers.hear();
        PLACEMENT_METRICS
            .result_backlog_largest
            .record(i64::try_from(answers.waiting()).unwrap_or(i64::MAX));
        let before = last_round;
        turn(shared, &mut engine, &mut answers, &mut last_round, wake);
        if last_round != before {
            // The next tick is an interval after the last round, whatever that one ran for.
            tick.reset();
        }
    }
}

/// What came of the engine's dispatches.
struct Answers {
    results: mpsc::UnboundedReceiver<Turned>,
    /// Those out of the channel, oldest first.
    taken: VecDeque<Turned>,
}

impl Answers {
    /// Takes out of the channel what this turn and the next apply.
    fn hear(&mut self) {
        while self.taken.len() < MAX_ANSWERS_PER_TURN * 2 {
            match self.results.try_recv() {
                Ok(turned) => self.taken.push_back(turned),
                Err(_) => break,
            }
        }
    }

    /// How many wait for the engine, with those still in the channel: a round that heard only of
    /// the ones taken would add to a backlog it does not see.
    fn waiting(&self) -> usize {
        self.taken.len() + self.results.len()
    }
}

/// One turn of the engine.
fn turn<D: NodeDialer>(
    shared: &Arc<Shared<D>>,
    engine: &mut PlacementEngine,
    answers: &mut Answers,
    last_round: &mut UnixMs,
    wake: Wake,
) {
    let now = shared.clock.now();
    let mut part = Instant::now();
    let mut observe = |of: TurnPart| {
        let ended = Instant::now();
        PLACEMENT_METRICS
            .turn_seconds
            .with(of)
            .observe_duration(ended.duration_since(part));
        part = ended;
    };
    let due = Round::is_due(
        *last_round,
        now,
        shared.config.settings.round_interval_ms,
        wake,
    );
    let plan = Turn::plan(
        answers.waiting(),
        Wake {
            tick: wake.tick || due,
            arrival: wake.arrival,
        },
    );
    // One that came since the last look at the channel waits for the next turn.
    let heard = plan.answers.min(answers.taken.len());
    for turned in answers.taken.drain(..heard) {
        // One lock for each: a full turn of results holds up no report for longer than one of
        // them takes.
        shared.view.with(|view| {
            let mut ctx = Context {
                view,
                board: &shared.board,
                claims: &shared.claims,
                takes: &shared.takes,
            };
            match turned {
                Turned::Result(result) => engine.apply_result(*result, &mut ctx, now),
                Turned::Event(event) => engine.apply_event(*event, &mut ctx, now),
            }
        });
    }
    observe(TurnPart::Results);

    let came_in = shared.door.take();
    for (tenant, terms) in came_in.terms {
        if let Err(error) = engine.set_terms(tenant, terms) {
            tracing::error!(%tenant, %error, "a tenant's terms were not installed");
        }
    }
    for create in came_in.creates {
        engine.enter(create, now);
    }
    for (operation, how) in came_in.left {
        match how {
            Left::Cancelled => engine.cancel(operation, now),
            Left::Expired => engine.expire(operation, now),
        }
    }
    observe(TurnPart::Commands);

    if plan.round && due {
        let cell = shared.view.with(|view| {
            let mut ctx = Context {
                view,
                board: &shared.board,
                claims: &shared.claims,
                takes: &shared.takes,
            };
            let cell = engine.look(&mut ctx, now);
            publish(&shared.published, view);
            cell
        });
        if let Err(error) = engine.admit(cell, now) {
            tracing::error!(%error, "a placement round failed");
        }
        *last_round = now;
        PLACEMENT_METRICS.live_nodes_lowest.record(
            i64::try_from(shared.published.live.load(Ordering::Acquire)).unwrap_or(i64::MAX),
        );
    }
    shared.published.last_turn.store(now.0, Ordering::Release);
    observe(TurnPart::Admission);

    // The door hears first: a caller answered below may be back at once.
    shared.door.tell_loads(engine.take_loads());
    shared.door.forget(&engine.take_forgotten());
    if engine.take_wake() || !answers.taken.is_empty() {
        shared.door.arrival.notify_one();
    }
    for effect in engine.take_effects() {
        carry_out(shared, effect);
    }
    observe(TurnPart::Other);
}

/// Publishes what a round looked at, where it is not what was published before.
fn publish(published: &Published, view: &mut NodeView) {
    published.nodes.put(&view.nodes());
    published.live.store(view.live_nodes(), Ordering::Release);
}

fn client_of<D: NodeDialer>(shared: &Shared<D>, node: &NodeKey) -> Option<NodeClient<D::Service>> {
    shared
        .connections
        .lock()
        .get(node)
        .map(|connection| connection.client.clone())
}

fn mailbox_of<D: NodeDialer>(shared: &Shared<D>, node: &NodeKey) -> Option<Mailbox> {
    shared
        .connections
        .lock()
        .get(node)
        .map(|connection| connection.mailbox.clone())
}

/// Carries out one grant: chooses, tells the engine, sends.
async fn dispatch<D: NodeDialer>(shared: Arc<Shared<D>>, order: Order) {
    let (operation, dispatch) = (order.operation(), order.dispatch);
    let mut end = Ending::new(
        &shared,
        Turned::Result(Box::new(DispatchResult::Unsent {
            operation,
            dispatch,
            why: Unsent::Requeue(Requeue::ChannelEnded),
            trials: Vec::new(),
        })),
    );
    // The order goes with the choice: the node list is not held while a node is asked.
    let choice = order.choose(
        &shared.board,
        &shared.claims,
        &shared.takes,
        shared.clock.now(),
    );
    if choice.then.is_some() && shared.door.has_left(operation) {
        let unsent = choice.withdraw(Requeue::ChannelEnded, &shared.claims);
        end.with(Turned::Result(Box::new(unsent)));
        return;
    }
    let Choice { told, then } = choice;
    match then {
        None => end.with(Turned::Result(Box::new(told))),
        Some(Effect::TryCreate {
            operation,
            dispatch,
            node,
            request,
        }) => {
            // The way to the node before the attempt: without one nothing was sent.
            let Some(client) = client_of(&shared, &node) else {
                let unsent =
                    Choice { told, then: None }.withdraw(Requeue::ChannelEnded, &shared.claims);
                end.with(Turned::Result(Box::new(unsent)));
                return;
            };
            if let DispatchResult::Sending { node, sandbox, .. } = &told {
                let (node, sandbox) = (node.clone(), *sandbox);
                shared.door.sending(operation, Sent { node, sandbox });
            }
            end.first(
                Turned::Result(Box::new(told)),
                Turned::Result(Box::new(DispatchResult::Direct {
                    operation,
                    dispatch,
                    node: node.clone(),
                    outcome: no_answer(&node),
                })),
            );
            let mut request = *request;
            let not_after = UnixMs(request.not_after_unix_ms);
            request.budget_ms = not_after.since(shared.clock.now());
            let outcome = client.try_create(request).await;
            end.with(Turned::Result(Box::new(DispatchResult::Direct {
                operation,
                dispatch,
                node,
                outcome,
            })));
        }
        Some(Effect::Tickets {
            operation,
            dispatch,
            tickets,
            trials,
            redeem,
            reprobe_ms,
        }) => {
            let (sender, receiver) = mpsc::channel(WAIT_MAILBOX);
            // The wait is open before the engine knows of it, so the engine's word to end it
            // finds it.
            let full = shared.routes.lock().open(
                operation,
                Route {
                    dispatch,
                    nodes: tickets
                        .iter()
                        .map(|ticket| ticket.parts().node.clone())
                        .collect(),
                    sender,
                },
            );
            end.first(
                Turned::Result(Box::new(told)),
                Turned::Result(Box::new(DispatchResult::Tickets {
                    operation,
                    dispatch,
                    outcome: TicketsOutcome::Aborted,
                })),
            );
            TicketDispatch {
                end,
                shared,
                operation,
                dispatch,
                tickets,
                trials,
                full,
                redeem,
                reprobe_ms,
            }
            .run(receiver)
            .await;
        }
        Some(effect) => {
            tracing::error!(
                ?effect,
                "a choice sends a create or tickets, and nothing else"
            );
        }
    }
}

fn carry_out<D: NodeDialer>(shared: &Arc<Shared<D>>, effect: Effect) {
    match effect {
        Effect::Settle {
            operation,
            outcome,
            ended,
        } => {
            let outcome = outcome.map(|placed| Delivered::new(placed, shared.strays.clone()));
            shared.door.settle(operation, outcome, ended);
        }
        Effect::Ended { operation } => shared.door.ended(operation),
        Effect::Dispatch(order) => {
            tokio::spawn(dispatch(Arc::clone(shared), *order));
        }
        Effect::TryCreate { .. } | Effect::Tickets { .. } => {
            tracing::error!(?effect, "only a dispatch sends");
        }
        Effect::Query { node, operation } => {
            let mut end = Ending::new(
                shared,
                Turned::Event(Box::new(NodeEvent::Query {
                    node: node.clone(),
                    operation,
                    answer: channel_ended(&node),
                })),
            );
            let shared = Arc::clone(shared);
            tokio::spawn(async move {
                let answer = match client_of(&shared, &node) {
                    Some(client) => client.query_operation(operation).await,
                    None => channel_ended(&node),
                };
                end.with(Turned::Event(Box::new(NodeEvent::Query {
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
                let client = client_of(&shared, &node).or_else(|| {
                    let leaving = shared.leaving.lock();
                    leaving.get(&node).map(|leaving| leaving.client.clone())
                });
                let answer = match client {
                    Some(client) => client.cancel_create(operation, tenant).await,
                    None => channel_ended(&node),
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
        Effect::Abort { operation } => {
            let _ = shared.routes.lock().send(operation, TicketEvent::Abort);
        }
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

fn channel_ended<T>(node: &NodeKey) -> Result<T> {
    ChannelEndedSnafu {
        node: node.to_string(),
    }
    .fail()
}

fn no_answer(node: &NodeKey) -> CallOutcome {
    CallOutcome::Unknown(
        ChannelEndedSnafu {
            node: node.to_string(),
        }
        .build(),
    )
}

/// What the engine hears when a task ends. However the task ends, it hears something: a task that
/// panicked leaves the outcome it started with, which is that nothing is known, so the operation
/// keeps its charge and its node is asked.
struct Ending {
    results: mpsc::UnboundedSender<Turned>,
    turned: Option<Turned>,
}

impl Ending {
    fn new<D: NodeDialer>(shared: &Shared<D>, unless_told: Turned) -> Self {
        Ending {
            results: shared.results.clone(),
            turned: Some(unless_told),
        }
    }

    /// What the engine hears instead, now.
    fn with(&mut self, turned: Turned) {
        self.turned = None;
        let _ = self.results.send(turned);
    }

    /// What the engine hears now, and what it hears if the task then ends without another word.
    fn first(&mut self, now: Turned, unless_told: Turned) {
        let _ = self.results.send(now);
        self.turned = Some(unless_told);
    }

    /// What the engine hears if the task ends without another word.
    fn unless_told(&mut self, turned: Turned) {
        self.turned = Some(turned);
    }
}

impl Drop for Ending {
    fn drop(&mut self) {
        if let Some(turned) = self.turned.take() {
            let _ = self.results.send(turned);
        }
    }
}

/// One dispatch on wait tickets.
struct TicketDispatch<D: NodeDialer> {
    end: Ending,
    shared: Arc<Shared<D>>,
    operation: OperationId,
    dispatch: u64,
    tickets: Vec<WaitTicket>,
    /// The trials among them.
    trials: Vec<Trial>,
    /// The nodes no ticket is sent to: too many are out there.
    full: Vec<NodeKey>,
    redeem: Arc<Redeem>,
    reprobe_ms: u64,
}

impl<D: NodeDialer> TicketDispatch<D> {
    fn result(&self, outcome: TicketsOutcome) -> Turned {
        Turned::Result(Box::new(DispatchResult::Tickets {
            operation: self.operation,
            dispatch: self.dispatch,
            outcome,
        }))
    }

    /// Sends the tickets, takes the first valid offer and redeems it; then cancels the tickets
    /// left and declines the other offers, one-way.
    async fn run(mut self, mut events: mpsc::Receiver<TicketEvent>) {
        let mut wait = OfferWait::new(&self.tickets, &self.trials);
        let outcome = self.wait(&mut wait, &mut events).await;
        self.shared
            .routes
            .lock()
            .close(self.operation, Some(self.dispatch));
        // The caller is answered first; the losers are released after it.
        let result = self.result(outcome);
        self.end.with(result);
        for (node, ticket) in wait.close() {
            if let Some(mailbox) = mailbox_of(&self.shared, &node) {
                let _ = mailbox
                    .releases
                    .try_send(Release::CancelTicket(self.operation, ticket));
            }
        }
        // What came while an offer was redeemed.
        while let Ok(event) = events.try_recv() {
            match event {
                TicketEvent::Heard(WaitEvent::Offer { offer, .. }) => self.decline(&offer),
                TicketEvent::Heard(WaitEvent::Committed { node, reply }) => {
                    let _ = self
                        .shared
                        .results
                        .send(Turned::Event(Box::new(NodeEvent::Settled {
                            node,
                            reply: *reply,
                        })));
                }
                _ => {}
            }
        }
    }

    fn decline(&self, offer: &Offer) {
        if let Some(mailbox) = mailbox_of(&self.shared, &offer.node) {
            let _ = mailbox
                .releases
                .try_send(Release::Decline(self.operation, offer.offer_id));
        }
    }

    async fn wait(
        &mut self,
        wait: &mut OfferWait,
        events: &mut mpsc::Receiver<TicketEvent>,
    ) -> TicketsOutcome {
        for ticket in &self.tickets {
            let node = &ticket.parts().node;
            let sent = !self.full.contains(node)
                && mailbox_of(&self.shared, node).is_some_and(|mailbox| {
                    mailbox.tickets.try_send(Box::new(ticket.clone())).is_ok()
                });
            if !sent {
                wait.unsent(node);
            }
        }
        self.keep_places(wait);
        if wait.waits_at().next().is_none() {
            return TicketsOutcome::Dropped {
                refusals: Vec::new(),
            };
        }
        let not_after = self.redeem.not_after();
        let left = not_after.since(self.shared.clock.now());
        let deadline =
            tokio::time::Instant::now() + Duration::from_millis(self.reprobe_ms.min(left));
        loop {
            let event = tokio::select! {
                // An offer that is here wins over the timer.
                biased;
                event = events.recv() => event,
                () = tokio::time::sleep_until(deadline) => return wait.reprobe(),
            };
            let event = match event {
                Some(TicketEvent::Heard(event)) => event,
                Some(TicketEvent::Abort) => return TicketsOutcome::Aborted,
                // An event was lost to a full queue.
                None => return wait.reprobe(),
            };
            let now = self.shared.clock.now();
            if let Some(trial) = wait.trial_ended(&event)
                && self.shared.board.end_trial(&trial, now)
            {
                // A create that waits for the trial's end goes on at once.
                self.shared.door.arrival.notify_one();
            }
            let ends_a_ticket = matches!(
                event,
                WaitEvent::Rejected { .. } | WaitEvent::Terminated { .. }
            );
            match wait.on(event, now) {
                WaitStep::Wait if ends_a_ticket => self.keep_places(wait),
                WaitStep::Wait => {}
                WaitStep::Decline { offer, end } => {
                    self.decline(&offer);
                    if let Some(outcome) = end {
                        return *outcome;
                    }
                }
                WaitStep::End(outcome) => return *outcome,
                WaitStep::Redeem(offer) => {
                    let outcome = self.redeem(&offer, not_after).await;
                    return wait.redeemed(offer, outcome);
                }
            }
        }
    }

    /// Gives up the places of the tickets that ended.
    fn keep_places(&self, wait: &OfferWait) {
        let waits: Vec<&NodeKey> = wait.waits_at().collect();
        self.shared
            .routes
            .lock()
            .keep_at(self.operation, self.dispatch, &waits);
    }

    async fn redeem(&mut self, offer: &Offer, not_after: UnixMs) -> CallOutcome {
        let Some(client) = client_of(&self.shared, &offer.node) else {
            return CallOutcome::NotSent;
        };
        // The engine knows of the attempt before the call leaves, and so does the door.
        self.shared.door.sending(
            self.operation,
            Sent {
                node: offer.node.clone(),
                sandbox: offer.warm_sandbox,
            },
        );
        let _ = self
            .shared
            .results
            .send(Turned::Result(Box::new(DispatchResult::Redeeming {
                operation: self.operation,
                dispatch: self.dispatch,
                node: offer.node.clone(),
                warm_sandbox: offer.warm_sandbox,
            })));
        let unless_told = self.result(TicketsOutcome::Redeemed {
            offer: Box::new(offer.clone()),
            outcome: no_answer(&offer.node),
            refusals: Vec::new(),
        });
        self.end.unless_told(unless_told);
        let left_ms = not_after.since(self.shared.clock.now());
        match self.redeem.of(offer, left_ms) {
            Some(Redemption::Create(request)) => client.create_with_offer(*request).await,
            Some(Redemption::Take(request)) => client.take_warm(*request).await,
            None => CallOutcome::NotSent,
        }
    }
}

#[cfg(test)]
#[path = "worker.test.rs"]
mod tests;
