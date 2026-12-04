//! The placement actor: the one owner of the node's placement state, its wait tickets and ready
//! offers. Each call is one turn, under the actor's own lock; the transports (the placement
//! channel) call it and route the events it answers to the scheduler each names.
//!
//! - A **wait ticket** reserves nothing. Tickets queue by scheduling class (the resource
//!   digest), ordered by (arrival, operation). After every turn the actor promotes the earliest
//!   head that fits, or that idle warm stock of its key serves: the ledger reserves the head's
//!   room (or the warm index holds the stock), and a **ready offer** with a fence and a TTL of
//!   2 s ± 200 ms goes to its scheduler. No offer is reserved while no scheduler subscribes.
//! - The tick (every 100 ms): a rising drain evicts every ticket and offer; offers and tickets
//!   past their TTL end (`min(not_after, arrival + 30 s)` for a ticket).
//! - A **redeem** presents the live offer's ID, fence, generation and resource digest; the
//!   create that follows moves the offer's room into its room in flight. Once that create ended,
//!   room it did not take goes back.
//! - The actor never computes a committed total: after each turn it reads the ledger's view and
//!   checks that committed plus offered fits the ceiling; a failed check stops it, and the node
//!   is a candidate for nothing.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use agentrun_identity::{OfferId, OperationId, SandboxId, TenantId};
use agentrun_launch::{Charge, Refusal, RefusalCode};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::engine::{Engine, FenceReason, random_bytes};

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
        ActorSettings {
            tickets: 256,
            tickets_per_scheduler: 128,
            tickets_per_tenant: 64,
            live_offers: 256,
            scheduling_classes: 256,
            offers_per_turn: 16,
            offer_ttl: Duration::from_secs(2),
            offer_jitter: Duration::from_millis(200),
            ticket_ttl: Duration::from_secs(30),
        }
    }
}

/// A wait ticket as the transport decoded it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketRequest {
    /// The ticket's ID.
    pub ticket_id: String,
    /// The operation it waits for.
    pub operation: OperationId,
    /// The scheduler instance that sent it.
    pub scheduler: String,
    /// The tenant.
    pub tenant: TenantId,
    /// The room the create will be charged.
    pub charge: Charge,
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
    /// Its TTL passed.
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

/// A redeemed offer: the create that follows moves its room into its room in flight, or takes
/// the stock it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Redeemed {
    /// The operation.
    pub operation: OperationId,
    /// The room the offer held.
    pub charge: Charge,
    /// The stock it holds, for an offer of stock.
    pub warm_sandbox: Option<SandboxId>,
    /// The tenant.
    pub tenant: TenantId,
    /// The warm key of an offer of stock.
    pub warm_key: Option<String>,
}

#[derive(Clone, Debug)]
struct Ticket {
    request: TicketRequest,
    expires_at: Instant,
    expires_ms: u64,
}

#[derive(Clone, Debug)]
struct Offer {
    view: OfferView,
    tenant: TenantId,
    charge: Charge,
    warm_key: Option<String>,
    expires_at: Instant,
    /// A create redeems it: its room is the create's.
    redeeming: bool,
}

#[derive(Debug, Default)]
struct State {
    tickets: AHashMap<OperationId, Ticket>,
    /// Each class's queue, ordered by (arrival, operation).
    queues: BTreeMap<[u8; 32], VecDeque<OperationId>>,
    offers: AHashMap<OperationId, Offer>,
    subscribers: usize,
    fence: u64,
    revision: u64,
    stopped: bool,
    draining: bool,
}

/// The placement actor.
pub struct PlacementActor<D: Driver + 'static> {
    engine: Engine<D>,
    settings: ActorSettings,
    state: Mutex<State>,
}

impl<D: Driver + 'static> std::fmt::Debug for PlacementActor<D> {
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

