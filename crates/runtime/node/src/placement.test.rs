#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agentrun_identity::{OfferId, OperationId, Uuid};
use agentrun_launch::{Charge, RefusalCode, SandboxDemand};
use agentrun_node_store::NodeState;

use super::{
    ActorEvent, ActorSettings, OfferClaim, OfferView, PlacementActor, TicketEnd, TicketRequest,
};
use crate::entry::warm::warm_request;
use crate::testing::{FakeDriver, FakeNode, sandbox, tenant};

const SCHEDULER: &str = "0190f5c2-0000-7000-8000-000000000001";
const KEY: &str = "boot:t0a1b2c3:none:2x2048:none.1:latency_sensitive:unlimited";

fn charge(node: &FakeNode) -> Charge {
    node.engine()
        .settings()
        .charge_policy
        .running(&SandboxDemand {
            vcpus: 2,
            memory_mib: 2_048,
            disk_mib: 1_024,
            scratch_mib: 0,
            native_network: false,
        })
        .unwrap()
}

fn ticket(node: &FakeNode, operation: OperationId, generation: u64) -> TicketRequest {
    TicketRequest {
        ticket_id: Uuid::now_v7().to_string(),
        operation,
        scheduler: SCHEDULER.to_owned(),
        tenant: tenant(),
        charge: charge(node),
        class: [1; 32],
        warm_key: None,
        generation,
        not_after_ms: None,
        arrival_ms: 1,
    }
}

fn op() -> OperationId {
    OperationId::from_uuid(Uuid::now_v7())
}

fn actor(node: &FakeNode) -> PlacementActor<FakeDriver> {
    PlacementActor::new(
        node.engine().clone(),
        ActorSettings {
            offer_jitter: Duration::ZERO,
            ..ActorSettings::default()
        },
    )
}

fn offers(events: &[ActorEvent]) -> Vec<OfferView> {
    events
        .iter()
        .filter_map(|event| match event {
            ActorEvent::Offered { offer, .. } => Some(offer.clone()),
            _ => None,
        })
        .collect()
}

fn claim(offer: &OfferView) -> OfferClaim {
    OfferClaim {
        offer_id: offer.offer_id,
        fence: offer.fence,
        operation: offer.operation,
        generation: offer.generation,
        class: offer.class,
    }
}

#[test]
fn no_offer_is_reserved_while_no_scheduler_subscribes() {
    let node = FakeNode::new();
    let actor = actor(&node);
    let now = Instant::now();
    let events = actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap();
    assert!(matches!(events[..], [ActorEvent::Queued { .. }]));
    assert!(offers(&actor.tick(now, 10)).is_empty());
    assert!(node.engine().ledger_view().offered.is_zero());
    actor.subscribe();
    let offered = offers(&actor.tick(now, 10));
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].remaining_ttl, Duration::from_secs(2));
    assert_eq!(node.engine().ledger_view().offered, charge(&node));
}

#[test]
fn a_create_redeems_its_offer_and_the_room_becomes_its_charge() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe();
    let now = Instant::now();
    let operation = op();
    let offer = offers(&actor.enqueue(ticket(&node, operation, 1), now, 10).unwrap())
        .pop()
        .unwrap();
    // Another fence, generation or digest names no live offer.
    let mut wrong = claim(&offer);
    wrong.fence += 1;
    assert_eq!(
        actor.redeem(&wrong, now).unwrap_err().code(),
        RefusalCode::OfferInvalidOrExpired
    );
    let mut other = claim(&offer);
    other.class = [2; 32];
    assert_eq!(
        actor.redeem(&other, now).unwrap_err().code(),
        RefusalCode::InvalidRequest
    );
    let redeemed = actor.redeem(&claim(&offer), now).unwrap();
    assert_eq!(redeemed.charge, charge(&node));
    // A second redeem of the same offer is refused; a decline of it changes nothing.
    assert!(actor.redeem(&claim(&offer), now).is_err());
    assert!(actor.decline(&operation, &offer.offer_id).is_empty());

    let id = sandbox();
    let mut request = node.boot_request(id);
    request.placement_operation_id = Some(operation);
    let created = node.engine().create_with_offer(request, operation).unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    actor.create_ended(&operation);
    let view = node.engine().ledger_view();
    assert!(view.offered.is_zero());
    assert!(view.admitting.is_zero());
    assert_eq!(view.committed, charge(&node));
    assert_eq!(actor.held(), (0, 0));
}

#[test]
fn a_create_whose_charge_is_not_its_offer_s_is_refused_and_the_room_goes_back() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe();
    let now = Instant::now();
    let operation = op();
    let mut request = ticket(&node, operation, 1);
    request.charge = Charge::new(1, 1_000, 512, 64, 0);
    let offer = offers(&actor.enqueue(request, now, 10).unwrap())
        .pop()
        .unwrap();
    actor.redeem(&claim(&offer), now).unwrap();
    let refused = node
        .engine()
        .create_with_offer(node.boot_request(sandbox()), operation)
        .unwrap_err();
    assert_eq!(
        refused.refusal().map(agentrun_launch::Refusal::code),
        Some(RefusalCode::InvalidRequest),
        "{refused}"
    );
    actor.create_ended(&operation);
    assert!(node.engine().ledger_view().offered.is_zero());
}

