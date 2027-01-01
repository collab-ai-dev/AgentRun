//! A mock node: the production placement actor, capacity ledger, state publisher and report
//! encoder over an execution that takes a drawn time and touches nothing.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_fact_wire::convert::{resource_vector, wire_resource_vector};
use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::{FACT_PLANE, FactPayload, compress};
use agentrun_identity::{NodeTag, OfferId, OperationId, SandboxId, SchedulerInstanceId, TenantId};
use agentrun_launch::{
    AdmitConditions, CapacityLedger, Charge, LedgerView, OfferKind, PressureLevel, Refusal,
    RefusalCode,
};
use agentrun_node::{HostStanding, RoomStanding, RowTally, TicketRequest};
use agentrun_node_api::{FeedState, FeedStream, PlacementBounds, StateFeed};
use agentrun_placement_actor::{
    ActorEvent, ActorSettings, OfferClaim, PlacementActor, PlacementRoom, Refused, TicketEnd,
};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_placement_wire::placement::v1::node_placement_server::NodePlacement;
use agentrun_scheduling::NodeKey;
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use prost::Message;
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, mpsc, watch};
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status, Streaming};

use crate::clock::{CellClock, now_std};
use crate::draw::{Span, key, number, one_of, uuid};

/// The least time between two states a node publishes, as in production.
const APART: Duration = Duration::from_millis(5);

/// The actor's tick while it holds tickets.
const TICK: Duration = Duration::from_millis(100);

/// Frames that pass a waiting report, as in production.
const FRAMES_PER_REPORT: u32 = 64;

/// A part of the harness broken on purpose: the check it must fail is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Broken {
    /// A sandbox's end gives no room back.
    NeverReleases,
    /// A sandbox's end gives another's room back too.
    ReleasesTwice,
    /// The node admits past its room.
    Oversells,
    /// A create delivered again is charged again.
    ChargesTwice,
    /// One caller in a hundred is never answered.
    LosesAnswers,
    /// The load waits for each answer before it sends the next create.
    ClosedLoop,
    /// A node reports its first state and no other.
    FreezesReports,
    /// A node does not hear that a full report was asked for.
    IgnoresResync,
}

/// A while in which one replica hears no report; everything else of the channel is well.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Quiet {
    pub(crate) replica: u64,
    pub(crate) from: u64,
    pub(crate) until: u64,
}

/// What a node does with creates, the same for every node of a run.
#[derive(Clone, Debug)]
pub(crate) struct Profile {
    pub(crate) seed: u64,
    /// From a create's arrival at the node to its judgement.
    pub(crate) handling: Span,
    /// From a start to its sandbox ready.
    pub(crate) startup: Span,
    /// From ready to the end.
    pub(crate) lifetime: Span,
    /// Sandboxes that end before their time, per mille.
    pub(crate) early_per_mille: u64,
    /// Before a changed state is encoded for a replica.
    pub(crate) report_delay: Span,
    pub(crate) beat: Duration,
    /// Starts that run at once, and creates that wait for one.
    pub(crate) starts: usize,
    pub(crate) waiting: usize,
    /// The first nodes refuse creates as faulty from here on, for so long, in ms of load.
    pub(crate) faulty: u64,
    pub(crate) fault_at: u64,
    pub(crate) fault_for: u64,
    /// Once in the load, each channel sends a report that builds on a state never sent.
    pub(crate) broken_delta_at: Option<u64>,
    pub(crate) quiet: Option<Quiet>,
    pub(crate) broken: Option<Broken>,
}

/// What all nodes count together.
#[derive(Debug, Default)]
pub(crate) struct Tally {
    pub(crate) admitted: AtomicU64,
    pub(crate) released: AtomicU64,
    pub(crate) reports: AtomicU64,
    pub(crate) report_bytes: AtomicU64,
    pub(crate) resyncs: AtomicU64,
    pub(crate) broken_deltas: AtomicU64,
    pub(crate) direct_creates: AtomicU64,
    pub(crate) offered_creates: AtomicU64,
    pub(crate) tickets: AtomicU64,
    pub(crate) offers: AtomicU64,
    pub(crate) settled: AtomicU64,
    /// Admissions in each second of the load.
    pub(crate) by_second: Vec<AtomicU64>,
    /// How many nodes admitted each create of the load, by its index, and the last of them.
    pub(crate) admissions: Vec<(AtomicU8, AtomicU32)>,
    pub(crate) violations: Mutex<Vec<String>>,
}

impl Tally {
    pub(crate) fn new(creates: usize, seconds: usize) -> Self {
        Tally {
            by_second: (0..seconds).map(|_| AtomicU64::new(0)).collect(),
            admissions: (0..creates)
                .map(|_| (AtomicU8::new(0), AtomicU32::new(0)))
                .collect(),
            ..Tally::default()
        }
    }

    fn violated(&self, what: String) {
        let mut violations = self.violations.lock();
        if violations.len() < 32 {
            violations.push(what);
        }
    }

    /// Creates more than one node admitted.
    pub(crate) fn admitted_twice(&self) -> u64 {
        self.admissions
            .iter()
            .filter(|(nodes, _)| nodes.load(Ordering::Relaxed) > 1)
            .count() as u64
    }
}

/// The operation of create `index` of a run of `seed`.
pub(crate) fn operation(seed: u64, index: u64) -> OperationId {
    OperationId::from_uuid(uuid(seed, index + 1))
}

fn index_of(operation: &OperationId) -> Option<usize> {
    let index = number(operation.uuid());
    usize::try_from(index.checked_sub(1)?).ok()
}

/// Something that ends by time at a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Due {
    Ready(OperationId),
    Released(OperationId),
}

/// What a node's batch is told to do at an instant.
pub(crate) type Later = mpsc::UnboundedSender<(tokio::time::Instant, usize, Due)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Creating,
    Ready,
    Failed(wire::NodeErrorCode),
}

#[derive(Clone, Debug)]
struct Record {
    charge: Charge,
    scheduler: Arc<str>,
    sandbox: SandboxId,
    revision: u64,
    not_after_ms: u64,
    stage: Stage,
}

