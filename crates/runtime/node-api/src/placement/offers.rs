//! The placement channel's wait tickets, ready offers and takes, as transports over the engine's
//! placement actor and warm stock: a ticket is judged and decoded here and queued by the actor;
//! the actor's events go to the scheduler each names; a take runs the engine's take.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_fact_wire::node::v1 as facts;
use agentrun_identity::{InstanceId, OfferId, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_launch::{Refusal, RefusalCode, RefusalPhase};
use agentrun_node::{
    ActorEvent, EngineError, LaneKind, OfferClaim, TakeRequest, TicketEnd, TicketRequest,
};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::NodeSnapshot;
use agentrun_vmm_driver::Driver;
use prost::Message;
use sha2::{Digest, Sha256};

use super::{
    BUSY_RETRY_AFTER_MS, PlacementServer, RequestParts, judge, now_ms, rejection, reply_of_error,
    served,
};
use crate::error::NodeApiError;
use crate::record::{created_record, disk_mib, served_from_of};
use crate::server::Shared;

/// The actor's tick.
pub(crate) const TICK: Duration = Duration::from_millis(100);

/// A take's budget where the take names none.
const TAKE_BUDGET: Duration = Duration::from_secs(60);

/// The scheduling class of a resource request: SHA-256 of its encoding.
pub(crate) fn class_of(vector: Option<&facts::ResourceVector>) -> [u8; 32] {
    let bytes = vector.map(Message::encode_to_vec).unwrap_or_default();
    Sha256::digest(&bytes).into()
}

/// A wait ticket judged and decoded for the actor. A refusal goes back as `ticket_rejected`.
fn ticket_request<D: Driver + 'static>(
    shared: &Shared<D>,
    traits: &NodeSnapshot,
    scheduler: &str,
    ticket: &wire::WaitTicket,
) -> Result<TicketRequest, Refusal> {
    let identity = shared.engine.identity();
    let ours = ticket.node_id == identity.node_id().as_str()
        && InstanceId::parse(&ticket.instance_uid).is_ok_and(|id| id == identity.instance());
    if !ours {
        return Err(Refusal::new(
            RefusalCode::NodeIncarnationMismatch,
            "the ticket names another node or incarnation",
        ));
    }
    if ticket.scheduler_instance_id != scheduler {
        return Err(Refusal::new(
            RefusalCode::SenderMismatch,
            "the ticket names another scheduler than the channel's",
        ));
    }
    let invalid = |what: &str| Refusal::new(RefusalCode::InvalidRequest, what);
    let operation = OperationId::parse(&ticket.operation_id)
        .map_err(|_| invalid("an operation ID that does not parse"))?;
    let tenant =
        TenantId::parse(&ticket.tenant_id).map_err(|_| invalid("a tenant that does not parse"))?;
    let (resources, charge) = judge(
        shared,
        traits,
        &RequestParts {
            domain_id: &ticket.domain_id,
            resources: ticket.resource_request.as_ref(),
            meanings: &ticket.meanings,
            constraints: ticket.constraints.as_ref(),
        },
    )?;
    Ok(TicketRequest {
        ticket_id: ticket.ticket_id.clone(),
        operation,
        scheduler: scheduler.to_owned(),
        tenant,
        charge,
        guest_mib: resources.mem_mib,
        class: class_of(ticket.resource_request.as_ref()),
        warm_key: (!ticket.warm_key.is_empty()).then(|| ticket.warm_key.clone()),
        generation: ticket.generation,
        not_after_ms: (ticket.not_after_unix_ms != 0).then_some(ticket.not_after_unix_ms),
        arrival_ms: if ticket.arrival_unix_ms == 0 {
            now_ms()
        } else {
            ticket.arrival_unix_ms
        },
    })
}

