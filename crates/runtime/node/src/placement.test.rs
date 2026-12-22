#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agentrun_identity::{OperationId, Uuid};
use agentrun_launch::{Charge, MemoryReading, RefusalCode};
use agentrun_node_store::NodeState;

use super::{
    ActorEvent, ActorSettings, OfferClaim, OfferView, PlacementActor, TicketEnd, TicketRequest,
};
use crate::entry::warm::warm_request;
use crate::testing::{FakeDriver, FakeNode, sandbox, tenant};

const SCHEDULER: &str = "0190f5c2-0000-7000-8000-000000000001";
const OTHER: &str = "0190f5c2-0000-7000-8000-000000000002";
const KEY: &str = "boot:t0a1b2c3:none:2x2048:none.1:latency_sensitive:unlimited";

fn ticket(node: &FakeNode, operation: OperationId, generation: u64) -> TicketRequest {
    TicketRequest {
        ticket_id: Uuid::now_v7().to_string(),
        operation,
        scheduler: SCHEDULER.to_owned(),
        tenant: tenant(),
        charge: node.charge_of_boot(),
        guest_mib: 2_048,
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

/// The tickets that ended, and why.
fn ends(events: &[ActorEvent]) -> Vec<(OperationId, TicketEnd)> {
    events
        .iter()
        .filter_map(|event| match event {
            ActorEvent::Ended {
                operation, reason, ..
            } => Some((*operation, *reason)),
            _ => None,
        })
        .collect()
}

/// A charge of `vcpus` and little else.
fn small(vcpus: u64) -> Charge {
    Charge::new(vcpus, 1_000, 1_000, 1_000, 0)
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
fn an_offer_waits_for_its_scheduler_s_channel() {
    let node = FakeNode::new();
    let actor = actor(&node);
    // Another scheduler's channel receives none of this one's offers.
    actor.subscribe(OTHER);
    let now = Instant::now();
    let events = actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap();
    assert!(matches!(events[..], [ActorEvent::Queued { .. }]));
    assert!(offers(&actor.run(now)).is_empty());
    assert!(node.engine().ledger_view().offered.is_zero());
    actor.subscribe(SCHEDULER);
    let offered = offers(&actor.run(now));
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].remaining_ttl, Duration::from_secs(2));
    assert_eq!(node.engine().ledger_view().offered, node.charge_of_boot());
}

#[test]
fn a_scheduler_that_left_keeps_no_room_and_its_tickets_wait_an_offer_s_ttl() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    actor.subscribe(OTHER);
    let now = Instant::now();
    let operation = op();
    let first = offers(&actor.enqueue(ticket(&node, operation, 1), now, 10).unwrap())
        .pop()
        .unwrap();
    let mut kept = ticket(&node, op(), 1);
    kept.scheduler = OTHER.to_owned();
    assert_eq!(offers(&actor.enqueue(kept, now, 10).unwrap()).len(), 1);
    // A second channel of the scheduler keeps it attached.
    actor.subscribe(SCHEDULER);
    actor.unsubscribe(SCHEDULER, now);
    assert_eq!(actor.held(), (2, 2));
    actor.unsubscribe(SCHEDULER, now);
    assert_eq!(actor.held(), (2, 1), "only its own offer went");
    assert_eq!(node.engine().ledger_view().offered, node.charge_of_boot());
    assert!(actor.redeem(&claim(&first), now).is_err());
    // It is back in time: its ticket is offered room again, under a new fence.
    actor.subscribe(SCHEDULER);
    let again = offers(&actor.run(now + Duration::from_secs(1)));
    assert_eq!(again.len(), 1);
    assert!(again[0].fence > first.fence);
    // It leaves for good: its ticket ends, and no other scheduler's does.
    let left = now + Duration::from_millis(1_100);
    actor.unsubscribe(SCHEDULER, left);
    assert!(ends(&actor.run(left + Duration::from_millis(800))).is_empty());
    let over = ends(&actor.run(left + Duration::from_secs(2)));
    assert!(over.contains(&(operation, TicketEnd::Expired)), "{over:?}");
}