struct Book {
    ledger: CapacityLedger,
    revision: u64,
    running: usize,
    records: AHashMap<OperationId, Record>,
    cancelled: AHashSet<OperationId>,
    /// When each start place that is taken frees, in ms since the run's origin.
    starts: BinaryHeap<Reverse<u64>>,
    changes: u64,
}

/// The room of a mock node: the production ledger, and who holds it.
pub(crate) struct Room {
    ceiling: Charge,
    book: Mutex<Book>,
    moves: watch::Sender<u64>,
    /// The host's pressure as a number, and its memory in use in MiB.
    pressure: AtomicU64,
    used_mib: AtomicU64,
    memory_mib: u64,
    tally: Arc<Tally>,
}

impl Room {
    /// The room moved so that a create refused before could succeed: the next standing is another
    /// revision's.
    fn changed(&self, book: &mut Book) -> u64 {
        book.revision += 1;
        self.moved(book);
        book.revision
    }

    /// The room moved, and it still adds up.
    fn moved(&self, book: &mut Book) {
        book.changes += 1;
        let view = book.ledger.view();
        let used = view.used().unwrap_or(Charge::ZERO);
        if view.used().is_none() || !used.fits_within(&self.ceiling) {
            self.tally
                .violated(format!("a node sold {used:?} of {:?}", self.ceiling));
        }
        if book.changes.is_multiple_of(64) {
            self.check_tenants(book);
        }
        self.moves.send_modify(|moves| *moves += 1);
    }

    /// What the tenants hold is what the node holds.
    fn check_tenants(&self, book: &Book) {
        let sum = book
            .ledger
            .tenants()
            .try_fold(Charge::ZERO, |sum, (_, held)| sum.checked_add(held));
        if sum != book.ledger.view().held() {
            self.tally
                .violated(format!("tenants hold {sum:?} of another sum"));
        }
    }

    pub(crate) fn check(&self) {
        self.check_tenants(&self.book.lock());
    }

    pub(crate) fn view(&self) -> LedgerView {
        self.book.lock().ledger.view()
    }

    /// What the node sells.
    pub(crate) fn sells(&self) -> Charge {
        self.ceiling
    }

    /// The sandboxes that hold room: starting and running.
    pub(crate) fn live(&self) -> u64 {
        let holds = |record: &&Record| matches!(record.stage, Stage::Creating | Stage::Ready);
        self.book.lock().records.values().filter(holds).count() as u64
    }

    fn standing(&self) -> RoomStanding {
        let book = self.book.lock();
        RoomStanding {
            revision: book.revision,
            view: book.ledger.view(),
            tenants: book
                .ledger
                .tenants()
                .map(|(tenant, held)| (*tenant, *held))
                .collect(),
            rows: RowTally {
                running: book.running,
                ..RowTally::default()
            },
        }
    }

    fn level(&self) -> PressureLevel {
        match self.pressure.load(Ordering::Relaxed) {
            0 => PressureLevel::Normal,
            1 => PressureLevel::Elevated,
            2 => PressureLevel::High,
            _ => PressureLevel::Critical,
        }
    }

    /// Sets what the host's load is, in ppm of what it has.
    pub(crate) fn load(&self, ppm: u64) {
        let level = match ppm {
            1_000_000.. => 3,
            950_000.. => 2,
            850_000.. => 1,
            _ => 0,
        };
        let used = self.memory_mib * ppm.min(1_000_000) / 1_000_000;
        let moved = self.pressure.swap(level, Ordering::Relaxed) != level;
        if self.used_mib.swap(used, Ordering::Relaxed) != used || moved {
            self.changed(&mut self.book.lock());
        }
    }
}

/// The room, as the production actor decides by it.
#[derive(Clone)]
pub(crate) struct ActorRoom(Arc<Room>);

impl PlacementRoom for ActorRoom {
    type Charge = Charge;
    type Refusal = Refusal;
    /// The revision the create is accounted in.
    type Accepted = u64;
    type Stock = ();

    fn refuse(&self, why: Refused) -> Refusal {
        match why.retry_after_ms() {
            Some(after) => Refusal::busy(why.detail(), after),
            None => Refusal::new(why.code().into(), why.detail()),
        }
    }

    fn capacity_revision(&self) -> u64 {
        self.0.book.lock().revision
    }

    fn moved(&self) {
        self.0.moves.send_modify(|moves| *moves += 1);
    }

    fn drains(&self) -> bool {
        false
    }

    fn fits_empty(&self, charge: &Charge) -> Result<(), Refusal> {
        if charge.fits_within(&self.0.ceiling) {
            return Ok(());
        }
        Err(Refusal::new(
            RefusalCode::StaticInfeasible,
            "larger than the node",
        ))
    }

    fn free(&self) -> Charge {
        self.0.view().free()
    }

    fn rest(free: &Charge, charge: &Charge) -> Option<Charge> {
        charge
            .fits_within(free)
            .then(|| free.saturating_sub(charge))
    }

    fn adds_up(&self) -> Result<(), String> {
        let view = self.0.view();
        if view.held_and_offered_fit() {
            return Ok(());
        }
        Err(format!("{view:?}"))
    }

    fn pressure(&self) -> Result<PressureLevel, Refusal> {
        match self.0.level() {
            PressureLevel::Critical => Err(Refusal::capacity("the host is under pressure")),
            level => Ok(level),
        }
    }

    fn check_offer(&self, _: PressureLevel, _: u64, _: u64) -> Result<(), Refusal> {
        Ok(())
    }

    fn start_reservation(&self, _: u64) -> u64 {
        0
    }

    fn reserve_offer(&self, operation: OperationId, room: Charge) -> Result<(), Refusal> {
        let mut book = self.0.book.lock();
        book.ledger
            .reserve_offer(operation, room, OfferKind::Ready, AdmitConditions::OPEN)?;
        self.0.moved(&mut book);
        Ok(())
    }

    fn release_offer(&self, operation: &OperationId) {
        let mut book = self.0.book.lock();
        if book.ledger.release_offer(operation).is_some() {
            self.0.changed(&mut book);
        }
    }