/// Queues a ticket: the frames its turn answers. The ticket of an operation whose create the
/// node already holds, or whose sandbox lives here, is answered `ticket_committed` with it.
pub(super) fn enqueue<D: Driver + 'static>(
    shared: &Arc<Shared<D>>,
    scheduler: &str,
    ticket: &wire::WaitTicket,
) {
    let held = OperationId::parse(&ticket.operation_id)
        .ok()
        .filter(|operation| {
            shared
                .placement
                .records
                .lock()
                .holding
                .contains_key(operation)
                || shared.engine.placed(operation).is_some()
        });
    if let Some(operation) = held {
        let server = PlacementServer::new(Arc::clone(shared));
        let scheduler = scheduler.to_owned();
        tokio::spawn(async move {
            match server.known(operation, None).await {
                Ok(Some(reply)) => server.shared.placement.push(
                    &scheduler,
                    wire::node_frame::Payload::TicketCommitted(reply),
                ),
                Ok(None) => {}
                Err(status) => {
                    tracing::warn!(%operation, %status, "a held create was not read");
                }
            }
        });
        return;
    }
    let state = shared.publisher.subscribe().borrow().clone();
    let holdings_revision = state
        .as_ref()
        .map_or(0, |state| state.traits.holdings_revision);
    // A channel is opened with the node's first state, so there is one.
    let outcome = state
        .ok_or_else(|| Refusal::busy("the node published no state yet", BUSY_RETRY_AFTER_MS))
        .and_then(|state| ticket_request(shared, &state.traits, scheduler, ticket))
        .and_then(|request| shared.actor.enqueue(request, Instant::now(), now_ms()));
    match outcome {
        Ok(events) => route(shared, events),
        Err(refusal) => shared.placement.push(
            scheduler,
            wire::node_frame::Payload::TicketRejected(wire::Rejection {
                ticket_id: ticket.ticket_id.clone(),
                holdings_revision,
                ..rejection(
                    &ticket.operation_id,
                    &refusal,
                    RefusalPhase::TicketAdmission,
                )
            }),
        ),
    }
}

/// Ends a ticket its scheduler cancelled.
pub(crate) fn cancel<D: Driver + 'static>(shared: &Shared<D>, cancel: &wire::CancelTicket) {
    if let Ok(operation) = OperationId::parse(&cancel.operation_id) {
        let events = shared.actor.cancel(&operation, &cancel.ticket_id);
        route(shared, events);
    }
}

/// Ends a declined offer, where the offer is the live one.
pub(crate) fn decline<D: Driver + 'static>(shared: &Shared<D>, decline: &wire::OfferDisposition) {
    if let (Ok(operation), Ok(offer)) = (
        OperationId::parse(&decline.operation_id),
        OfferId::parse(&decline.offer_id),
    ) {
        let events = shared.actor.decline(&operation, &offer);
        route(shared, events);
    }
}

/// Runs the actor on the process's runtime, once: a turn whenever something it decides by
/// moved, and at each tick for what ends by time.
pub(super) fn run_actor<D: Driver + 'static>(shared: &Arc<Shared<D>>) {
    if shared.placement.acting.swap(true, Ordering::SeqCst) {
        return;
    }
    let weak = Arc::downgrade(shared);
    let mut moves = shared.engine.moves().subscribe();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let ticked = tokio::select! {
                _ = tick.tick() => true,
                moved = moves.changed() => {
                    if moved.is_err() {
                        return;
                    }
                    false
                }
            };
            let Some(shared) = weak.upgrade() else {
                return;
            };
            if ticked {
                if !shared.engine.is_alive() {
                    return;
                }
                shared.placement.records.lock().expire(Instant::now());
            }
            let events = shared.actor.run(Instant::now());
            route(&shared, events);
        }
    });
}

/// Pushes each event to the channel of the scheduler it names.
pub(crate) fn route<D: Driver + 'static>(shared: &Shared<D>, events: Vec<ActorEvent>) {
    let identity = shared.engine.identity();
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
                        TicketEnd::Superseded => wire::TicketTerminalReason::GenerationSuperseded,
                        TicketEnd::Draining => wire::TicketTerminalReason::NodeDraining,
                    } as i32,
                }),
            ),
            ActorEvent::Offered { scheduler, offer } => (
                scheduler,
                wire::node_frame::Payload::ReadyOffer(wire::ReadyOffer {
                    offer_id: offer.offer_id.to_string(),
                    offer_fence: offer.fence,
                    operation_id: offer.operation.to_string(),
                    node_id: identity.node_id().as_str().to_owned(),
                    instance_uid: identity.instance().to_string(),
                    resource_digest: offer.class.to_vec(),
                    generation: offer.generation,
                    remaining_ttl_ms: u64::try_from(offer.remaining_ttl.as_millis())
                        .unwrap_or(u64::MAX),
                    warm_sandbox_id: offer
                        .warm_sandbox
                        .map(|sandbox| sandbox.to_string())
                        .unwrap_or_default(),
                }),
            ),
        };
        shared.placement.push(&scheduler, payload);
    }
}

