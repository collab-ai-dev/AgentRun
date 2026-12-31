#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agentrun_identity::{BackendId, OperationId, SandboxId, Uuid};
use agentrun_launch::{Charge, MemoryReading, RefusalCode};
use agentrun_node_store::NodeState;
use agentrun_placement_actor::{
    ActorEvent, ActorSettings, OfferClaim, OfferView, PlacementActor, TicketEnd,
};

use super::TicketRequest;
use crate::entry::warm::warm_request;
use crate::subsystems::TemplateHooks;
use crate::testing::{FakeDriver, FakeFault, FakeNode, mutation, sandbox, tenant};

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

fn actor(node: &FakeNode) -> PlacementActor<crate::Engine<FakeDriver>> {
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

/// A charge of `sandboxes` and little else.
fn small(sandboxes: u64) -> Charge {
    Charge::new(sandboxes, 1_000, 1_000, 1_000, 0)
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

/// A node with `guests` running and room for no other, whose killed VMMs exit when a test says so.
fn full_node(guests: usize) -> (FakeNode, Vec<(SandboxId, BackendId)>) {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.kill_exit_bound = Duration::from_millis(20);
    });
    let engine = node.engine();
    let running = (0..guests)
        .map(|_| {
            let id = node.create();
            node.host.inject(FakeFault::KillOutlived);
            (id, engine.get(id).unwrap().backend_id().unwrap())
        })
        .collect();
    let free = engine.ledger_view().free();
    engine
        .with_book(|book| book.reserve_offer(op(), free, Default::default()))
        .unwrap();
    (node, running)
}

#[test]
fn room_of_an_exiting_vmm_is_offered_when_it_exits() {
    let (node, running) = full_node(1);
    let engine = node.engine();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    assert!(offers(&actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap()).is_empty());
    engine.kill(running[0].0, mutation()).unwrap();
    engine.run_chores();
    assert!(!engine.ledger_view().exiting.is_zero());
    assert!(
        offers(&actor.run(now)).is_empty(),
        "the memory of a VMM that has not exited is offered"
    );
    let mut moves = engine.moves().subscribe();
    moves.mark_unchanged();
    node.host.crash(running[0].1, false);
    engine.run_chores();
    assert!(moves.has_changed().unwrap(), "the room that moved is told");
    assert_eq!(offers(&actor.run(now)).len(), 1);
}