#[test]
fn a_create_redeems_its_offer_and_the_room_becomes_its_charge() {
    let node = FakeNode::new();
    let engine = node.engine();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let operation = op();
    let queued = ticket(&node, operation, 1);
    let ticket_id = queued.ticket_id.clone();
    let offer = offers(&actor.enqueue(queued, now, 10).unwrap())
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
    let before = engine.capacity_revision();
    let accepted = actor.redeem(&claim(&offer), now).unwrap();
    // The room is a tenant's from now on, which schedulers are told under a new revision.
    assert!(accepted.revision() > before);
    let view = engine.ledger_view();
    assert!(view.offered.is_zero());
    assert_eq!(view.accepted, node.charge_of_boot());
    // The ticket is done: a second redeem is refused, and no word about it reaches the create.
    assert_eq!(actor.held(), (0, 0));
    assert!(actor.redeem(&claim(&offer), now).is_err());
    assert!(actor.decline(&operation, &offer.offer_id).is_empty());
    assert!(actor.cancel(&operation, &ticket_id).is_empty());
    assert_eq!(engine.ledger_view().accepted, node.charge_of_boot());

    let mut request = node.boot_request(sandbox());
    request.placement_operation_id = Some(operation);
    let created = engine.create(request).unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    drop(accepted);
    let view = engine.ledger_view();
    assert!(view.offered.is_zero() && view.admitting.is_zero() && view.accepted.is_zero());
    assert_eq!(view.committed, node.charge_of_boot());
}

#[test]
fn a_create_charged_more_than_its_offer_held_is_checked_for_the_rest() {
    let node = FakeNode::new();
    let engine = node.engine();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let redeem = |vcpus: u64| {
        let operation = op();
        let mut request = ticket(&node, operation, 1);
        request.charge = Charge::new(vcpus, 1_000, 512, 64, 0);
        let offer = offers(&actor.enqueue(request, now, 10).unwrap())
            .pop()
            .unwrap();
        let mut create = node.boot_request(sandbox());
        create.placement_operation_id = Some(operation);
        (actor.redeem(&claim(&offer), now).unwrap(), create)
    };
    let (held, create) = redeem(1);
    let created = engine.create(create).unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    drop(held);
    assert_eq!(engine.ledger_view().used(), Some(node.charge_of_boot()));
    // With no room for the rest it is refused, and what its offer held goes back.
    let (held, create) = redeem(1);
    let free = engine.ledger_view().free();
    engine
        .with_book(|book| book.reserve_offer(op(), free, Default::default()))
        .unwrap();
    let refused = engine.create(create).unwrap_err();
    assert_eq!(
        refused.refusal().map(agentrun_launch::Refusal::code),
        Some(RefusalCode::CapacityUnavailable),
        "{refused}"
    );
    drop(held);
    let view = engine.ledger_view();
    assert_eq!(view.held(), Some(node.charge_of_boot()));
}

#[test]
fn an_offer_past_its_ttl_ends_with_its_ticket() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let operation = op();
    let first = offers(&actor.enqueue(ticket(&node, operation, 1), now, 10).unwrap())
        .pop()
        .unwrap();
    let later = now + Duration::from_secs(2);
    assert_eq!(
        actor.redeem(&claim(&first), later).unwrap_err().code(),
        RefusalCode::OfferInvalidOrExpired
    );
    let events = actor.run(later);
    assert_eq!(ends(&events), [(operation, TicketEnd::Expired)]);
    assert!(
        offers(&events).is_empty(),
        "nothing is offered to it unasked"
    );
    assert_eq!(actor.held(), (0, 0));
    assert!(node.engine().ledger_view().offered.is_zero());
    // The same generation may wait here again.
    let again = offers(
        &actor
            .enqueue(ticket(&node, operation, 1), later, 2_010)
            .unwrap(),
    );
    assert!(again[0].fence > first.fence);
}

