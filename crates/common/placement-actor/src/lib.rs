//! The placement actor: the one owner of the node's placement state, its wait tickets and ready
//! offers. Each call is one turn, under the actor's own lock; the transports (the placement
//! channel) call it and route the events it answers to the scheduler each names.
//!
//! - A **wait ticket** reserves nothing. Tickets queue by scheduling class (the resource
//!   digest), ordered by (arrival, operation). After every turn, and whenever the node's room
//!   moves, the actor offers idle warm stock to the earliest ticket that names its key, and
//!   promotes the earliest head that fits: the warm index holds the stock, or the ledger
//!   reserves the head's room, and a **ready offer** with a fence and a TTL of 2 s ± 200 ms goes
//!   to its scheduler. A head that does not fit blocks its class alone, and no ticket stock
//!   serves. An offer of room is made only where the host could start it: its pressure lets a
//!   start through, and its memory holds the guest beside those the other offers promised.
//! - An offer goes only to a scheduler whose channel is attached. One whose channel ended gets
//!   its offers' room released at once, and its tickets end an offer's TTL later unless it is
//!   back.
//! - An offer no create redeemed within its TTL ends with its ticket: the scheduler queues
//!   again where it still waits. Tickets end at `min(not_after, arrival + 30 s)`, and all of
//!   them when a drain rises.
//! - A **redeem** presents the live offer's ID, fence, generation and resource digest. The
//!   offer's room is then the create's and its ticket is done: nothing a scheduler sends later
//!   about the ticket reaches the create.
//! - The actor never computes a total of the room: after each turn it asks the ledger whether
//!   the room held plus the room offered fits the ceiling; a failed check stops it, and the node
//!   is a candidate for nothing.
//!
//! What the node is beside its tickets is a [`PlacementRoom`]: the engine of a node, or the
//! ledger of a simulated one. The actor reads no clock and draws nothing of its own but the IDs
//! of its offers, which a room may draw instead: the same calls over the same room answer the
//! same events, in one order.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use agentrun_identity::{OfferId, OperationId, SandboxId, TenantId};
use agentrun_scheduling::{PressureLevel, RejectionCode};
use ahash::AHashMap;
use parking_lot::Mutex;

/// What the actor decides by and moves: the node's room, its idle stock, and whether it takes
/// placements at all.
pub trait PlacementRoom: Send + Sync + 'static {
    /// The room a create is charged, and the room a node has.
    type Charge: Clone + std::fmt::Debug + Send;
    /// How the node refuses.
    type Refusal;
    /// The room a redeemed offer leaves its create.
    type Accepted: Send;
    /// The hold a redeemed offer of stock leaves its take.
    type Stock: Send;

    /// A refusal of the actor in the node's words.
    fn refuse(&self, why: Refused) -> Self::Refusal;
    /// The ID of the next offer.
    fn offer_id(&self) -> OfferId {
        OfferId::new_v7()
    }
    /// A number above every capacity revision an earlier process of the node used.
    fn capacity_revision(&self) -> u64;
    /// Tells whoever reports on the node that something moved.
    fn moved(&self);
    /// Whether the node drains.
    fn drains(&self) -> bool;
    /// Refuses a charge the node does not hold even empty.
    fn fits_empty(&self, charge: &Self::Charge) -> Result<(), Self::Refusal>;
    /// The room nobody holds and no offer promised.
    fn free(&self) -> Self::Charge;
    /// What `free` leaves beside `charge`; none where it does not hold it.
    fn rest(free: &Self::Charge, charge: &Self::Charge) -> Option<Self::Charge>;
    /// Whether the room held and the room promised fit what the node has; where they do not,
    /// what passes it. A node whose ceiling was lowered below what it holds promises nothing,
    /// and is no fault.
    fn adds_up(&self) -> Result<(), String>;
    /// The pressure a start would meet; the refusal where the host lets none through.
    fn pressure(&self) -> Result<PressureLevel, Self::Refusal>;
    /// Refuses an offer whose guest the host's memory does not hold beside `promised` bytes.
    fn check_offer(
        &self,
        pressure: PressureLevel,
        guest_mib: u64,
        promised: u64,
    ) -> Result<(), Self::Refusal>;
    /// The host memory the start of a guest of `guest_mib` reserves, in bytes.
    fn start_reservation(&self, guest_mib: u64) -> u64;
    /// Reserves `room` for the offer of `operation`.
    fn reserve_offer(
        &self,
        operation: OperationId,
        room: Self::Charge,
    ) -> Result<(), Self::Refusal>;
    /// Gives the room of `operation`'s offer back.
    fn release_offer(&self, operation: &OperationId);
    /// The room of `operation`'s offer becomes its create's.
    fn accept_offer(
        &self,
        operation: OperationId,
        tenant: TenantId,
        guest_mib: u64,
    ) -> Result<Self::Accepted, Self::Refusal>;
    /// Holds idle stock of `tenant`'s `key` for the offer of `operation`.
    fn hold_stock(&self, tenant: TenantId, key: &str, operation: OperationId) -> Option<SandboxId>;
    /// Ends the hold of `operation`'s offer of stock.
    fn release_stock(&self, operation: &OperationId);
    /// The hold the redeemed offer of `operation` leaves its take.
    fn held_stock(&self, operation: OperationId) -> Self::Stock;
}