#[test]
fn an_offer_past_its_ttl_gives_its_room_back_and_its_ticket_waits_again() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe();
    let now = Instant::now();
    let operation = op();
    let first = offers(&actor.enqueue(ticket(&node, operation, 1), now, 10).unwrap())
        .pop()
        .unwrap();
    let later = now + Duration::from_secs(3);
    let again = offers(&actor.tick(later, 3_010));
    assert_eq!(again.len(), 1, "the ticket is offered again");
    assert!(again[0].fence > first.fence);
    assert_eq!(
        actor.redeem(&claim(&first), later).unwrap_err().code(),
        RefusalCode::OfferInvalidOrExpired
    );
    // The ticket's own TTL ends it.
    let events = actor.tick(now + Duration::from_secs(31), 31_010);
    assert!(events.iter().any(|event| matches!(
        event,
        ActorEvent::Ended {
            reason: TicketEnd::Expired,
            ..
        }
    )));
    assert_eq!(actor.held(), (0, 0));
    assert!(node.engine().ledger_view().offered.is_zero());
}

#[test]
fn a_rising_drain_evicts_every_ticket_and_offer() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe();
    let now = Instant::now();
    actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap();
    node.engine().hold_drain("maintenance").unwrap();
    let events = actor.tick(now, 10);
    assert!(events.iter().any(|event| matches!(
        event,
        ActorEvent::Ended {
            reason: TicketEnd::Draining,
            ..
        }
    )));
    assert_eq!(actor.held(), (0, 0));
    assert!(node.engine().ledger_view().offered.is_zero());
    assert_eq!(
        actor
            .enqueue(ticket(&node, op(), 1), now, 10)
            .unwrap_err()
            .code(),
        RefusalCode::NodeDraining
    );
}

#[test]
fn generations_order_the_tickets_of_one_operation() {
    let node = FakeNode::new();
    let actor = actor(&node);
    let now = Instant::now();
    let operation = op();
    actor.enqueue(ticket(&node, operation, 2), now, 10).unwrap();
    assert_eq!(
        actor
            .enqueue(ticket(&node, operation, 1), now, 10)
            .unwrap_err()
            .code(),
        RefusalCode::StaleGeneration
    );
    let again = actor.enqueue(ticket(&node, operation, 2), now, 10).unwrap();
    assert!(matches!(again[..], [ActorEvent::Queued { .. }]));
    let newer = actor.enqueue(ticket(&node, operation, 3), now, 10).unwrap();
    assert!(newer.iter().any(|event| matches!(
        event,
        ActorEvent::Ended {
            reason: TicketEnd::Superseded,
            ..
        }
    )));
    assert_eq!(actor.held(), (1, 0));
}

#[test]
fn a_head_that_does_not_fit_blocks_its_class_alone() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe();
    let now = Instant::now();
    let ceiling = node.engine().settings().ceiling;
    // A head that takes most of the node, then one that cannot fit beside it.
    let mut big = ticket(&node, op(), 1);
    big.charge = Charge::new(40, 1_000, 1_000, 1_000, 0);
    big.class = [9; 32];
    assert_eq!(offers(&actor.enqueue(big, now, 10).unwrap()).len(), 1);
    let mut blocked = ticket(&node, op(), 1);
    blocked.charge = Charge::new(30, 1_000, 1_000, 1_000, 0);
    blocked.class = [8; 32];
    blocked.arrival_ms = 2;
    assert!(offers(&actor.enqueue(blocked, now, 10).unwrap()).is_empty());
    let mut small = ticket(&node, op(), 1);
    small.arrival_ms = 3;
    assert_eq!(offers(&actor.enqueue(small, now, 10).unwrap()).len(), 1);
    assert!(
        node.engine()
            .ledger_view()
            .committed
            .checked_add(&node.engine().ledger_view().offered)
            .unwrap()
            .fits_within(&ceiling)
    );
}

#[test]
fn an_offer_of_warm_stock_holds_the_stock_for_its_take() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = sandbox();
    engine
        .build_warm(warm_request(node.boot_request(id), KEY))
        .unwrap();
    let actor = actor(&node);
    actor.subscribe();
    let now = Instant::now();
    let operation = op();
    let mut request = ticket(&node, operation, 1);
    request.warm_key = Some(KEY.to_owned());
    let offer = offers(&actor.enqueue(request, now, 10).unwrap())
        .pop()
        .unwrap();
    assert_eq!(offer.warm_sandbox, Some(id));
    assert!(
        engine.ledger_view().offered.is_zero(),
        "stock is charged already"
    );
    assert_eq!(
        engine.kill_warm(tenant(), id).unwrap(),
        crate::WarmKillOutcome::HeldForOffer
    );
    let redeemed = actor.redeem(&claim(&offer), now).unwrap();
    let taken = engine
        .take(crate::TakeRequest {
            operation_id: operation,
            target_instance: None,
            tenant: redeemed.tenant,
            key: KEY.to_owned(),
            offered: redeemed.warm_sandbox,
            budget: Duration::from_secs(5),
            lifecycle: crate::LifecyclePolicy::default(),
            labels: Default::default(),
            metadata: Default::default(),
            restart_application: false,
        })
        .unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), id);
    actor.create_ended(&operation);
    assert_eq!(actor.held(), (0, 0));
    let _ = OfferId::new_v7();
}

#[test]
fn the_tenant_s_ticket_places_are_bounded() {
    let node = FakeNode::new();
    let actor = PlacementActor::new(
        node.engine().clone(),
        ActorSettings {
            tickets_per_tenant: 2,
            ..ActorSettings::default()
        },
    );
    let now = Instant::now();
    actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap();
    actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap();
    assert_eq!(
        actor
            .enqueue(ticket(&node, op(), 1), now, 10)
            .unwrap_err()
            .code(),
        RefusalCode::NodeBusy
    );
}