#[test]
fn a_ticket_never_outlives_its_ttl_or_its_not_after() {
    let node = FakeNode::new();
    let actor = actor(&node);
    let now = Instant::now();
    actor.subscribe(SCHEDULER);
    // Nothing fits, so both wait.
    let free = node.engine().ledger_view().free();
    node.engine()
        .with_book(|book| book.reserve_offer(op(), free, Default::default()))
        .unwrap();
    let (short, long) = (op(), op());
    let mut request = ticket(&node, short, 1);
    request.not_after_ms = Some(5_000);
    actor.enqueue(request, now, 0).unwrap();
    actor.enqueue(ticket(&node, long, 1), now, 0).unwrap();
    assert!(ends(&actor.run(now + Duration::from_millis(4_999))).is_empty());
    assert_eq!(
        ends(&actor.run(now + Duration::from_secs(5))),
        [(short, TicketEnd::Expired)]
    );
    assert_eq!(
        ends(&actor.run(now + Duration::from_secs(30))),
        [(long, TicketEnd::Expired)]
    );
}

#[test]
fn room_that_frees_is_offered_with_no_tick() {
    let node = FakeNode::new();
    let engine = node.engine();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let blocker = op();
    let free = engine.ledger_view().free();
    engine
        .with_book(|book| book.reserve_offer(blocker, free, Default::default()))
        .unwrap();
    assert!(offers(&actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap()).is_empty());
    let mut moves = engine.moves().subscribe();
    engine.with_book(|book| book.release_offer(&blocker));
    assert!(moves.has_changed().unwrap(), "the room that moved is told");
    moves.mark_unchanged();
    assert_eq!(offers(&actor.run(now)).len(), 1);
    // The offer moved the room too; the turn after it finds nothing and tells nothing.
    assert!(moves.has_changed().unwrap());
    moves.mark_unchanged();
    assert!(actor.run(now).is_empty());
    assert!(!moves.has_changed().unwrap());
}

#[test]
fn a_turn_makes_a_bounded_number_of_offers_and_calls_the_next() {
    let node = FakeNode::new();
    let actor = PlacementActor::new(
        node.engine().clone(),
        ActorSettings {
            offers_per_turn: 2,
            ..ActorSettings::default()
        },
    );
    let now = Instant::now();
    for _ in 0..5 {
        let mut request = ticket(&node, op(), 1);
        request.charge = small(1);
        actor.enqueue(request, now, 10).unwrap();
    }
    actor.subscribe(SCHEDULER);
    let mut moves = node.engine().moves().subscribe();
    let mut made = Vec::new();
    loop {
        moves.mark_unchanged();
        made.push(offers(&actor.run(now)).len());
        if !moves.has_changed().unwrap() {
            break;
        }
    }
    assert_eq!(made, [2, 2, 1, 0]);
}

#[test]
fn no_more_is_offered_than_the_host_s_memory_holds() {
    const GIB: u64 = 1 << 30;
    let node = FakeNode::new();
    let engine = node.engine();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let one = engine.start_reservation(2_048);
    // Room for two guests beyond the memory the host keeps.
    let kept = engine.settings().host_memory.min_available_mib << 20;
    engine.record_memory(&MemoryReading {
        total_bytes: 256 * GIB,
        available_bytes: kept + 2 * one + one / 2,
        ..MemoryReading::default()
    });
    let mut made = 0;
    for _ in 0..4 {
        let mut request = ticket(&node, op(), 1);
        request.charge = small(1);
        made += offers(&actor.enqueue(request, now, 10).unwrap()).len();
    }
    assert_eq!(made, 2);
    // A create that redeems its offer keeps the memory it was promised.
    let held = actor.held();
    assert_eq!(held, (4, 2));
}