/// Why the actor itself refuses a ticket or a redeem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Refused {
    /// A failed check stopped it.
    Stopped,
    /// The node drains.
    Draining,
    /// The ticket's last instant passed.
    DeadlinePassed,
    /// The operation has a ticket of a higher generation.
    StaleGeneration,
    /// The operation waits with another ticket of the same generation.
    OtherTicket,
    /// Every place a ticket may wait in is taken.
    Full(Places),
    /// The create names no live offer of room.
    NoLiveOffer,
    /// The create asks for other room than its offer holds.
    OtherRequest,
}

/// Whose places for waiting tickets are taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Places {
    /// The node's.
    Node,
    /// The scheduler's.
    Scheduler,
    /// The tenant's.
    Tenant,
    /// Those for scheduling classes.
    Classes,
}

impl Refused {
    /// Its code on the placement channel.
    pub const fn code(self) -> RejectionCode {
        match self {
            Refused::Stopped | Refused::Draining => RejectionCode::NodeDraining,
            Refused::DeadlinePassed => RejectionCode::RequestDeadlineExceeded,
            Refused::StaleGeneration => RejectionCode::StaleGeneration,
            Refused::OtherTicket => RejectionCode::DuplicateConflict,
            Refused::Full(_) => RejectionCode::NodeBusy,
            Refused::NoLiveOffer => RejectionCode::OfferInvalidOrExpired,
            Refused::OtherRequest => RejectionCode::InvalidRequest,
        }
    }

    /// What it says to an operator.
    pub const fn detail(self) -> &'static str {
        match self {
            Refused::Stopped => "the node's placement stopped",
            Refused::Draining => "the node drains",
            Refused::DeadlinePassed => "the ticket's not_after passed",
            Refused::StaleGeneration => "a ticket of a lower generation than the operation's",
            Refused::OtherTicket => "the operation waits with another ticket of this generation",
            Refused::Full(Places::Node) => "the node holds every ticket place",
            Refused::Full(Places::Scheduler) => "the scheduler holds every ticket place",
            Refused::Full(Places::Tenant) => "the tenant holds every ticket place",
            Refused::Full(Places::Classes) => "other scheduling classes hold every ticket place",
            Refused::NoLiveOffer => "the create names no live offer of room on this node",
            Refused::OtherRequest => "the create's resource request is not its offer's",
        }
    }

    /// When to ask again, for a refusal that ends by itself soon.
    pub const fn retry_after_ms(self) -> Option<u64> {
        match self {
            Refused::Full(_) => Some(agentrun_domain::BUSY_RETRY_AFTER_MS),
            _ => None,
        }
    }
}

/// The bounds and timers of the placement actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorSettings {
    /// Tickets held at once (`node.placement.tickets`).
    pub tickets: usize,
    /// Tickets of one scheduler (`node.placement.tickets_per_scheduler`).
    pub tickets_per_scheduler: usize,
    /// Tickets of one tenant (`node.placement.tickets_per_tenant`).
    pub tickets_per_tenant: usize,
    /// Live offers at once (`node.placement.live_offers`).
    pub live_offers: usize,
    /// Scheduling classes at once (`node.placement.scheduling_classes`).
    pub scheduling_classes: usize,
    /// Offers one turn issues: `min(node.placement_workers, 16)`.
    pub offers_per_turn: usize,
    /// The offer's TTL.
    pub offer_ttl: Duration,
    /// The offer TTL's jitter, either way.
    pub offer_jitter: Duration,
    /// A ticket's TTL from its arrival.
    pub ticket_ttl: Duration,
}

impl Default for ActorSettings {
    fn default() -> Self {
        let of = agentrun_domain::TicketBounds::DEFAULT;
        ActorSettings {
            tickets: of.tickets as usize,
            tickets_per_scheduler: of.tickets_per_scheduler as usize,
            tickets_per_tenant: of.tickets_per_tenant as usize,
            live_offers: of.live_offers as usize,
            scheduling_classes: of.scheduling_classes as usize,
            offers_per_turn: of.offers_per_turn as usize,
            offer_ttl: of.offer_ttl,
            offer_jitter: of.offer_jitter,
            ticket_ttl: of.ticket_ttl,
        }
    }
}