    fn accept_offer(
        &self,
        operation: OperationId,
        tenant: TenantId,
        _: u64,
    ) -> Result<u64, Refusal> {
        let mut book = self.0.book.lock();
        book.ledger.accept_offer(operation, tenant)?;
        Ok(self.0.changed(&mut book))
    }

    fn hold_stock(&self, _: TenantId, _: &str, _: OperationId) -> Option<SandboxId> {
        None
    }

    fn release_stock(&self, _: &OperationId) {}

    fn held_stock(&self, _: OperationId) {}
}

/// A scheduler's channel at a node.
#[derive(Clone, Debug)]
struct Attached {
    epoch: u64,
    frames: mpsc::Sender<wire::node_frame::Payload>,
    full: Arc<AtomicBool>,
    woken: Arc<Notify>,
}

/// A mock node.
pub(crate) struct Node {
    pub(crate) index: usize,
    pub(crate) key: NodeKey,
    pub(crate) room: Arc<Room>,
    pub(crate) admissions: AtomicU64,
    tag: NodeTag,
    actor: PlacementActor<ActorRoom>,
    feed: Mutex<StateFeed>,
    states: watch::Sender<Option<FeedState>>,
    inventory: facts::NodeInventory,
    channels: Mutex<AHashMap<String, Attached>>,
    later: Later,
    profile: Arc<Profile>,
    clock: Arc<CellClock>,
    tally: Arc<Tally>,
}

/// What a node is made of.
pub(crate) struct NodeParts {
    pub(crate) index: usize,
    pub(crate) key: NodeKey,
    pub(crate) sells: Charge,
    pub(crate) memory_mib: u64,
    pub(crate) capabilities: Vec<String>,
    pub(crate) later: Later,
    pub(crate) profile: Arc<Profile>,
    pub(crate) clock: Arc<CellClock>,
    pub(crate) tally: Arc<Tally>,
}

/// The node's service, as the scheduler's client calls it.
#[derive(Clone)]
pub(crate) struct MockNode(pub(crate) Arc<Node>);

/// A create as a node judges it.
struct Asked {
    operation: OperationId,
    tenant: TenantId,
    charge: Charge,
    scheduler: Arc<str>,
    not_after_ms: u64,
}

impl Node {
    pub(crate) fn new(parts: NodeParts) -> crate::error::Result<Arc<Self>> {
        use snafu::ResultExt;
        let part = |what| crate::error::PartSnafu { what };
        let feed = StateFeed::new(1)
            .map_err(agentrun_error::BoxError::new)
            .context(part("building a node's catalog"))?;
        let sells = parts
            .sells
            .to_resource_vector()
            .map_err(agentrun_error::BoxError::new)
            .context(part("naming what a node sells"))?;
        let Some(tag) = NodeTag::from_value(parts.index as u64) else {
            return crate::error::refuse("the nodes", "more than there are node tags");
        };
        let inventory = facts::NodeInventory {
            version: Some(FACT_PLANE),
            node_id: parts.key.node_id.to_string(),
            instance_uid: parts.key.incarnation.to_string(),
            node_tag: tag.to_string(),
            inventory_revision: 1,
            catalog: Some(feed.catalog().clone()),
            allocatable: Some(wire_resource_vector(&sells)),
            capabilities: parts.capabilities,
            beat_interval_secs: u32::try_from(parts.profile.beat.as_secs()).unwrap_or(u32::MAX),
            cpu: Some(facts::NodeCpu {
                current_template: "t2".to_owned(),
                qualified_templates: Vec::new(),
            }),
            ..facts::NodeInventory::default()
        };
        // A node that oversells: its ledger has more room than it states.
        let ceiling = if parts.profile.broken == Some(Broken::Oversells) {
            parts.sells.checked_add(&parts.sells).unwrap_or(parts.sells)
        } else {
            parts.sells
        };
        let room = Arc::new(Room {
            ceiling: parts.sells,
            book: Mutex::new(Book {
                ledger: CapacityLedger::new(ceiling),
                revision: 1,
                running: 0,
                records: AHashMap::new(),
                cancelled: AHashSet::new(),
                starts: BinaryHeap::new(),
                changes: 0,
            }),
            moves: watch::Sender::new(0),
            pressure: AtomicU64::new(0),
            used_mib: AtomicU64::new(0),
            memory_mib: parts.memory_mib,
            tally: Arc::clone(&parts.tally),
        });
        let node = Arc::new(Node {
            index: parts.index,
            key: parts.key,
            admissions: AtomicU64::new(0),
            tag,
            // The production limits, never copies of them: a node with others is another system.
            actor: PlacementActor::new(ActorRoom(Arc::clone(&room)), ActorSettings::default()),
            room,
            feed: Mutex::new(feed),
            states: watch::Sender::new(None),
            inventory,
            channels: Mutex::new(AHashMap::new()),
            later: parts.later,
            profile: parts.profile,
            clock: parts.clock,
            tally: parts.tally,
        });
        node.publish(true);
        Ok(node)
    }

    fn draw(&self, what: u64, operation: &OperationId) -> u64 {
        key(&[
            self.profile.seed,
            what,
            self.index as u64,
            number(operation.uuid()),
        ])
    }

    /// Builds the node's state now and publishes it where it moved, or at a beat.
    fn publish(&self, beat: bool) {
        let mut feed = self.feed.lock();
        let host = HostStanding {
            pressure: self.room.level(),
            memory: Some((
                self.room.memory_mib,
                self.room.used_mib.load(Ordering::Relaxed),
            )),
            ..HostStanding::default()
        };
        match feed.publish(self.actor.queue(), &host, &self.room.standing(), beat) {
            Ok(Some(state)) => {
                self.states.send_replace(Some(state));
            }
            Ok(None) => {}
            Err(error) => self
                .tally
                .violated(format!("a state does not encode: {error}")),
        }
    }