/// Creates sent beside the deletes whose place they take, where the node has no other room: each
/// waits for a VMM's exit, and none is refused.
#[test]
fn replacements_beside_their_deletes_at_a_full_node_are_all_served() {
    const GUESTS: usize = 6;
    let (node, running) = full_node(GUESTS);
    let engine = node.engine();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let mut offered = Vec::new();
    std::thread::scope(|scope| {
        for (id, _) in &running {
            scope.spawn(|| engine.kill(*id, mutation()).unwrap());
        }
        for _ in 0..GUESTS {
            offered.extend(offers(
                &actor.enqueue(ticket(&node, op(), 1), now, 10).unwrap(),
            ));
        }
    });
    engine.run_chores();
    offered.extend(offers(&actor.run(now)));
    assert!(offered.is_empty(), "no VMM exited: {offered:?}");
    let mut served = 0;
    for (_, backend) in &running {
        node.host.crash(*backend, false);
        engine.run_chores();
        for offer in offers(&actor.run(now)) {
            let mut create = node.boot_request(sandbox());
            create.placement_operation_id = Some(offer.operation);
            let held = actor.redeem(&claim(&offer), now).unwrap();
            let created = engine.create(create).unwrap();
            assert_eq!(created.sandbox.state(), NodeState::Running);
            drop(held);
            served += 1;
        }
    }
    assert_eq!(served, GUESTS);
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
    let mut made = Vec::new();
    for _ in 0..4 {
        let mut request = ticket(&node, op(), 1);
        request.charge = small(1);
        made.extend(offers(&actor.enqueue(request, now, 10).unwrap()));
    }
    assert_eq!(made.len(), 2);
    let held = actor.held();
    assert_eq!(held, (4, 2));
    // A create that redeems its offer has the memory it was promised, whatever was read since;
    // the others are offered nothing more.
    engine.record_memory(&MemoryReading {
        total_bytes: 256 * GIB,
        available_bytes: kept,
        ..MemoryReading::default()
    });
    for offer in &made {
        drop(actor.redeem(&claim(offer), now).unwrap());
    }
    assert!(offers(&actor.run(now)).is_empty());
    assert_eq!(actor.held(), (2, 0));
    // The host's memory is back: whoever waited is offered it.
    engine.record_memory(&MemoryReading {
        total_bytes: 256 * GIB,
        available_bytes: kept + 8 * one,
        ..MemoryReading::default()
    });
    assert_eq!(offers(&actor.run(now)).len(), 2);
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
fn a_ticket_with_a_live_offer_takes_no_place_among_those_that_wait() {
    let node = FakeNode::new();
    let actor = PlacementActor::new(
        node.engine().clone(),
        ActorSettings {
            tickets: 1,
            tickets_per_scheduler: 1,
            tickets_per_tenant: 1,
            offers_per_turn: 1,
            offer_jitter: Duration::ZERO,
            ..ActorSettings::default()
        },
    );
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let queue = |request| actor.enqueue(request, now, 10);
    for offered in 1..=3 {
        let events = queue(ticket(&node, op(), 1)).unwrap();
        assert_eq!(offers(&events).len(), 1);
        assert_eq!(actor.held(), (offered, offered));
    }
    // Room for no other: the next one waits, in the one place there is.
    let mut large = ticket(&node, op(), 1);
    large.charge = node.engine().settings().ceiling;
    assert!(offers(&queue(large).unwrap()).is_empty());
    assert_eq!(
        queue(ticket(&node, op(), 1)).unwrap_err().code(),
        RefusalCode::NodeBusy
    );
    // The scheduler leaves: its offers go, and its tickets wait again.
    actor.unsubscribe(SCHEDULER, now);
    assert_eq!(actor.held(), (4, 0));
    assert_eq!(
        queue(ticket(&node, op(), 1)).unwrap_err().code(),
        RefusalCode::NodeBusy
    );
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

#[test]
fn a_ticket_takes_one_place_of_its_scheduler_and_its_tenant_and_gives_both_back() {
    let node = FakeNode::new();
    let actor = PlacementActor::new(
        node.engine().clone(),
        ActorSettings {
            tickets_per_scheduler: 1,
            tickets_per_tenant: 1,
            ticket_ttl: Duration::from_secs(1),
            offer_jitter: Duration::ZERO,
            ..ActorSettings::default()
        },
    );
    let other_tenant = agentrun_identity::TenantId::parse("t0a1b2c4").unwrap();
    let of = |operation, generation, scheduler: &str, tenant| {
        let mut request = ticket(&node, operation, generation);
        request.scheduler = scheduler.to_owned();
        request.tenant = tenant;
        request
    };
    let now = Instant::now();
    let refused = |request| actor.enqueue(request, now, 0).unwrap_err().code();
    let (a, b, c, d) = (op(), op(), op(), op());

    let first = of(a, 1, SCHEDULER, tenant());
    actor.enqueue(first.clone(), now, 0).unwrap();
    actor.enqueue(first, now, 0).unwrap();
    assert_eq!(actor.held(), (1, 0), "a repeat takes no second place");
    assert_eq!(
        refused(of(b, 1, SCHEDULER, other_tenant)),
        RefusalCode::NodeBusy,
        "the scheduler's place is taken"
    );
    assert_eq!(
        refused(of(b, 1, OTHER, tenant())),
        RefusalCode::NodeBusy,
        "the tenant's place is taken"
    );
    // The operation moves to another scheduler and tenant: both of its places move with it.
    actor
        .enqueue(of(a, 2, OTHER, other_tenant), now, 0)
        .unwrap();
    let second = of(b, 1, SCHEDULER, tenant());
    let id = second.ticket_id.clone();
    actor.enqueue(second, now, 0).unwrap();
    // A replacement that finds no place frees nobody's: B still holds its scheduler's.
    assert_eq!(
        refused(of(a, 3, SCHEDULER, other_tenant)),
        RefusalCode::NodeBusy
    );
    assert_eq!(
        refused(of(c, 1, SCHEDULER, tenant())),
        RefusalCode::NodeBusy
    );
    assert_eq!(actor.cancel(&b, &id).len(), 1);
    actor
        .enqueue(of(c, 1, SCHEDULER, tenant()), now, 0)
        .unwrap();
    assert_eq!(actor.held(), (2, 0));
    // Their time ends, and every place is free again.
    let later = now + Duration::from_secs(1);
    assert_eq!(ends(&actor.run(later)).len(), 2);
    assert_eq!(actor.held(), (0, 0));
    actor
        .enqueue(of(d, 1, SCHEDULER, tenant()), later, 1_000)
        .unwrap();
}

#[test]
fn a_head_that_waited_for_room_is_offered_it_when_it_frees() {
    let node = FakeNode::new();
    let engine = node.engine();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    // Every place but two is held.
    let free = engine.ledger_view().free();
    let (holder, all_but_two) = (
        op(),
        Charge::new(free.sandboxes() - 2, 1_000, 1_000, 1_000, 0),
    );
    engine
        .with_book(|book| book.reserve_offer(holder, all_but_two, Default::default()))
        .unwrap();
    let (large, little) = (op(), op());
    let mut request = ticket(&node, large, 1);
    request.charge = small(8);
    request.class = [8; 32];
    assert!(offers(&actor.enqueue(request, now, 10).unwrap()).is_empty());
    let mut request = ticket(&node, little, 1);
    request.charge = small(2);
    request.class = [2; 32];
    request.arrival_ms = 2;
    let made = offers(&actor.enqueue(request, now, 10).unwrap());
    assert_eq!(made.len(), 1, "the later one fits");
    assert_eq!(made[0].operation, little);
    engine.with_book(|book| book.release_offer(&holder));
    let made = offers(&actor.run(now));
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].operation, large);
}