/// A wait ticket as the transport decoded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketRequest<C> {
    /// The ticket's ID.
    pub ticket_id: String,
    /// The operation it waits for.
    pub operation: OperationId,
    /// The scheduler instance that sent it.
    pub scheduler: String,
    /// The tenant.
    pub tenant: TenantId,
    /// The room the create will be charged.
    pub charge: C,
    /// The guest's memory, in MiB.
    pub guest_mib: u64,
    /// The scheduling class: the digest of the canonical resource request.
    pub class: [u8; 32],
    /// The warm key, for a create warm stock can serve.
    pub warm_key: Option<String>,
    /// The operation's generation.
    pub generation: u64,
    /// The last instant it may be admitted, Unix milliseconds; none for no bound.
    pub not_after_ms: Option<u64>,
    /// When the scheduler queued it, Unix milliseconds.
    pub arrival_ms: u64,
}

/// Why a ticket ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TicketEnd {
    /// The scheduler cancelled it, or declined its offer.
    Cancelled,
    /// Its TTL, or its offer's, passed; or its scheduler is gone.
    Expired,
    /// A ticket of a higher generation replaced it.
    Superseded,
    /// The node drains.
    Draining,
}

/// A ready offer as the scheduler sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferView {
    /// The offer's ID.
    pub offer_id: OfferId,
    /// Its fence.
    pub fence: u64,
    /// The operation.
    pub operation: OperationId,
    /// The ticket's generation.
    pub generation: u64,
    /// The scheduling class.
    pub class: [u8; 32],
    /// The TTL left.
    pub remaining_ttl: Duration,
    /// The warm stock the offer holds, for an offer of stock.
    pub warm_sandbox: Option<SandboxId>,
}

/// What a turn tells the schedulers, each event addressed to one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActorEvent {
    /// A ticket is queued.
    Queued {
        /// The scheduler.
        scheduler: String,
        /// The operation.
        operation: OperationId,
        /// The ticket.
        ticket_id: String,
        /// The actor's queue revision.
        queue_revision: u64,
        /// The ticket's arrival.
        arrival_ms: u64,
        /// When the ticket expires, Unix milliseconds.
        effective_deadline_ms: u64,
    },
    /// A ticket ended.
    Ended {
        /// The scheduler.
        scheduler: String,
        /// The operation.
        operation: OperationId,
        /// The ticket.
        ticket_id: String,
        /// Why.
        reason: TicketEnd,
    },
    /// A ready offer.
    Offered {
        /// The scheduler.
        scheduler: String,
        /// The offer.
        offer: OfferView,
    },
}

/// The offer a create presents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferClaim {
    /// The offer's ID.
    pub offer_id: OfferId,
    /// Its fence.
    pub fence: u64,
    /// The operation.
    pub operation: OperationId,
    /// The ticket's generation.
    pub generation: u64,
    /// The digest of the create's resource request.
    pub class: [u8; 32],
}

#[derive(Clone, Debug)]
struct Ticket<C> {
    request: TicketRequest<C>,
    expires_at: Instant,
    expires_ms: u64,
}

impl<C> Ticket<C> {
    fn place(&self) -> (u64, OperationId) {
        (self.request.arrival_ms, self.request.operation)
    }

    fn ended(self, reason: TicketEnd) -> ActorEvent {
        ActorEvent::Ended {
            scheduler: self.request.scheduler,
            operation: self.request.operation,
            ticket_id: self.request.ticket_id,
            reason,
        }
    }
}

#[derive(Clone, Debug)]
struct Offer {
    view: OfferView,
    guest_mib: u64,
    /// The host memory its start will reserve; 0 for an offer of stock.
    memory_bytes: u64,
    expires_at: Instant,
}

/// A scheduler with a channel or a ticket here.
#[derive(Clone, Copy, Debug, Default)]
struct Scheduler {
    channels: usize,
    tickets: usize,
    /// Those of its tickets with no live offer.
    waiting: usize,
    /// When its last channel ended, or its first ticket arrived with none.
    away_since: Option<Instant>,
}

#[derive(Debug)]
struct State<C> {
    tickets: AHashMap<OperationId, Ticket<C>>,
    /// Each class's queue of the tickets with no offer, by (arrival, operation).
    queues: BTreeMap<[u8; 32], BTreeSet<(u64, OperationId)>>,
    /// Those of them that name a warm key.
    keyed: BTreeSet<(u64, OperationId)>,
    offers: AHashMap<OperationId, Offer>,
    /// The host memory the live offers' starts will reserve.
    promised_bytes: u64,
    schedulers: AHashMap<String, Scheduler>,
    /// The tickets with no live offer of each tenant.
    of_tenant: AHashMap<TenantId, usize>,
    fence: u64,
    revision: u64,
    stopped: bool,
}