    /// Publishes the node's states and runs its actor, until the run ends.
    pub(crate) async fn run(self: Arc<Self>) {
        let publisher = Arc::clone(&self);
        let publishing = async move {
            let mut moves = publisher.room.moves.subscribe();
            let every = publisher.profile.beat;
            // The beats of the nodes are spread over the interval.
            let offset = key(&[publisher.profile.seed, 0x4245, publisher.index as u64])
                % u64::try_from(every.as_millis()).unwrap_or(1).max(1);
            let first = tokio::time::Instant::now() + Duration::from_millis(offset);
            let mut beat = tokio::time::interval_at(first, every);
            beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                let beats = tokio::select! {
                    _ = beat.tick() => true,
                    moved = moves.changed() => {
                        if moved.is_err() {
                            return;
                        }
                        false
                    }
                };
                if publisher.profile.broken == Some(Broken::FreezesReports) {
                    continue;
                }
                publisher.publish(beats);
                tokio::time::sleep(APART).await;
            }
        };
        let acting = async {
            let mut moves = self.room.moves.subscribe();
            loop {
                let ticks = self.actor.held().0 > 0;
                tokio::select! {
                    moved = moves.changed() => {
                        if moved.is_err() {
                            return;
                        }
                    }
                    () = tokio::time::sleep(TICK), if ticks => {}
                }
                if self.actor.held().0 > 0 {
                    self.route(self.actor.run(now_std()));
                }
            }
        };
        tokio::join!(publishing, acting);
    }

    fn push(&self, scheduler: &str, payload: wire::node_frame::Payload) {
        let mut channels = self.channels.lock();
        let Some(attached) = channels.get(scheduler) else {
            return;
        };
        // A scheduler that reads too slowly loses its channel, as in production.
        if attached.frames.try_send(payload).is_err() {
            channels.remove(scheduler);
        }
    }

    fn route(&self, events: Vec<ActorEvent>) {
        for event in events {
            let (scheduler, payload) = match event {
                ActorEvent::Queued {
                    scheduler,
                    operation,
                    ticket_id,
                    queue_revision,
                    arrival_ms,
                    effective_deadline_ms,
                } => (
                    scheduler,
                    wire::node_frame::Payload::TicketAck(wire::TicketAck {
                        operation_id: operation.to_string(),
                        ticket_id,
                        queue_revision,
                        arrival_unix_ms: arrival_ms,
                        effective_deadline_unix_ms: effective_deadline_ms,
                    }),
                ),
                ActorEvent::Ended {
                    scheduler,
                    operation,
                    ticket_id,
                    reason,
                } => (
                    scheduler,
                    wire::node_frame::Payload::TicketTerminated(wire::TicketTerminated {
                        operation_id: operation.to_string(),
                        ticket_id,
                        reason: match reason {
                            TicketEnd::Cancelled => wire::TicketTerminalReason::Cancelled,
                            TicketEnd::Expired => wire::TicketTerminalReason::TicketExpired,
                            TicketEnd::Superseded => {
                                wire::TicketTerminalReason::GenerationSuperseded
                            }
                            TicketEnd::Draining => wire::TicketTerminalReason::NodeDraining,
                        } as i32,
                    }),
                ),
                ActorEvent::Offered { scheduler, offer } => {
                    self.tally.offers.fetch_add(1, Ordering::Relaxed);
                    (
                        scheduler,
                        wire::node_frame::Payload::ReadyOffer(wire::ReadyOffer {
                            offer_id: offer.offer_id.to_string(),
                            offer_fence: offer.fence,
                            operation_id: offer.operation.to_string(),
                            node_id: self.key.node_id.to_string(),
                            instance_uid: self.key.incarnation.to_string(),
                            resource_digest: offer.class.to_vec(),
                            generation: offer.generation,
                            remaining_ttl_ms: u64::try_from(offer.remaining_ttl.as_millis())
                                .unwrap_or(u64::MAX),
                            warm_sandbox_id: String::new(),
                        }),
                    )
                }
            };
            self.push(&scheduler, payload);
        }
    }

    fn reply_of(&self, operation: &OperationId, record: &Record) -> wire::CreateReply {
        let accepted = wire::CreateAccepted {
            node_operation_id: String::new(),
            capacity_revision: record.revision,
            served_from: wire::ServedFrom::Template as i32,
            sandbox_id: record.sandbox.to_string(),
            record: br#"{"state":"running"}"#.to_vec(),
        };
        wire::CreateReply {
            operation_id: operation.to_string(),
            outcome: Some(match record.stage {
                Stage::Creating => wire::create_reply::Outcome::Creating(accepted),
                Stage::Ready => wire::create_reply::Outcome::Ready(accepted),
                Stage::Failed(code) => wire::create_reply::Outcome::Failed(wire::CreateFailed {
                    class: match code {
                        wire::NodeErrorCode::Cancelled => wire::FailureClass::Refused,
                        _ => wire::FailureClass::GuestFault,
                    } as i32,
                    code: code as i32,
                    phase: wire::RejectionPhase::DirectCreate as i32,
                    ..wire::CreateFailed::default()
                }),
            }),
        }
    }

    fn refused(
        operation: &str,
        code: wire::RejectionCode,
        phase: wire::RejectionPhase,
        retry_after_ms: u64,
    ) -> wire::Rejection {
        wire::Rejection {
            operation_id: operation.to_owned(),
            code: code as i32,
            phase: phase as i32,
            retry_after_ms,
            ..wire::Rejection::default()
        }
    }

    fn rejects(
        operation: &OperationId,
        code: wire::RejectionCode,
        phase: wire::RejectionPhase,
    ) -> wire::CreateReply {
        wire::CreateReply {
            operation_id: operation.to_string(),
            outcome: Some(wire::create_reply::Outcome::Rejected(Self::refused(
                &operation.to_string(),
                code,
                phase,
                100,
            ))),
        }
    }

    /// Whether a place is left for one more start, and when it would run. Production answers a
    /// create past its workers and their queue as busy.
    fn start_at(&self, book: &mut Book) -> Option<u64> {
        let now = self.clock.ms();
        while book.starts.peek().is_some_and(|Reverse(free)| *free <= now) {
            book.starts.pop();
        }
        if book.starts.len() < self.profile.starts {
            return Some(now);
        }
        if book.starts.len() >= self.profile.starts + self.profile.waiting {
            return None;
        }
        // The starts before it end one by one: it runs when as many have as it needs places.
        let mut ends: Vec<u64> = book.starts.iter().map(|Reverse(free)| *free).collect();
        ends.sort_unstable();
        ends.get(ends.len() - self.profile.starts).copied()
    }

    /// Judges a create and holds its room: with `offered`, room an offer held for it.
    fn create(&self, asked: &Asked, offered: Option<Result<u64, Refusal>>) -> wire::CreateReply {
        use wire::RejectionCode as Code;
        let phase = if offered.is_some() {
            wire::RejectionPhase::CreateWithOffer
        } else {
            wire::RejectionPhase::DirectCreate
        };
        let operation = &asked.operation;
        let mut book = self.room.book.lock();
        if let Some(record) = book.records.get(operation) {
            let reply = self.reply_of(operation, record);
            if self.profile.broken == Some(Broken::ChargesTwice) {
                let twice = OperationId::new_create();
                let _ =
                    book.ledger
                        .accept(twice, asked.tenant, asked.charge, AdmitConditions::OPEN);
                self.room.changed(&mut book);
            }
            return reply;
        }
        let give_back = |book: &mut Book| {
            if book.ledger.release_accepted(operation).is_some() {
                self.room.changed(book);
            }
        };
        if book.cancelled.contains(operation) {
            give_back(&mut book);
            return Self::rejects(operation, Code::CreateCancelled, phase);
        }
        if self.clock.unix() > asked.not_after_ms {
            give_back(&mut book);
            return Self::rejects(operation, Code::RequestDeadlineExceeded, phase);
        }
        let Some(starts_at) = self.start_at(&mut book) else {
            give_back(&mut book);
            return Self::rejects(operation, Code::NodeBusy, phase);
        };
        let revision = match offered {
            Some(Ok(revision)) => revision,
            Some(Err(_)) => return Self::rejects(operation, Code::OfferInvalidOrExpired, phase),
            None => {
                let room = book.ledger.accept(
                    *operation,
                    asked.tenant,
                    asked.charge,
                    AdmitConditions::OPEN,
                );
                if room.is_err() {
                    return Self::rejects(operation, Code::CapacityUnavailable, phase);
                }
                self.room.changed(&mut book)
            }
        };
        self.tally.admitted.fetch_add(1, Ordering::Relaxed);
        self.admissions.fetch_add(1, Ordering::Relaxed);
        if let Some((nodes, last)) =
            index_of(operation).and_then(|of| self.tally.admissions.get(of))
        {
            nodes.fetch_add(1, Ordering::Relaxed);
            last.store(
                u32::try_from(self.index).unwrap_or(u32::MAX),
                Ordering::Relaxed,
            );
        }
        let second = self.clock.load_ms().unwrap_or_default() / 1_000;
        if let Some(second) = self
            .tally
            .by_second
            .get(usize::try_from(second).unwrap_or(usize::MAX))
        {
            second.fetch_add(1, Ordering::Relaxed);
        }
        let ready_at = starts_at + self.profile.startup.draw(self.draw(0x5354, operation));
        book.starts.push(Reverse(ready_at));
        let record = Record {
            charge: asked.charge,
            scheduler: Arc::clone(&asked.scheduler),
            sandbox: SandboxId::create_attempt(
                asked.tenant,
                *operation,
                self.key.incarnation,
                self.tag,
            ),
            revision,
            not_after_ms: asked.not_after_ms,
            stage: Stage::Creating,
        };
        let reply = self.reply_of(operation, &record);
        book.records.insert(*operation, record);
        let _ = self
            .later
            .send((self.clock.at(ready_at), self.index, Due::Ready(*operation)));
        reply
    }

    /// Something of the node ended by time.
    pub(crate) fn due(&self, due: Due) {
        match due {
            Due::Ready(operation) => self.ready(&operation),
            Due::Released(operation) => self.release(&operation),
        }
    }

    fn ready(&self, operation: &OperationId) {
        let mut book = self.room.book.lock();
        let Some(record) = book
            .records
            .get(operation)
            .filter(|record| record.stage == Stage::Creating)
            .cloned()
        else {
            return;
        };
        let stage = if self.clock.unix() > record.not_after_ms {
            Stage::Failed(wire::NodeErrorCode::BudgetExhausted)
        } else {
            Stage::Ready
        };
        if stage == Stage::Ready {
            let started = book
                .ledger
                .admit_accepted(operation, record.sandbox, record.charge)
                .map(|admission| book.ledger.commit(admission));
            if !matches!(started, Ok(Ok(()))) {
                self.tally
                    .violated(format!("{operation} was accepted and did not start"));
                return;
            }
            book.running += 1;
            let mut life = self.profile.lifetime.draw(self.draw(0x4c49, operation));
            if one_of(self.draw(0x4541, operation), self.profile.early_per_mille) {
                life = crate::draw::mix(self.draw(0x4545, operation)) % life.max(1);
            }
            let _ = self.later.send((
                tokio::time::Instant::now() + Duration::from_millis(life),
                self.index,
                Due::Released(*operation),
            ));
        } else {
            book.ledger.release_accepted(operation);
            self.tally.released.fetch_add(1, Ordering::Relaxed);
        }
        self.room.changed(&mut book);
        let record = Record { stage, ..record };
        let reply = self.reply_of(operation, &record);
        let scheduler = Arc::clone(&record.scheduler);
        book.records.insert(*operation, record);
        drop(book);
        self.tally.settled.fetch_add(1, Ordering::Relaxed);
        self.push(&scheduler, wire::node_frame::Payload::CreateSettled(reply));
    }

    fn release(&self, operation: &OperationId) {
        let broken = self.profile.broken;
        if broken == Some(Broken::NeverReleases) {
            return;
        }
        let mut book = self.room.book.lock();
        let Some(record) = book.records.remove(operation) else {
            return;
        };
        let ended = book.ledger.release_row(&record.sandbox, None);
        if !matches!(ended, Ok(Some(_))) {
            self.tally
                .violated(format!("{operation} ended and held no room"));
        }
        if broken == Some(Broken::ReleasesTwice) {
            let another = book
                .records
                .values()
                .find(|record| record.stage == Stage::Ready)
                .map(|record| record.sandbox);
            if let Some(another) = another {
                let _ = book.ledger.release_row(&another, None);
            }
        }
        book.running = book.running.saturating_sub(1);
        self.tally.released.fetch_add(1, Ordering::Relaxed);
        self.room.changed(&mut book);
    }

    fn asked(
        &self,
        operation: &str,
        scheduler: &str,
        resources: Option<&facts::ResourceVector>,
        workload: &[u8],
        not_after_ms: u64,
    ) -> Result<Asked, Status> {
        let invalid = |what: &str| Status::invalid_argument(what.to_owned());
        let vector = resource_vector(resources).map_err(|_| invalid("resources"))?;
        Ok(Asked {
            operation: OperationId::parse(operation).map_err(|_| invalid("an operation"))?,
            tenant: tenant_of(workload).ok_or_else(|| invalid("a tenant"))?,
            charge: Charge::from_resource_vector(&vector).map_err(|_| invalid("resources"))?,
            scheduler: scheduler.into(),
            not_after_ms,
        })
    }

    fn enqueue(&self, scheduler: &str, ticket: &wire::WaitTicket) {
        self.tally.tickets.fetch_add(1, Ordering::Relaxed);
        let request = || -> Option<TicketRequest> {
            let vector = resource_vector(ticket.resource_request.as_ref()).ok()?;
            let charge = Charge::from_resource_vector(&vector).ok()?;
            Some(TicketRequest {
                ticket_id: ticket.ticket_id.clone(),
                operation: OperationId::parse(&ticket.operation_id).ok()?,
                scheduler: scheduler.to_owned(),
                tenant: TenantId::parse(&ticket.tenant_id).ok()?,
                charge,
                guest_mib: charge.memory_mib(),
                class: class_of(ticket.resource_request.as_ref()),
                warm_key: None,
                generation: ticket.generation,
                not_after_ms: (ticket.not_after_unix_ms != 0).then_some(ticket.not_after_unix_ms),
                arrival_ms: ticket.arrival_unix_ms,
            })
        };
        let outcome = request()
            .ok_or_else(|| Refusal::new(RefusalCode::InvalidRequest, "a ticket does not read"))
            .and_then(|request| self.actor.enqueue(request, now_std(), self.clock.unix()));
        match outcome {
            Ok(events) => self.route(events),
            Err(refusal) => self.push(
                scheduler,
                wire::node_frame::Payload::TicketRejected(wire::Rejection {
                    ticket_id: ticket.ticket_id.clone(),
                    ..Self::refused(
                        &ticket.operation_id,
                        match refusal.code() {
                            RefusalCode::NodeBusy => wire::RejectionCode::NodeBusy,
                            RefusalCode::StaticInfeasible => wire::RejectionCode::StaticInfeasible,
                            RefusalCode::RequestDeadlineExceeded => {
                                wire::RejectionCode::RequestDeadlineExceeded
                            }
                            RefusalCode::StaleGeneration => wire::RejectionCode::StaleGeneration,
                            _ => wire::RejectionCode::InvalidRequest,
                        },
                        wire::RejectionPhase::TicketAdmission,
                        1_000,
                    )
                }),
            ),
        }
    }

    /// Reads a scheduler's frames until its channel ends.
    async fn read(&self, scheduler: &str, mut inbound: Streaming<wire::SchedulerFrame>) {
        use wire::scheduler_frame::Payload;
        while let Ok(Some(frame)) = inbound.message().await {
            match frame.payload {
                Some(Payload::EnqueueTicket(ticket)) => self.enqueue(scheduler, &ticket),
                Some(Payload::CancelTicket(cancel)) => {
                    if let Ok(operation) = OperationId::parse(&cancel.operation_id) {
                        self.route(self.actor.cancel(&operation, &cancel.ticket_id));
                    }
                }
                Some(Payload::DeclineOffer(decline)) => {
                    if let (Ok(operation), Ok(offer)) = (
                        OperationId::parse(&decline.operation_id),
                        OfferId::parse(&decline.offer_id),
                    ) {
                        self.route(self.actor.decline(&operation, &offer));
                    }
                }
                Some(Payload::Resync(_)) => {
                    if self.profile.broken == Some(Broken::IgnoresResync) {
                        continue;
                    }
                    self.tally.resyncs.fetch_add(1, Ordering::Relaxed);
                    if let Some(attached) = self.channels.lock().get(scheduler) {
                        attached.full.store(true, Ordering::Release);
                        attached.woken.notify_one();
                    }
                }
                Some(Payload::Hello(_)) | None => return,
            }
        }
    }

    fn detach(&self, scheduler: &str, epoch: u64) {
        let mut channels = self.channels.lock();
        if channels
            .get(scheduler)
            .is_some_and(|attached| attached.epoch == epoch)
        {
            channels.remove(scheduler);
        }
    }
}