#[test]
fn the_earliest_arrival_of_a_shape_is_offered_first_whenever_it_was_queued() {
    let node = FakeNode::new();
    let engine = node.engine();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let holder = op();
    let free = engine.ledger_view().free();
    engine
        .with_book(|book| book.reserve_offer(holder, free, Default::default()))
        .unwrap();
    let mut by_arrival = Vec::new();
    for arrival in [9, 2, 5] {
        let mut request = ticket(&node, op(), 1);
        request.arrival_ms = arrival;
        by_arrival.push((arrival, request.operation));
        actor.enqueue(request, now, 10).unwrap();
    }
    by_arrival.sort_unstable();
    engine.with_book(|book| book.release_offer(&holder));
    let made: Vec<OperationId> = offers(&actor.run(now))
        .into_iter()
        .map(|offer| offer.operation)
        .collect();
    let earliest: Vec<OperationId> = by_arrival.into_iter().map(|(_, op)| op).collect();
    assert_eq!(made, earliest);
}

#[test]
fn stock_an_offer_held_is_idle_again_once_the_offer_is_declined_or_past_its_time() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = sandbox();
    engine
        .build_warm(warm_request(node.boot_request(id), KEY))
        .unwrap();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let offered = |operation, now, now_ms| {
        let mut request = ticket(&node, operation, 1);
        request.warm_key = Some(KEY.to_owned());
        let offer = offers(&actor.enqueue(request, now, now_ms).unwrap())
            .pop()
            .unwrap();
        assert_eq!(offer.warm_sandbox, Some(id));
        offer
    };
    let first = offered(op(), now, 0);
    actor.decline(&first.operation, &first.offer_id);
    assert_eq!(actor.held(), (0, 0));
    // It is offered again, to another create, and that offer's time ends.
    let second = offered(op(), now, 0);
    let later = now + Duration::from_secs(2);
    assert!(
        actor.redeem_stock(&second.operation, &id, later).is_none(),
        "an offer past its time holds no stock for a take"
    );
    assert_eq!(ends(&actor.run(later)).len(), 1);
    let third = offered(op(), later, 2_000);
    assert_eq!(third.warm_sandbox, Some(id));
}

#[test]
fn a_ticket_that_lapsed_tells_its_holder_and_its_operation_may_wait_again() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let free = node.engine().ledger_view().free();
    node.engine()
        .with_book(|book| book.reserve_offer(op(), free, Default::default()))
        .unwrap();
    let operation = op();
    let mut request = ticket(&node, operation, 1);
    request.not_after_ms = Some(1_000);
    actor.enqueue(request, now, 0).unwrap();
    let events = actor.run(now + Duration::from_millis(1_001));
    let [
        ActorEvent::Ended {
            scheduler,
            operation: ended,
            reason: TicketEnd::Expired,
            ..
        },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!((scheduler.as_str(), *ended), (SCHEDULER, operation));
    assert_eq!(actor.held(), (0, 0));
    let mut again = ticket(&node, operation, 1);
    again.not_after_ms = Some(9_000);
    actor
        .enqueue(again, now + Duration::from_millis(1_001), 1_001)
        .unwrap();
    assert_eq!(actor.held(), (1, 0));
}

#[test]
fn a_ticket_the_node_could_never_serve_leaves_nothing_behind() {
    let node = FakeNode::new();
    let actor = actor(&node);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    let too_many = node.engine().settings().ceiling.sandboxes() + 1;
    let (revision, _, _) = actor.queue();
    for _ in 0..1_000 {
        let mut request = ticket(&node, op(), 1);
        request.charge = small(too_many);
        assert_eq!(
            actor.enqueue(request, now, 10).unwrap_err().code(),
            RefusalCode::StaticInfeasible
        );
    }
    assert_eq!(actor.queue(), (revision, 0, 0), "nothing is remembered");
}

/// A placement that stopped at a failed check starts nothing more: every scheduler hears it as it
/// hears of a drain, and none asks the node again.
#[test]
fn a_node_whose_placement_stopped_says_it_takes_no_create() {
    let node = FakeNode::new();
    let draining = |stopped| node.engine().node_standing(stopped).0.draining;
    assert!(!draining(false));
    assert!(draining(true));
    node.engine().hold_drain("maintenance").unwrap();
    assert!(draining(false));
}

/// Whichever of an offer and the end of its scheduler's channel comes first, the room is back
/// once both happened.
#[test]
fn a_scheduler_that_leaves_while_room_is_offered_keeps_none_of_it() {
    let node = FakeNode::new();
    let actor = actor(&node);
    let now = Instant::now();
    for _ in 0..200 {
        actor.subscribe(SCHEDULER);
        let operation = op();
        let request = ticket(&node, operation, 1);
        let id = request.ticket_id.clone();
        std::thread::scope(|scope| {
            scope.spawn(|| actor.enqueue(request, now, 10).unwrap());
            scope.spawn(|| actor.unsubscribe(SCHEDULER, now));
        });
        actor.run(now);
        assert_eq!(actor.held().1, 0, "no offer outlives the channel");
        assert!(node.engine().ledger_view().offered.is_zero());
        actor.cancel(&operation, &id);
        assert_eq!(actor.held(), (0, 0));
    }
}