impl<C> State<C> {
    /// Nothing held; the fences and the queue's revisions count on from above `first`.
    fn new(first: u64) -> Self {
        State {
            tickets: AHashMap::new(),
            queues: BTreeMap::new(),
            keyed: BTreeSet::new(),
            offers: AHashMap::new(),
            promised_bytes: 0,
            schedulers: AHashMap::new(),
            of_tenant: AHashMap::new(),
            fence: first,
            revision: first,
            stopped: false,
        }
    }

    /// `ticket` waits: it has no live offer, and takes one of the places tickets may wait in.
    fn queue(&mut self, ticket: &Ticket<C>) {
        let request = &ticket.request;
        let queue = self.queues.entry(request.class).or_default();
        if !queue.insert(ticket.place()) {
            return;
        }
        if request.warm_key.is_some() {
            self.keyed.insert(ticket.place());
        }
        if let Some(scheduler) = self.schedulers.get_mut(&request.scheduler) {
            scheduler.waiting += 1;
        }
        *self.of_tenant.entry(request.tenant).or_default() += 1;
    }

    /// `ticket` waits no longer: it ended, or has its offer.
    fn unqueue(&mut self, ticket: &Ticket<C>) {
        let request = &ticket.request;
        let Some(queue) = self.queues.get_mut(&request.class) else {
            return;
        };
        if !queue.remove(&ticket.place()) {
            return;
        }
        self.keyed.remove(&ticket.place());
        if queue.is_empty() {
            self.queues.remove(&request.class);
        }
        if let Some(scheduler) = self.schedulers.get_mut(&request.scheduler) {
            scheduler.waiting = scheduler.waiting.saturating_sub(1);
        }
        if let Some(held) = self.of_tenant.get_mut(&request.tenant) {
            *held = held.saturating_sub(1);
            if *held == 0 {
                self.of_tenant.remove(&request.tenant);
            }
        }
    }

    fn insert(&mut self, ticket: Ticket<C>, now: Instant) {
        let scheduler = self
            .schedulers
            .entry(ticket.request.scheduler.clone())
            .or_default();
        scheduler.tickets += 1;
        if scheduler.channels == 0 && scheduler.away_since.is_none() {
            scheduler.away_since = Some(now);
        }
        self.queue(&ticket);
        self.tickets.insert(ticket.request.operation, ticket);
        self.revision += 1;
    }

    /// Removes a ticket with its queue place.
    fn remove(&mut self, operation: &OperationId) -> Option<Ticket<C>> {
        let ticket = self.tickets.remove(operation)?;
        self.unqueue(&ticket);
        if let Some(scheduler) = self.schedulers.get_mut(&ticket.request.scheduler) {
            scheduler.tickets = scheduler.tickets.saturating_sub(1);
            if scheduler.tickets == 0 && scheduler.channels == 0 {
                self.schedulers.remove(&ticket.request.scheduler);
            }
        }
        self.revision += 1;
        Some(ticket)
    }

    fn attached(&self, scheduler: &str) -> bool {
        self.schedulers
            .get(scheduler)
            .is_some_and(|scheduler| scheduler.channels > 0)
    }
}

/// The placement actor.
pub struct PlacementActor<R: PlacementRoom> {
    node: R,
    settings: ActorSettings,
    state: Mutex<State<R::Charge>>,
}

impl<R: PlacementRoom> std::fmt::Debug for PlacementActor<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.lock();
        f.debug_struct("PlacementActor")
            .field("tickets", &state.tickets.len())
            .field("offers", &state.offers.len())
            .field("stopped", &state.stopped)
            .finish_non_exhaustive()
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// The TTL of `operation`'s offer: the jitter comes from the operation, so the offers of one
/// turn do not lapse together.
fn offer_ttl(settings: &ActorSettings, operation: &OperationId) -> Duration {
    let jitter = millis(settings.offer_jitter);
    if jitter == 0 {
        return settings.offer_ttl;
    }
    let uuid = operation.uuid();
    let bytes = uuid.as_bytes();
    let draw = u64::from(u16::from_le_bytes([bytes[14], bytes[15]]));
    let base = millis(settings.offer_ttl).saturating_sub(jitter);
    Duration::from_millis(base + draw % (2 * jitter + 1))
}