/// The index of the replica an ID names.
fn replica_of(scheduler: &str) -> u64 {
    SchedulerInstanceId::parse(scheduler).map_or(u64::MAX, |id| number(id.uuid()))
}

/// The bytes of a create's start: its tenant, then as many bytes as a start has.
pub(crate) fn workload_of(tenant: TenantId, bytes: usize) -> Vec<u8> {
    let mut workload = tenant.as_ascii().to_vec();
    workload.resize(bytes.max(8), b' ');
    workload
}

fn tenant_of(workload: &[u8]) -> Option<TenantId> {
    TenantId::parse(std::str::from_utf8(workload.get(..8)?).ok()?).ok()
}

/// The scheduling class of a resource request, as a node derives it: SHA-256 of its encoding.
fn class_of(resources: Option<&facts::ResourceVector>) -> [u8; 32] {
    Sha256::digest(resources.map(Message::encode_to_vec).unwrap_or_default()).into()
}

/// The writer of one channel: the opening, then frames as they come and a report whenever the
/// node's state moved.
struct Writer {
    node: Arc<Node>,
    out: mpsc::Sender<Result<wire::NodeFrame, Status>>,
    sequence: u64,
    reports: FeedStream,
    replica: u64,
}

impl Writer {
    async fn send(&mut self, payload: wire::node_frame::Payload) -> bool {
        self.sequence += 1;
        let frame = wire::NodeFrame {
            sequence: self.sequence,
            payload: Some(payload),
        };
        self.out.send(Ok(frame)).await.is_ok()
    }