/// The claim a create with an offer presents, or why it names no live offer.
pub(crate) fn claim_of(
    offer: Option<&wire::ReadyOffer>,
    resources: Option<&facts::ResourceVector>,
) -> Result<OfferClaim, Refusal> {
    let invalid = || {
        Refusal::new(
            RefusalCode::OfferInvalidOrExpired,
            "the create names no live offer of this node",
        )
    };
    let offer = offer.ok_or_else(invalid)?;
    let class = class_of(resources);
    if offer.resource_digest.as_slice() != class.as_slice() {
        return Err(Refusal::new(
            RefusalCode::InvalidRequest,
            "the create's resource request is not its offer's",
        ));
    }
    Ok(OfferClaim {
        offer_id: OfferId::parse(&offer.offer_id).map_err(|_| invalid())?,
        fence: offer.offer_fence,
        operation: OperationId::parse(&offer.operation_id).map_err(|_| invalid())?,
        generation: offer.generation,
        class,
    })
}

/// The engine's take of a placed `TakeWarm`.
pub(crate) fn take_request<D: Driver + 'static>(
    shared: &Shared<D>,
    request: &wire::TakeWarmRequest,
    operation: OperationId,
) -> Result<TakeRequest, NodeApiError> {
    let take: internal::NodeTakeRequest = crate::boundary::internal(&request.take)?;
    if OperationId::from_uuid(take.operation_id) != operation {
        return Err(NodeApiError::invalid(
            "the take names another operation than its request",
        ));
    }
    let identity = shared.engine.identity();
    if take.expected_instance.node_id != identity.node_id().as_str()
        || InstanceId::from_uuid(take.expected_instance.instance_uid) != identity.instance()
    {
        return Err(NodeApiError::from(EngineError::StaleInstance {
            location: snafu::location!(),
        }));
    }
    let tenant = TenantId::parse(&take.tenant_id)
        .map_err(|error| NodeApiError::invalid(error.to_string()))?;
    let offered = if request.sandbox_id.is_empty() {
        None
    } else {
        Some(
            SandboxId::parse(&request.sandbox_id)
                .map_err(|error| NodeApiError::invalid(error.to_string()))?,
        )
    };
    Ok(TakeRequest {
        operation_id: operation,
        target_instance: Some(identity.instance()),
        tenant,
        key: take.key.clone(),
        offered,
        budget: take
            .budget_ms
            .map_or(TAKE_BUDGET, Duration::from_millis)
            .min(shared.engine.settings().max_create_budget),
        lifecycle: crate::start::lifecycle_policy(&take.effective_lifecycle),
        labels: take.labels.clone().into_iter().collect(),
        metadata: Default::default(),
        restart_application: take.restart_application.unwrap_or(false),
    })
}

/// Runs a take in the mutations lane: the reply of the sandbox it took, `no_warm`, or its
/// refusal. A take ends the operation's offer and ticket, if any.
pub(crate) async fn run_take<D: Driver + 'static>(
    shared: &Arc<Shared<D>>,
    request: &wire::TakeWarmRequest,
    operation: OperationId,
) -> wire::CreateReply {
    let text = request.operation_id.clone();
    let take = match take_request(shared, request, operation) {
        Ok(take) => take,
        Err(error) => return reply_of_error(&text, &error, RefusalPhase::DirectCreate),
    };
    let owner = shared.owner.clone();
    let op = text.clone();
    let held = take.offered.and_then(|sandbox| {
        shared
            .actor
            .redeem_stock(&operation, &sandbox, Instant::now())
    });
    let result = shared
        .run(LaneKind::Mutations, move |engine| {
            let outcome = engine.take(take)?;
            let view = &outcome.sandbox;
            let record = created_record(view, &owner, disk_mib(engine, view), false)?;
            Ok(wire::CreateReply {
                operation_id: op.clone(),
                outcome: Some(wire::create_reply::Outcome::Ready(wire::CreateAccepted {
                    node_operation_id: op,
                    capacity_revision: engine.capacity_revision(),
                    served_from: served(served_from_of(view)) as i32,
                    sandbox_id: view.sandbox_id().to_string(),
                    record: serde_json::to_vec(&record)
                        .map_err(|error| NodeApiError::invalid(error.to_string()))?,
                })),
            })
        })
        .await;
    drop(held);
    match result {
        Ok(reply) => reply,
        Err(error) => match error.engine() {
            Some(EngineError::NoWarm { stock_held, .. }) => wire::CreateReply {
                operation_id: text,
                outcome: Some(wire::create_reply::Outcome::NoWarm(wire::TakeNoWarm {
                    stock_held: *stock_held,
                })),
            },
            _ => reply_of_error(&text, &error, RefusalPhase::DirectCreate),
        },
    }
}

#[cfg(test)]
#[path = "offers.test.rs"]
mod tests;