impl<R: PlacementRoom> PlacementActor<R> {
    /// The actor of `node`.
    pub fn new(node: R, settings: ActorSettings) -> Self {
        let state = Mutex::new(State::new(node.capacity_revision()));
        PlacementActor {
            node,
            settings,
            state,
        }
    }

    /// Runs one turn, and tells the node's reporters where the tickets, the offers or the
    /// actor's standing moved.
    fn turn<T>(&self, turn: impl FnOnce(&mut State<R::Charge>) -> T) -> T {
        let mut state = self.state.lock();
        let before = (state.revision, state.stopped);
        let out = turn(&mut state);
        let moved = before != (state.revision, state.stopped);
        drop(state);
        if moved {
            self.node.moved();
        }
        out
    }

    /// A channel of `scheduler` attached: its tickets may be offered room.
    pub fn subscribe(&self, scheduler: &str) {
        {
            let mut state = self.state.lock();
            let held = state.schedulers.entry(scheduler.to_owned()).or_default();
            held.channels += 1;
            held.away_since = None;
        }
        self.node.moved();
    }

    /// A channel of `scheduler` ended. With its last one its live offers go, as no create that
    /// redeems them can arrive; its tickets wait an offer's TTL for its next channel.
    pub fn unsubscribe(&self, scheduler: &str, now: Instant) {
        self.turn(|state| {
            let Some(held) = state.schedulers.get_mut(scheduler) else {
                return;
            };
            held.channels = held.channels.saturating_sub(1);
            if held.channels > 0 {
                return;
            }
            held.away_since = Some(now);
            if held.tickets == 0 {
                state.schedulers.remove(scheduler);
                return;
            }
            let offered: Vec<Ticket<R::Charge>> = state
                .offers
                .keys()
                .filter_map(|operation| state.tickets.get(operation))
                .filter(|ticket| ticket.request.scheduler == scheduler)
                .cloned()
                .collect();
            for ticket in offered {
                self.drop_offer(state, &ticket.request.operation);
                state.queue(&ticket);
            }
        });
    }

    /// Whether the actor stopped: the node is a candidate for nothing.
    pub fn stopped(&self) -> bool {
        self.state.lock().stopped
    }

    /// The tickets and live offers held.
    pub fn held(&self) -> (usize, usize) {
        let state = self.state.lock();
        (state.tickets.len(), state.offers.len())
    }

    /// The queue revision, and the tickets and live offers held at it: it rises with each
    /// change of either.
    pub fn queue(&self) -> (u64, usize, usize) {
        let state = self.state.lock();
        (state.revision, state.tickets.len(), state.offers.len())
    }

    /// Queues a wait ticket. A refusal travels to the scheduler as `ticket_rejected`.
    pub fn enqueue(
        &self,
        request: TicketRequest<R::Charge>,
        now: Instant,
        now_ms: u64,
    ) -> Result<Vec<ActorEvent>, R::Refusal> {
        self.turn(|state| self.enqueue_in(state, request, now, now_ms))
    }

    fn enqueue_in(
        &self,
        state: &mut State<R::Charge>,
        request: TicketRequest<R::Charge>,
        now: Instant,
        now_ms: u64,
    ) -> Result<Vec<ActorEvent>, R::Refusal> {
        if state.stopped {
            return Err(self.node.refuse(Refused::Stopped));
        }
        if request
            .not_after_ms
            .is_some_and(|not_after| now_ms > not_after)
        {
            return Err(self.node.refuse(Refused::DeadlinePassed));
        }
        let held = state.tickets.get(&request.operation);
        if let Some(held) = held {
            if request.generation < held.request.generation {
                return Err(self.node.refuse(Refused::StaleGeneration));
            }
            if request.generation == held.request.generation {
                if request.ticket_id != held.request.ticket_id {
                    return Err(self.node.refuse(Refused::OtherTicket));
                }
                // Told again of its one place.
                return Ok(vec![Self::queued(held, state.revision)]);
            }
        }
        self.node.fits_empty(&request.charge)?;
        if self.node.drains() {
            return Err(self.node.refuse(Refused::Draining));
        }
        self.check_places(state, &request)?;
        let mut events = Vec::new();
        // A higher generation replaces the ticket and its live offer, once it has its place.
        let operation = request.operation;
        if let Some(old) = self.end_ticket(state, &operation) {
            events.push(old.ended(TicketEnd::Superseded));
        }
        // A ticket expires at min(not_after, now + the ticket TTL).
        let last_ms = now_ms.saturating_add(millis(self.settings.ticket_ttl));
        let expires_ms = request
            .not_after_ms
            .map_or(last_ms, |not_after| not_after.min(last_ms));
        let ticket = Ticket {
            request,
            expires_at: now + Duration::from_millis(expires_ms.saturating_sub(now_ms)),
            expires_ms,
        };
        state.insert(ticket.clone(), now);
        events.push(Self::queued(&ticket, state.revision));
        self.promote(state, now, &mut events);
        self.check(state);
        Ok(events)
    }