    async fn fact(&mut self, fact: FactPayload) -> bool {
        let payload = match (compress(&fact), fact) {
            (Ok(Some(compressed)), _) => wire::node_frame::Payload::CompressedFact(compressed),
            (_, FactPayload::State(report)) => wire::node_frame::Payload::State(*report),
            (_, FactPayload::Inventory(inventory)) => {
                wire::node_frame::Payload::Inventory(*inventory)
            }
            _ => return true,
        };
        self.send(payload).await
    }

    async fn report(&mut self, full: bool, breaks: bool) -> bool {
        let Some(state) = self.node.states.borrow().clone() else {
            return true;
        };
        let mut report = match self.reports.report(&state, full) {
            Ok(report) => report,
            Err(_) => return false,
        };
        if breaks && report.base_seq > 0 {
            report.base_seq += 1_000_000;
            report.state_seq += 1_000_000;
        }
        let tally = &self.node.tally;
        tally.reports.fetch_add(1, Ordering::Relaxed);
        tally
            .report_bytes
            .fetch_add(report.encoded_len() as u64, Ordering::Relaxed);
        self.fact(FactPayload::state(report)).await
    }

    async fn run(
        mut self,
        hello: wire::Hello,
        attached: Attached,
        mut frames: mpsc::Receiver<wire::node_frame::Payload>,
    ) {
        let node = Arc::clone(&self.node);
        let mut states = node.states.subscribe();
        states.borrow_and_update();
        let opened = self.send(wire::node_frame::Payload::HelloAck(hello)).await
            && self
                .fact(FactPayload::inventory(node.inventory.clone()))
                .await
            && self.report(true, false).await;
        if !opened {
            return;
        }
        let mut breaks = node.profile.broken_delta_at;
        let delay = Duration::from_millis(node.profile.report_delay.draw(key(&[
            node.profile.seed,
            0x5244,
            node.index as u64,
            self.replica,
        ])));
        // When the report that waits may go, and the frames sent since it waits.
        let mut due: Option<tokio::time::Instant> = None;
        let mut ahead = 0;
        let quiet = node.profile.quiet.filter(|of| of.replica == self.replica);
        let mut was_quiet = false;
        loop {
            // Reports the replica is not to hear are left out; after them it needs a full one.
            if let Some(quiet) = quiet {
                let now = node.clock.load_ms();
                if now.is_some_and(|now| now >= quiet.from && now < quiet.until) {
                    was_quiet = true;
                    due = Some(node.clock.load_at(quiet.until).await);
                } else if std::mem::take(&mut was_quiet) {
                    attached.full.store(true, Ordering::Release);
                }
            }
            let full = attached.full.load(Ordering::Acquire) && !was_quiet;
            let now = tokio::time::Instant::now();
            let reports = full || due.is_some_and(|due| due <= now);
            if !(reports && ahead >= FRAMES_PER_REPORT)
                && let Ok(payload) = frames.try_recv()
            {
                ahead += u32::from(reports);
                if !self.send(payload).await {
                    return;
                }
                continue;
            }
            if reports {
                (due, ahead) = (None, 0);
                attached.full.store(false, Ordering::Release);
                states.borrow_and_update();
                let breaks_now = !full
                    && breaks.is_some_and(|at| node.clock.load_ms().is_some_and(|now| now >= at));
                if breaks_now {
                    breaks = None;
                    node.tally.broken_deltas.fetch_add(1, Ordering::Relaxed);
                }
                if !self.report(full, breaks_now).await {
                    return;
                }
                continue;
            }
            tokio::select! {
                payload = frames.recv() => match payload {
                    Some(payload) => if !self.send(payload).await { return },
                    None => return,
                },
                changed = states.changed(), if due.is_none() => {
                    if changed.is_err() {
                        return;
                    }
                    due = Some(tokio::time::Instant::now() + delay);
                }
                () = tokio::time::sleep_until(due.unwrap_or(now)), if due.is_some() => {}
                () = attached.woken.notified() => {}
                () = self.out.closed() => return,
            }
        }
    }
}