impl<D: Driver + 'static> PlacementActor<D> {
    /// The actor of `engine`.
    pub fn new(engine: Engine<D>, settings: ActorSettings) -> Self {
        PlacementActor {
            engine,
            settings,
            state: Mutex::new(State::default()),
        }
    }

    /// A scheduler subscribed: offers may be reserved.
    pub fn subscribe(&self) {
        self.state.lock().subscribers += 1;
    }

    /// A scheduler's channel ended. With none left, every live offer goes.
    pub fn unsubscribe(&self) -> Vec<ActorEvent> {
        let mut state = self.state.lock();
        state.subscribers = state.subscribers.saturating_sub(1);
        if state.subscribers == 0 {
            let offers: Vec<OperationId> = state
                .offers
                .iter()
                .filter(|(_, offer)| !offer.redeeming)
                .map(|(op, _)| *op)
                .collect();
            for operation in offers {
                self.drop_offer(&mut state, &operation);
                Self::requeue(&mut state, &operation);
            }
        }
        Vec::new()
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

    /// The queue revision: it rises with each ticket queued or ended.
    pub fn queue_revision(&self) -> u64 {
        self.state.lock().revision
    }

    /// Queues a wait ticket. A refusal travels to the scheduler as `ticket_rejected`.
    pub fn enqueue(
        &self,
        request: TicketRequest,
        now: Instant,
        now_ms: u64,
    ) -> Result<Vec<ActorEvent>, Refusal> {
        let mut state = self.state.lock();
        if state.stopped {
            return Err(Refusal::new(
                RefusalCode::NodeFault,
                "the node's placement actor stopped",
            ));
        }
        if self.engine.fence().has(FenceReason::Drain) {
            return Err(Refusal::new(RefusalCode::NodeDraining, "the node drains"));
        }
        if request
            .not_after_ms
            .is_some_and(|not_after| now_ms > not_after)
        {
            return Err(Refusal::new(
                RefusalCode::RequestDeadlineExceeded,
                "the ticket's not_after passed",
            ));
        }
        let ceiling = self.engine.settings().ceiling;
        if !request.charge.fits_within(&ceiling) {
            return Err(Refusal::new(
                RefusalCode::StaticInfeasible,
                "the request does not fit this node even empty",
            ));
        }
        let mut events = Vec::new();
        if let Some(held) = state.tickets.get(&request.operation).cloned() {
            let held_generation = held.request.generation;
            if request.generation < held_generation {
                return Err(Refusal::new(
                    RefusalCode::StaleGeneration,
                    "a ticket of a lower generation than the operation's",
                ));
            }
            if request.generation == held_generation {
                // Answered as queued again.
                state.revision += 1;
                return Ok(vec![ActorEvent::Queued {
                    scheduler: request.scheduler.clone(),
                    operation: request.operation,
                    ticket_id: held.request.ticket_id.clone(),
                    queue_revision: state.revision,
                    arrival_ms: held.request.arrival_ms,
                    effective_deadline_ms: held.expires_ms,
                }]);
            }
            // A higher generation replaces the ticket and its live offer.
            if let Some(old) = self.end_ticket(&mut state, &request.operation) {
                events.push(ActorEvent::Ended {
                    scheduler: old.request.scheduler,
                    operation: old.request.operation,
                    ticket_id: old.request.ticket_id,
                    reason: TicketEnd::Superseded,
                });
            }
        }
        let busy = |what: &str| Refusal::busy(format!("{what} holds every ticket place"), 1_000);
        if state.tickets.len() >= self.settings.tickets {
            return Err(busy("the node"));
        }
        let of_scheduler = state
            .tickets
            .values()
            .filter(|ticket| ticket.request.scheduler == request.scheduler)
            .count();
        if of_scheduler >= self.settings.tickets_per_scheduler {
            return Err(busy("the scheduler"));
        }
        let of_tenant = state
            .tickets
            .values()
            .filter(|ticket| ticket.request.tenant == request.tenant)
            .count();
        if of_tenant >= self.settings.tickets_per_tenant {
            return Err(busy("the tenant"));
        }
        if !state.queues.contains_key(&request.class)
            && state.queues.len() >= self.settings.scheduling_classes
        {
            return Err(busy("another scheduling class"));
        }
        // A ticket expires at min(not_after, now + the ticket TTL).
        let ttl_ms = millis(self.settings.ticket_ttl);
        let expires_ms = request
            .not_after_ms
            .map_or(now_ms.saturating_add(ttl_ms), |not_after| {
                not_after.min(now_ms.saturating_add(ttl_ms))
            });
        let expires_at = now + Duration::from_millis(expires_ms.saturating_sub(now_ms));
        state.revision += 1;
        events.push(ActorEvent::Queued {
            scheduler: request.scheduler.clone(),
            operation: request.operation,
            ticket_id: request.ticket_id.clone(),
            queue_revision: state.revision,
            arrival_ms: request.arrival_ms,
            effective_deadline_ms: expires_ms,
        });
        let operation = request.operation;
        let class = request.class;
        state.tickets.insert(
            operation,
            Ticket {
                request,
                expires_at,
                expires_ms,
            },
        );
        Self::queue(&mut state, class, operation);
        events.extend(self.promote(&mut state, now));
        self.check(&mut state);
        Ok(events)
    }

    /// Ends a ticket the scheduler cancelled, and its live offer.
    pub fn cancel(&self, operation: &OperationId, ticket_id: &str) -> Vec<ActorEvent> {
        let mut state = self.state.lock();
        let matches = state
            .tickets
            .get(operation)
            .is_some_and(|ticket| ticket.request.ticket_id == ticket_id);
        if !matches {
            return Vec::new();
        }
        let mut events = Vec::new();
        if let Some(old) = self.end_ticket(&mut state, operation) {
            events.push(ActorEvent::Ended {
                scheduler: old.request.scheduler,
                operation: old.request.operation,
                ticket_id: old.request.ticket_id,
                reason: TicketEnd::Cancelled,
            });
        }
        self.check(&mut state);
        events
    }

    /// Ends the live offer whose ID is `offer_id`, and its ticket: the operation went elsewhere.
    /// A decline of the offer a create is redeeming, of an offer that ended, or of an offer the
    /// node never made changes nothing.
    pub fn decline(&self, operation: &OperationId, offer_id: &OfferId) -> Vec<ActorEvent> {
        let mut state = self.state.lock();
        let live = state
            .offers
            .get(operation)
            .is_some_and(|offer| offer.view.offer_id == *offer_id && !offer.redeeming);
        if !live {
            return Vec::new();
        }
        let mut events = Vec::new();
        if let Some(old) = self.end_ticket(&mut state, operation) {
            events.push(ActorEvent::Ended {
                scheduler: old.request.scheduler,
                operation: old.request.operation,
                ticket_id: old.request.ticket_id,
                reason: TicketEnd::Cancelled,
            });
        }
        self.check(&mut state);
        events
    }

    /// The actor's tick: a rising drain evicts every ticket and offer; offers and tickets past
    /// their TTL end; then the earliest heads that fit are promoted.
    pub fn tick(&self, now: Instant, _now_ms: u64) -> Vec<ActorEvent> {
        let mut state = self.state.lock();
        let mut events = Vec::new();
        let draining = self.engine.fence().has(FenceReason::Drain);
        if draining && !state.draining {
            let operations: Vec<OperationId> = state.tickets.keys().copied().collect();
            for operation in operations {
                if let Some(old) = self.end_ticket(&mut state, &operation) {
                    events.push(ActorEvent::Ended {
                        scheduler: old.request.scheduler,
                        operation,
                        ticket_id: old.request.ticket_id,
                        reason: TicketEnd::Draining,
                    });
                }
            }
        }
        state.draining = draining;
        // Offers past their TTL: their room goes back and their ticket waits again.
        let expired: Vec<OperationId> = state
            .offers
            .iter()
            .filter(|(_, offer)| !offer.redeeming && offer.expires_at <= now)
            .map(|(op, _)| *op)
            .collect();
        for operation in expired {
            self.drop_offer(&mut state, &operation);
            Self::requeue(&mut state, &operation);
        }
        // Tickets past their TTL.
        let expired: Vec<OperationId> = state
            .tickets
            .iter()
            .filter(|(op, ticket)| {
                ticket.expires_at <= now
                    && !state.offers.get(op).is_some_and(|offer| offer.redeeming)
            })
            .map(|(op, _)| *op)
            .collect();
        for operation in expired {
            if let Some(old) = self.end_ticket(&mut state, &operation) {
                events.push(ActorEvent::Ended {
                    scheduler: old.request.scheduler,
                    operation,
                    ticket_id: old.request.ticket_id,
                    reason: TicketEnd::Expired,
                });
            }
        }
        if !draining {
            events.extend(self.promote(&mut state, now));
        }
        self.check(&mut state);
        events
    }

    /// Redeems the live offer `claim` names, before the create that follows it: its ID, fence,
    /// generation and resource digest must be the live offer's, within its TTL.
    pub fn redeem(&self, claim: &OfferClaim, now: Instant) -> Result<Redeemed, Refusal> {
        let mut state = self.state.lock();
        let invalid = || {
            Refusal::new(
                RefusalCode::OfferInvalidOrExpired,
                "the create names no live offer of this node",
            )
        };
        let offer = state.offers.get_mut(&claim.operation).ok_or_else(invalid)?;
        if offer.view.offer_id != claim.offer_id
            || offer.view.fence != claim.fence
            || offer.view.generation != claim.generation
            || offer.expires_at <= now
            || offer.redeeming
        {
            return Err(invalid());
        }
        if offer.view.class != claim.class {
            return Err(Refusal::new(
                RefusalCode::InvalidRequest,
                "the create's resource request is not its offer's",
            ));
        }
        offer.redeeming = true;
        Ok(Redeemed {
            operation: claim.operation,
            charge: offer.charge,
            warm_sandbox: offer.view.warm_sandbox,
            tenant: offer.tenant,
            warm_key: offer.warm_key.clone(),
        })
    }

    /// The create that redeemed `operation`'s offer ended: the room it did not take goes back,
    /// and the ticket is done.
    pub fn create_ended(&self, operation: &OperationId) {
        let mut state = self.state.lock();
        if let Some(offer) = state.offers.remove(operation) {
            if offer.view.warm_sandbox.is_some() {
                self.engine.warm_index().release_offer(operation);
            } else {
                self.engine.with_book(|book| book.release_offer(operation));
            }
        }
        state.tickets.remove(operation);
        Self::unqueue(&mut state, operation);
        self.check(&mut state);
    }

    fn queue(state: &mut State, class: [u8; 32], operation: OperationId) {
        let Some(arrival) = state
            .tickets
            .get(&operation)
            .map(|ticket| ticket.request.arrival_ms)
        else {
            return;
        };
        let order: Vec<(u64, OperationId)> = state
            .queues
            .get(&class)
            .map(|queue| {
                queue
                    .iter()
                    .filter_map(|op| {
                        state
                            .tickets
                            .get(op)
                            .map(|ticket| (ticket.request.arrival_ms, *op))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let at = order.partition_point(|held| *held <= (arrival, operation));
        let queue = state.queues.entry(class).or_default();
        queue.retain(|held| *held != operation);
        queue.insert(at.min(queue.len()), operation);
    }

    fn unqueue(state: &mut State, operation: &OperationId) {
        state.queues.retain(|_, queue| {
            queue.retain(|held| held != operation);
            !queue.is_empty()
        });
    }

    /// A ticket whose offer ended waits in its class again.
    fn requeue(state: &mut State, operation: &OperationId) {
        if let Some(class) = state
            .tickets
            .get(operation)
            .map(|ticket| ticket.request.class)
        {
            Self::queue(state, class, *operation);
        }
    }

    /// Ends a ticket, its queue place and its live offer.
    fn end_ticket(&self, state: &mut State, operation: &OperationId) -> Option<Ticket> {
        self.drop_offer(state, operation);
        Self::unqueue(state, operation);
        state.tickets.remove(operation)
    }

    /// Ends a live offer: its room goes back, or its stock's hold ends.
    fn drop_offer(&self, state: &mut State, operation: &OperationId) {
        if let Some(offer) = state.offers.remove(operation) {
            if offer.view.warm_sandbox.is_some() {
                self.engine.warm_index().release_offer(operation);
            } else {
                self.engine.with_book(|book| book.release_offer(operation));
            }
        }
    }

    /// Promotes the earliest heads that fit, at most the turn's offers.
    fn promote(&self, state: &mut State, now: Instant) -> Vec<ActorEvent> {
        let mut events = Vec::new();
        if state.subscribers == 0 || state.stopped {
            return events;
        }
        let mut blocked: Vec<[u8; 32]> = Vec::new();
        while events.len() < self.settings.offers_per_turn
            && state.offers.len() < self.settings.live_offers
        {
            // The earliest head among the classes not blocked this turn.
            let head = state
                .queues
                .iter()
                .filter(|(class, _)| !blocked.contains(class))
                .filter_map(|(class, queue)| {
                    let operation = *queue.front()?;
                    let ticket = state.tickets.get(&operation)?;
                    Some(((ticket.request.arrival_ms, operation), *class))
                })
                .min();
            let Some(((_, operation), class)) = head else {
                break;
            };
            let Some(ticket) = state.tickets.get(&operation).cloned() else {
                Self::unqueue(state, &operation);
                continue;
            };
            let warm = ticket.request.warm_key.as_deref().and_then(|key| {
                self.engine
                    .warm_index()
                    .hold_for_offer(ticket.request.tenant, key, operation)
            });
            if warm.is_none() {
                let conditions = agentrun_launch::AdmitConditions {
                    fence_closed: self.engine.fence().is_closed(),
                    data_full: false,
                };
                let reserved = self.engine.with_book(|book| {
                    book.reserve_offer(operation, ticket.request.charge, conditions)
                });
                if reserved.is_err() {
                    blocked.push(class);
                    continue;
                }
            }
            state.fence += 1;
            let ttl = self.ttl();
            let view = OfferView {
                offer_id: OfferId::new_v7(),
                fence: state.fence,
                operation,
                generation: ticket.request.generation,
                class,
                remaining_ttl: ttl,
                warm_sandbox: warm,
            };
            if let Some(queue) = state.queues.get_mut(&class) {
                queue.pop_front();
                if queue.is_empty() {
                    state.queues.remove(&class);
                }
            }
            state.offers.insert(
                operation,
                Offer {
                    view: view.clone(),
                    tenant: ticket.request.tenant,
                    charge: ticket.request.charge,
                    warm_key: ticket.request.warm_key.clone(),
                    expires_at: now + ttl,
                    redeeming: false,
                },
            );
            events.push(ActorEvent::Offered {
                scheduler: ticket.request.scheduler,
                offer: view,
            });
        }
        events
    }

    /// The offer TTL with its jitter.
    fn ttl(&self) -> Duration {
        let jitter = millis(self.settings.offer_jitter);
        if jitter == 0 {
            return self.settings.offer_ttl;
        }
        let draw = random_bytes::<2>()
            .map(|bytes| u64::from(u16::from_le_bytes(bytes)))
            .unwrap_or(0);
        let offset = draw % (2 * jitter + 1);
        let base = millis(self.settings.offer_ttl).saturating_sub(jitter);
        Duration::from_millis(base + offset)
    }

    /// The check after every turn: committed plus offered fits the ceiling. A failed check stops
    /// the actor and gives back every offer that no create redeems.
    fn check(&self, state: &mut State) {
        if state.stopped {
            return;
        }
        let view = self.engine.ledger_view();
        if view.committed_and_offered_fit() {
            return;
        }
        tracing::error!(
            ?view,
            "committed plus offered passes the ceiling: placement stops"
        );
        state.stopped = true;
        let operations: Vec<OperationId> = state.tickets.keys().copied().collect();
        for operation in operations {
            let redeeming = state
                .offers
                .get(&operation)
                .is_some_and(|offer| offer.redeeming);
            if !redeeming {
                self.end_ticket(state, &operation);
            }
        }
    }
}

#[cfg(test)]
#[path = "placement.test.rs"]
mod tests;