    fn queued(ticket: &Ticket<R::Charge>, queue_revision: u64) -> ActorEvent {
        ActorEvent::Queued {
            scheduler: ticket.request.scheduler.clone(),
            operation: ticket.request.operation,
            ticket_id: ticket.request.ticket_id.clone(),
            queue_revision,
            arrival_ms: ticket.request.arrival_ms,
            effective_deadline_ms: ticket.expires_ms,
        }
    }

    /// Refuses a ticket no place is left for, counting out the one it replaces. A ticket with a
    /// live offer waits no longer and takes no place: the bound of the live offers is its own.
    fn check_places(
        &self,
        state: &State<R::Charge>,
        request: &TicketRequest<R::Charge>,
    ) -> Result<(), R::Refusal> {
        let busy = |whose| Err(self.node.refuse(Refused::Full(whose)));
        let replaced = state
            .tickets
            .get(&request.operation)
            .filter(|_| !state.offers.contains_key(&request.operation))
            .map(|held| &held.request);
        let less = |held: usize, same: bool| held.saturating_sub(usize::from(same));
        let waiting = state.tickets.len().saturating_sub(state.offers.len());
        if less(waiting, replaced.is_some()) >= self.settings.tickets {
            return busy(Places::Node);
        }
        let of_scheduler = state
            .schedulers
            .get(&request.scheduler)
            .map_or(0, |scheduler| scheduler.waiting);
        let same = replaced.is_some_and(|held| held.scheduler == request.scheduler);
        if less(of_scheduler, same) >= self.settings.tickets_per_scheduler {
            return busy(Places::Scheduler);
        }
        let of_tenant = state.of_tenant.get(&request.tenant).copied().unwrap_or(0);
        let same = replaced.is_some_and(|held| held.tenant == request.tenant);
        if less(of_tenant, same) >= self.settings.tickets_per_tenant {
            return busy(Places::Tenant);
        }
        if !state.queues.contains_key(&request.class)
            && state.queues.len() >= self.settings.scheduling_classes
        {
            return busy(Places::Classes);
        }
        Ok(())
    }

    /// Ends a ticket the scheduler cancelled, and its live offer.
    pub fn cancel(&self, operation: &OperationId, ticket_id: &str) -> Vec<ActorEvent> {
        self.turn(|state| {
            let named = state
                .tickets
                .get(operation)
                .is_some_and(|ticket| ticket.request.ticket_id == ticket_id);
            if !named {
                return Vec::new();
            }
            self.end_cancelled(state, operation)
        })
    }

    /// Ends the live offer whose ID is `offer_id`, and its ticket: the operation went elsewhere.
    /// A decline of an offer that was redeemed or ended, or that the node never made, changes
    /// nothing.
    pub fn decline(&self, operation: &OperationId, offer_id: &OfferId) -> Vec<ActorEvent> {
        self.turn(|state| {
            let live = state
                .offers
                .get(operation)
                .is_some_and(|offer| offer.view.offer_id == *offer_id);
            if !live {
                return Vec::new();
            }
            self.end_cancelled(state, operation)
        })
    }

    fn end_cancelled(
        &self,
        state: &mut State<R::Charge>,
        operation: &OperationId,
    ) -> Vec<ActorEvent> {
        let ended = self
            .end_ticket(state, operation)
            .map(|ticket| ticket.ended(TicketEnd::Cancelled))
            .into_iter()
            .collect();
        self.check(state);
        ended
    }

    /// The actor's turn at a tick, and whenever the node's room moved: a drain ends every
    /// ticket and offer; offers and tickets past their TTL end, and those of a scheduler that
    /// is gone; then the earliest heads that fit are promoted.
    pub fn run(&self, now: Instant) -> Vec<ActorEvent> {
        self.turn(|state| {
            let mut events = Vec::new();
            if state.tickets.is_empty() {
                self.check(state);
                return events;
            }
            let draining = self.node.drains();
            let mut over: Vec<((u64, OperationId), TicketEnd)> = state
                .tickets
                .iter()
                .filter_map(|(operation, ticket)| {
                    if draining {
                        return Some((ticket.place(), TicketEnd::Draining));
                    }
                    let lapsed = ticket.expires_at <= now
                        || state
                            .offers
                            .get(operation)
                            .is_some_and(|offer| offer.expires_at <= now)
                        || self.gone(state, &ticket.request.scheduler, now);
                    lapsed.then_some((ticket.place(), TicketEnd::Expired))
                })
                .collect();
            // The earliest first, so that the same turn tells the same in one order.
            over.sort_unstable_by_key(|(place, _)| *place);
            for ((_, operation), reason) in over {
                if let Some(ticket) = self.end_ticket(state, &operation) {
                    events.push(ticket.ended(reason));
                }
            }
            if !draining {
                self.promote(state, now, &mut events);
            }
            self.check(state);
            events
        })
    }