#[tonic::async_trait]
impl NodePlacement for MockNode {
    type PlacementChannelStream = ReceiverStream<Result<wire::NodeFrame, Status>>;

    async fn placement_channel(
        &self,
        request: Request<Streaming<wire::SchedulerFrame>>,
    ) -> Result<Response<Self::PlacementChannelStream>, Status> {
        let node = Arc::clone(&self.0);
        let mut inbound = request.into_inner();
        let hello = match inbound.message().await? {
            Some(wire::SchedulerFrame {
                payload: Some(wire::scheduler_frame::Payload::Hello(hello)),
                ..
            }) => hello,
            _ => return Err(Status::invalid_argument("the first frame is no hello")),
        };
        let scheduler = hello.scheduler_instance_id.clone();
        let (frames, waiting) = mpsc::channel(PlacementBounds::default().frames());
        let attached = Attached {
            epoch: hello.stream_epoch,
            frames,
            full: Arc::new(AtomicBool::new(false)),
            woken: Arc::new(Notify::new()),
        };
        {
            let mut channels = node.channels.lock();
            if channels
                .get(&scheduler)
                .is_some_and(|held| held.epoch > attached.epoch)
            {
                return Err(Status::failed_precondition("an older stream epoch"));
            }
            channels.insert(scheduler.clone(), attached.clone());
        }
        node.actor.subscribe(&scheduler);
        let (out, stream) = mpsc::channel(64);
        let writer = Writer {
            node: Arc::clone(&node),
            out,
            sequence: 0,
            reports: FeedStream::new(hello.sections.iter().copied()),
            replica: replica_of(&scheduler),
        };
        let epoch = attached.epoch;
        tokio::spawn(async move {
            tokio::select! {
                () = node.read(&scheduler, inbound) => {}
                () = writer.run(hello, attached, waiting) => {}
            }
            node.detach(&scheduler, epoch);
            node.actor.unsubscribe(&scheduler, now_std());
        });
        Ok(Response::new(ReceiverStream::new(stream)))
    }