#[test]
fn a_rising_drain_evicts_every_ticket_and_offer() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap();
    node.engine().hold_drain("maintenance").unwrap();
    let events = actor.run(now);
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
    let actor = PlacementActor::new(
        node.engine().clone(),
        ActorSettings {
            tickets_per_tenant: 2,
            ..ActorSettings::default()
        },
    );
    let now = Instant::now();
    let operation = op();
    let held = ticket(&node, operation, 2);
    actor.enqueue(held.clone(), now, 10).unwrap();
    let refused = |request| actor.enqueue(request, now, 10).unwrap_err().code();
    assert_eq!(
        refused(ticket(&node, operation, 1)),
        RefusalCode::StaleGeneration
    );
    // The same ticket is acknowledged again and keeps its one place; another one of the same
    // generation is no copy of it.
    let again = actor.enqueue(held, now, 10).unwrap();
    assert!(matches!(again[..], [ActorEvent::Queued { .. }]));
    assert_eq!(actor.held(), (1, 0));
    assert_eq!(
        refused(ticket(&node, operation, 2)),
        RefusalCode::DuplicateConflict
    );
    // One of a higher generation that has no place leaves the one that waits.
    actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap();
    let mut elsewhere = ticket(&node, operation, 3);
    elsewhere.charge = Charge::new(u64::MAX, 1, 1, 1, 0);
    assert_eq!(refused(elsewhere), RefusalCode::StaticInfeasible);
    assert_eq!(actor.held(), (2, 0));
    // It takes the place of the one it replaces, though the tenant's places are all taken.
    let newer = actor.enqueue(ticket(&node, operation, 3), now, 10).unwrap();
    assert_eq!(ends(&newer), [(operation, TicketEnd::Superseded)]);
    assert_eq!(actor.held(), (2, 0));
}

#[test]
fn a_head_that_does_not_fit_blocks_its_class_alone() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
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
    actor.subscribe(SCHEDULER);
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
    // A create finds no room in it, and leaves it to the take.
    assert_eq!(
        actor.redeem(&claim(&offer), now).unwrap_err().code(),
        RefusalCode::OfferInvalidOrExpired
    );
    let held = actor.redeem_stock(&operation, &id, now).unwrap();
    assert_eq!(actor.held(), (0, 0));
    // Until its take is decided nobody else takes it.
    assert_eq!(
        engine.kill_warm(tenant(), id).unwrap(),
        crate::WarmKillOutcome::HeldForOffer
    );
    let taken = engine
        .take(crate::TakeRequest {
            operation_id: operation,
            target_instance: None,
            tenant: tenant(),
            key: KEY.to_owned(),
            offered: Some(id),
            budget: Duration::from_secs(5),
            lifecycle: crate::LifecyclePolicy::default(),
            labels: Default::default(),
            metadata: Default::default(),
            restart_application: false,
        })
        .unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), id);
    drop(held);
    assert_eq!(engine.warm_index().offer_sandbox(&operation), None);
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

#[test]
fn an_offer_s_ttl_differs_by_its_operation() {
    let settings = ActorSettings::default();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..64 {
        let operation = op();
        let ttl = super::offer_ttl(&settings, &operation);
        assert!((1_800..=2_200).contains(&ttl.as_millis()));
        assert_eq!(super::offer_ttl(&settings, &operation), ttl);
        seen.insert(ttl);
    }
    assert!(seen.len() > 32);
}

#[test]
fn a_ceiling_below_what_the_node_holds_is_no_fault() {
    let mut node = FakeNode::new();
    let mut request = node.boot_request(sandbox());
    request.placement_operation_id = Some(op());
    node.engine().create(request).unwrap();
    node.settings.ceiling = Charge::new(1, 1_000, 512, 64, 0);
    node.restart();
    assert!(!node.engine().ledger_view().held_and_offered_fit());
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    assert!(actor.run(Instant::now()).is_empty());
    assert!(!actor.stopped());
}