    /// Whether a scheduler has been without a channel for an offer's TTL.
    fn gone(&self, state: &State<R::Charge>, scheduler: &str, now: Instant) -> bool {
        state.schedulers.get(scheduler).is_none_or(|held| {
            held.away_since
                .is_some_and(|since| now >= since + self.settings.offer_ttl)
        })
    }

    /// Redeems the live offer `claim` names: its ID, fence, generation and resource digest must
    /// be the live offer's, within its TTL. Its room and host memory are the caller's from here
    /// on. An offer of stock holds no room, and is redeemed by its take.
    pub fn redeem(&self, claim: &OfferClaim, now: Instant) -> Result<R::Accepted, R::Refusal> {
        self.turn(|state| {
            let invalid = || self.node.refuse(Refused::NoLiveOffer);
            let offer = state
                .offers
                .get(&claim.operation)
                .filter(|offer| {
                    offer.view.offer_id == claim.offer_id
                        && offer.view.fence == claim.fence
                        && offer.view.generation == claim.generation
                        && offer.view.warm_sandbox.is_none()
                        && offer.expires_at > now
                })
                .ok_or_else(invalid)?;
            if offer.view.class != claim.class {
                return Err(self.node.refuse(Refused::OtherRequest));
            }
            let guest_mib = offer.guest_mib;
            self.forget_offer(state, &claim.operation);
            let ticket = state.remove(&claim.operation).ok_or_else(invalid)?;
            let accepted =
                self.node
                    .accept_offer(claim.operation, ticket.request.tenant, guest_mib)?;
            self.check(state);
            Ok(accepted)
        })
    }

    /// Redeems the live offer of `operation` that holds `sandbox`, for its take: the ticket is
    /// done, and the stock is held for the take until it is decided. None where no live offer
    /// holds it: the take then finds it like any idle stock.
    pub fn redeem_stock(
        &self,
        operation: &OperationId,
        sandbox: &SandboxId,
        now: Instant,
    ) -> Option<R::Stock> {
        self.turn(|state| {
            state.offers.get(operation).filter(|offer| {
                offer.view.warm_sandbox == Some(*sandbox) && offer.expires_at > now
            })?;
            self.forget_offer(state, operation);
            state.remove(operation);
            Some(self.node.held_stock(*operation))
        })
    }

    /// Ends a ticket, its queue place and its live offer.
    fn end_ticket(
        &self,
        state: &mut State<R::Charge>,
        operation: &OperationId,
    ) -> Option<Ticket<R::Charge>> {
        self.drop_offer(state, operation);
        state.remove(operation)
    }

    /// Removes an offer from the actor's own state.
    fn forget_offer(&self, state: &mut State<R::Charge>, operation: &OperationId) -> Option<Offer> {
        let offer = state.offers.remove(operation)?;
        state.promised_bytes = state.promised_bytes.saturating_sub(offer.memory_bytes);
        state.revision += 1;
        Some(offer)
    }

    /// Ends a live offer: its room goes back, or its stock's hold ends.
    fn drop_offer(&self, state: &mut State<R::Charge>, operation: &OperationId) {
        let Some(offer) = self.forget_offer(state, operation) else {
            return;
        };
        if offer.view.warm_sandbox.is_some() {
            self.node.release_stock(operation);
        } else {
            self.node.release_offer(operation);
        }
    }

    /// Offers idle stock, then promotes the earliest heads that fit, at most the turn's offers.
    /// Each offer moves the node's room, which calls the next turn: a turn that made all it may
    /// leaves nothing waiting for the tick.
    fn promote(&self, state: &mut State<R::Charge>, now: Instant, events: &mut Vec<ActorEvent>) {
        if state.stopped || state.queues.is_empty() {
            return;
        }
        let may = self
            .settings
            .offers_per_turn
            .min(self.settings.live_offers.saturating_sub(state.offers.len()));
        let mut made = 0;
        for (operation, sandbox) in self.find_stock(state, may) {
            self.make_offer(state, &operation, Some(sandbox), now, events);
            made += 1;
        }
        // The first ticket of each class whose scheduler is attached, earliest first.
        let mut heads: BTreeSet<((u64, OperationId), [u8; 32])> = state
            .queues
            .keys()
            .filter_map(|class| Some((Self::head(state, class)?, *class)))
            .collect();
        if made == may || heads.is_empty() {
            return;
        }
        let Ok(pressure) = self.node.pressure() else {
            return;
        };
        let mut free = self.node.free();
        while made < may {
            let Some(((_, operation), class)) = heads.pop_first() else {
                break;
            };
            let Some(left) = self.reserve(state, &operation, pressure, &free) else {
                // Its class waits behind it.
                continue;
            };
            free = left;
            self.make_offer(state, &operation, None, now, events);
            made += 1;
            if let Some(next) = Self::head(state, &class) {
                heads.insert((next, class));
            }
        }
    }