    async fn try_create(
        &self,
        request: Request<wire::TryCreateRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        let node = &self.0;
        let request = request.into_inner();
        node.tally.direct_creates.fetch_add(1, Ordering::Relaxed);
        let asked = node.asked(
            &request.operation_id,
            &request.scheduler_instance_id,
            request.resource_request.as_ref(),
            &request.workload,
            request.not_after_unix_ms,
        )?;
        node.handle(&asked.operation).await;
        if node.is_faulty() {
            return Ok(Response::new(Node::rejects(
                &asked.operation,
                wire::RejectionCode::NodeFault,
                wire::RejectionPhase::DirectCreate,
            )));
        }
        Ok(Response::new(node.create(&asked, None)))
    }

    async fn create_with_offer(
        &self,
        request: Request<wire::CreateWithOfferRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        let node = &self.0;
        let request = request.into_inner();
        node.tally.offered_creates.fetch_add(1, Ordering::Relaxed);
        let offer = request
            .offer
            .ok_or_else(|| Status::invalid_argument("no offer"))?;
        let asked = node.asked(
            &offer.operation_id,
            &request.scheduler_instance_id,
            request.resource_request.as_ref(),
            &request.workload,
            request.not_after_unix_ms,
        )?;
        node.handle(&asked.operation).await;
        let claim = OfferClaim {
            offer_id: OfferId::parse(&offer.offer_id)
                .map_err(|_| Status::invalid_argument("an offer's ID"))?,
            fence: offer.offer_fence,
            operation: asked.operation,
            generation: offer.generation,
            class: class_of(request.resource_request.as_ref()),
        };
        let redeemed = node.actor.redeem(&claim, now_std());
        Ok(Response::new(node.create(&asked, Some(redeemed))))
    }

    async fn take_warm(
        &self,
        request: Request<wire::TakeWarmRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        Ok(Response::new(wire::CreateReply {
            operation_id: request.into_inner().operation_id,
            outcome: Some(wire::create_reply::Outcome::NoWarm(wire::TakeNoWarm {
                stock_held: false,
            })),
        }))
    }

    async fn query_operation(
        &self,
        request: Request<wire::QueryOperationRequest>,
    ) -> Result<Response<wire::QueryOperationReply>, Status> {
        let node = &self.0;
        let text = request.into_inner().operation_id;
        let operation =
            OperationId::parse(&text).map_err(|_| Status::invalid_argument("an operation"))?;
        let outcome = node
            .room
            .book
            .lock()
            .records
            .get(&operation)
            .map(|record| node.reply_of(&operation, record));
        Ok(Response::new(wire::QueryOperationReply {
            operation_id: text,
            outcome,
        }))
    }

    async fn cancel_create(
        &self,
        request: Request<wire::CancelCreateRequest>,
    ) -> Result<Response<wire::CancelCreateReply>, Status> {
        let node = &self.0;
        let text = request.into_inner().operation_id;
        let operation =
            OperationId::parse(&text).map_err(|_| Status::invalid_argument("an operation"))?;
        let mut book = node.room.book.lock();
        let stage = book.records.get(&operation).map(|record| record.stage);
        let outcome = match stage {
            Some(Stage::Ready) => wire::CancelOutcome::Ready,
            Some(Stage::Failed(_)) => wire::CancelOutcome::Ended,
            Some(Stage::Creating) => {
                book.cancelled.insert(operation);
                if book.ledger.release_accepted(&operation).is_some() {
                    node.tally.released.fetch_add(1, Ordering::Relaxed);
                }
                if let Some(record) = book.records.get_mut(&operation) {
                    record.stage = Stage::Failed(wire::NodeErrorCode::Cancelled);
                }
                node.room.changed(&mut book);
                wire::CancelOutcome::Ended
            }
            None => {
                // Refuses the create, should it still arrive.
                book.cancelled.insert(operation);
                wire::CancelOutcome::Ended
            }
        };
        Ok(Response::new(wire::CancelCreateReply {
            operation_id: text,
            outcome: outcome as i32,
        }))
    }
}

impl Node {
    /// What the node does before it judges a create.
    async fn handle(&self, operation: &OperationId) {
        let takes = self.profile.handling.draw(self.draw(0x4841, operation));
        if takes > 0 {
            tokio::time::sleep(Duration::from_millis(takes)).await;
        }
    }

    fn is_faulty(&self) -> bool {
        (self.index as u64) < self.profile.faulty
            && self.clock.load_ms().is_some_and(|now| {
                now >= self.profile.fault_at && now < self.profile.fault_at + self.profile.fault_for
            })
    }
}

/// Runs what ends by time at the nodes of one batch.
pub(crate) async fn run_due(
    nodes: Vec<Arc<Node>>,
    first: usize,
    mut later: mpsc::UnboundedReceiver<(tokio::time::Instant, usize, Due)>,
) {
    let mut due: BinaryHeap<Reverse<(tokio::time::Instant, usize, Due)>> = BinaryHeap::new();
    loop {
        let next = due.peek().map(|Reverse((at, ..))| *at);
        tokio::select! {
            biased;
            told = later.recv() => match told {
                Some(told) => due.push(Reverse(told)),
                None => return,
            },
            () = tokio::time::sleep_until(next.unwrap_or_else(tokio::time::Instant::now)),
                if next.is_some() =>
            {
                let now = tokio::time::Instant::now();
                while due.peek().is_some_and(|Reverse((at, ..))| *at <= now) {
                    if let Some(Reverse((_, node, due))) = due.pop()
                        && let Some(node) = nodes.get(node - first)
                    {
                        node.due(due);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "node.test.rs"]
mod tests;