    /// The first ticket of `class` an offer could be sent for.
    fn head(state: &State<R::Charge>, class: &[u8; 32]) -> Option<(u64, OperationId)> {
        state
            .queues
            .get(class)?
            .iter()
            .find(|(_, operation)| {
                state
                    .tickets
                    .get(operation)
                    .is_some_and(|ticket| state.attached(&ticket.request.scheduler))
            })
            .copied()
    }

    /// Holds idle stock for the earliest of the waiting tickets whose key it has, at most `may`.
    /// Stock takes no room, so its ticket waits behind no other: not behind one of its class that
    /// does not fit, nor behind one that names another key.
    fn find_stock(&self, state: &State<R::Charge>, may: usize) -> Vec<(OperationId, SandboxId)> {
        let mut found = Vec::new();
        let mut without: BTreeSet<(TenantId, &str)> = BTreeSet::new();
        for (_, operation) in &state.keyed {
            if found.len() >= may {
                break;
            }
            let Some(request) = state.tickets.get(operation).map(|ticket| &ticket.request) else {
                continue;
            };
            let Some(key) = request.warm_key.as_deref() else {
                continue;
            };
            if without.contains(&(request.tenant, key)) || !state.attached(&request.scheduler) {
                continue;
            }
            match self.node.hold_stock(request.tenant, key, *operation) {
                Some(sandbox) => found.push((*operation, sandbox)),
                None => {
                    without.insert((request.tenant, key));
                }
            }
        }
        found
    }

    /// Reserves the room of `operation`'s ticket out of `free`, and answers what that leaves;
    /// none where the node does not have it now.
    fn reserve(
        &self,
        state: &State<R::Charge>,
        operation: &OperationId,
        pressure: PressureLevel,
        free: &R::Charge,
    ) -> Option<R::Charge> {
        let request = &state.tickets.get(operation)?.request;
        let left = R::rest(free, &request.charge)?;
        self.node
            .check_offer(pressure, request.guest_mib, state.promised_bytes)
            .ok()?;
        self.node
            .reserve_offer(*operation, request.charge.clone())
            .ok()?;
        Some(left)
    }

    /// Makes the offer of `operation`'s ticket, of `stock` held for it or of the room reserved.
    fn make_offer(
        &self,
        state: &mut State<R::Charge>,
        operation: &OperationId,
        stock: Option<SandboxId>,
        now: Instant,
        events: &mut Vec<ActorEvent>,
    ) {
        let Some(ticket) = state.tickets.get(operation).cloned() else {
            return;
        };
        let request = &ticket.request;
        let memory_bytes = match stock {
            Some(_) => 0,
            None => self.node.start_reservation(request.guest_mib),
        };
        state.unqueue(&ticket);
        state.fence += 1;
        state.promised_bytes = state.promised_bytes.saturating_add(memory_bytes);
        state.revision += 1;
        let ttl = offer_ttl(&self.settings, operation);
        let view = OfferView {
            offer_id: self.node.offer_id(),
            fence: state.fence,
            operation: *operation,
            generation: request.generation,
            class: request.class,
            remaining_ttl: ttl,
            warm_sandbox: stock,
        };
        events.push(ActorEvent::Offered {
            scheduler: request.scheduler.clone(),
            offer: view.clone(),
        });
        state.offers.insert(
            *operation,
            Offer {
                view,
                guest_mib: request.guest_mib,
                memory_bytes,
                expires_at: now + ttl,
            },
        );
    }

    /// The check after every turn: the room held plus the room promised fits the ceiling. A
    /// failed check stops the actor and ends every ticket and offer.
    fn check(&self, state: &mut State<R::Charge>) {
        if state.stopped {
            return;
        }
        let Err(what) = self.node.adds_up() else {
            return;
        };
        tracing::error!(
            %what,
            "the room held and offered passes the ceiling: placement stops"
        );
        state.stopped = true;
        let operations: Vec<OperationId> = state.tickets.keys().copied().collect();
        for operation in operations {
            self.end_ticket(state, &operation);
        }
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
