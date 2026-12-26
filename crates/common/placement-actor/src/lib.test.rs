use std::sync::Arc;

use agentrun_identity::Uuid;

use super::*;

/// A node with places for sandboxes and idle stock, and nothing else.
#[derive(Debug, Default)]
struct Book {
    places: u64,
    offered: BTreeMap<OperationId, u64>,
    accepted: u64,
    /// Idle sandboxes by their key, and the operation that holds one.
    stock: Vec<(String, SandboxId, Option<OperationId>)>,
    drains: bool,
    oversold: bool,
    ids: u8,
}

#[derive(Clone, Debug, Default)]
struct Node(Arc<Mutex<Book>>);

impl Node {
    fn with(places: u64) -> Self {
        let node = Node::default();
        node.0.lock().places = places;
        node
    }

    fn left(&self) -> u64 {
        let book = self.0.lock();
        book.places
            .saturating_sub(book.accepted + book.offered.values().sum::<u64>())
    }
}

impl PlacementRoom for Node {
    type Charge = u64;
    type Refusal = Option<Refused>;
    type Accepted = ();
    type Stock = ();

    fn refuse(&self, why: Refused) -> Option<Refused> {
        Some(why)
    }

    fn offer_id(&self) -> OfferId {
        let mut book = self.0.lock();
        book.ids += 1;
        OfferId::from_uuid(Uuid::from_bytes([book.ids; 16]))
    }

    fn capacity_revision(&self) -> u64 {
        7
    }

    fn moved(&self) {}

    fn drains(&self) -> bool {
        self.0.lock().drains
    }

    fn fits_empty(&self, charge: &u64) -> Result<(), Option<Refused>> {
        (*charge <= self.0.lock().places).then_some(()).ok_or(None)
    }

    fn free(&self) -> u64 {
        self.left()
    }

    fn rest(free: &u64, charge: &u64) -> Option<u64> {
        free.checked_sub(*charge)
    }

    fn adds_up(&self) -> Result<(), String> {
        if self.0.lock().oversold {
            return Err("too much".to_owned());
        }
        Ok(())
    }

    fn pressure(&self) -> Result<PressureLevel, Option<Refused>> {
        Ok(PressureLevel::Normal)
    }

    fn check_offer(&self, _: PressureLevel, _: u64, _: u64) -> Result<(), Option<Refused>> {
        Ok(())
    }

    fn start_reservation(&self, _: u64) -> u64 {
        0
    }

    fn reserve_offer(&self, operation: OperationId, room: u64) -> Result<(), Option<Refused>> {
        self.0.lock().offered.insert(operation, room);
        Ok(())
    }

    fn release_offer(&self, operation: &OperationId) {
        self.0.lock().offered.remove(operation);
    }

    fn accept_offer(
        &self,
        operation: OperationId,
        _: TenantId,
        _: u64,
    ) -> Result<(), Option<Refused>> {
        let mut book = self.0.lock();
        let room = book.offered.remove(&operation).ok_or(None)?;
        book.accepted += room;
        Ok(())
    }

    fn hold_stock(&self, _: TenantId, key: &str, operation: OperationId) -> Option<SandboxId> {
        let mut book = self.0.lock();
        let held = book
            .stock
            .iter_mut()
            .find(|(of, _, holder)| of == key && holder.is_none())?;
        held.2 = Some(operation);
        Some(held.1)
    }

    fn release_stock(&self, operation: &OperationId) {
        for held in &mut self.0.lock().stock {
            if held.2 == Some(*operation) {
                held.2 = None;
            }
        }
    }

    fn held_stock(&self, _: OperationId) {}
}

const SCHEDULER: &str = "one";

fn op(n: u8) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([n; 16]))
}

fn tenant() -> TenantId {
    TenantId::from_value(77).unwrap()
}

fn sandbox(n: u128) -> SandboxId {
    SandboxId::new(
        tenant(),
        n,
        agentrun_identity::NodeTag::from_value(1).unwrap(),
    )
}

/// The ticket of operation `n`, which came `n` ms after the others.
fn ticket(n: u8, charge: u64, key: Option<&str>) -> TicketRequest<u64> {
    TicketRequest {
        ticket_id: format!("ticket-{n}"),
        operation: op(n),
        scheduler: SCHEDULER.to_owned(),
        tenant: tenant(),
        charge,
        guest_mib: 1,
        class: [u8::try_from(charge).unwrap(); 32],
        warm_key: key.map(str::to_owned),
        generation: 1,
        not_after_ms: None,
        arrival_ms: u64::from(n),
    }
}

fn actor(node: &Node) -> PlacementActor<Node> {
    let actor = PlacementActor::new(node.clone(), ActorSettings::default());
    actor.subscribe(SCHEDULER);
    actor
}

/// The operations offered something, with the stock each offer holds.
fn offered(events: &[ActorEvent]) -> Vec<(OperationId, Option<SandboxId>)> {
    events
        .iter()
        .filter_map(|event| match event {
            ActorEvent::Offered { offer, .. } => Some((offer.operation, offer.warm_sandbox)),
            _ => None,
        })
        .collect()
}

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

#[test]
fn stock_serves_the_earliest_ticket_of_its_key_whatever_waits_before_it() {
    let node = Node::with(4);
    node.0.lock().accepted = 4;
    let actor = actor(&node);
    let now = Instant::now();
    // All of one class, and no room: another key's ticket is first, and one with no key.
    for request in [
        ticket(1, 2, Some("other")),
        ticket(2, 2, None),
        ticket(3, 2, Some("mine")),
        ticket(4, 2, Some("mine")),
    ] {
        assert!(offered(&actor.enqueue(request, now, 10).unwrap()).is_empty());
    }
    node.0
        .lock()
        .stock
        .push(("mine".to_owned(), sandbox(9), None));
    assert_eq!(offered(&actor.run(now)), [(op(3), Some(sandbox(9)))]);
    // Its room goes to the first of the class as before.
    node.0.lock().accepted = 2;
    assert_eq!(offered(&actor.run(now)), [(op(1), None)]);
    // The hold ends with the offer, and the next ticket of the key gets the stock.
    let ended = actor.cancel(&op(3), "ticket-3");
    assert_eq!(ends(&ended), [(op(3), TicketEnd::Cancelled)]);
    assert_eq!(offered(&actor.run(now)), [(op(4), Some(sandbox(9)))]);
    assert!(actor.redeem_stock(&op(4), &sandbox(9), now).is_some());
}

#[test]
fn a_turn_makes_no_more_offers_than_it_may_with_stock_and_room_together() {
    let node = Node::with(100);
    let bounds = ActorSettings {
        offers_per_turn: 3,
        ..ActorSettings::default()
    };
    node.0.lock().accepted = 100;
    let actor = PlacementActor::new(node.clone(), bounds);
    actor.subscribe(SCHEDULER);
    let now = Instant::now();
    for n in 1..=6 {
        let key = (n > 4).then_some("mine");
        actor.enqueue(ticket(n, 1, key), now, 10).unwrap();
    }
    {
        let mut book = node.0.lock();
        book.accepted = 0;
        book.stock = vec![
            ("mine".to_owned(), sandbox(8), None),
            ("mine".to_owned(), sandbox(9), None),
        ];
    }
    let first = [
        (op(5), Some(sandbox(8))),
        (op(6), Some(sandbox(9))),
        (op(1), None),
    ];
    assert_eq!(offered(&actor.run(now)), first);
    let then = [(op(2), None), (op(3), None), (op(4), None)];
    assert_eq!(offered(&actor.run(now)), then);
}

#[test]
fn an_offer_nobody_redeems_ends_with_its_ticket_and_its_room_goes_to_the_next() {
    let node = Node::with(1);
    let actor = actor(&node);
    let now = Instant::now();
    let first = actor.enqueue(ticket(1, 1, None), now, 10).unwrap();
    assert_eq!(offered(&first), [(op(1), None)]);
    let second = actor.enqueue(ticket(2, 1, None), now, 10).unwrap();
    assert!(offered(&second).is_empty());
    let bounds = ActorSettings::default();
    let over = now + bounds.offer_ttl + bounds.offer_jitter;
    let events = actor.run(over);
    assert_eq!(ends(&events), [(op(1), TicketEnd::Expired)]);
    assert_eq!(offered(&events), [(op(2), None)]);
    assert_eq!(node.left(), 0);
}

/// A replica that died with the oldest tickets would keep room from the replicas that live for as
/// long as its tickets last.
#[test]
fn room_goes_past_the_tickets_of_a_replica_that_left() {
    let node = Node::with(1);
    let actor = actor(&node);
    actor.subscribe("two");
    let now = Instant::now();
    for n in 1..=3 {
        actor.enqueue(ticket(n, 1, None), now, 10).unwrap();
    }
    for n in 4..=5 {
        let of_another = TicketRequest {
            scheduler: "two".to_owned(),
            ..ticket(n, 1, None)
        };
        assert!(offered(&actor.enqueue(of_another, now, 10).unwrap()).is_empty());
    }
    actor.unsubscribe(SCHEDULER, now);
    assert_eq!(offered(&actor.run(now)), [(op(4), None)]);
    // Nor does room that frees later wait for it.
    node.0.lock().places = 2;
    assert_eq!(offered(&actor.run(now)), [(op(5), None)]);
    let gone = actor.run(now + ActorSettings::default().offer_ttl);
    let expired: Vec<_> = ends(&gone).into_iter().take(3).collect();
    assert_eq!(expired, [1, 2, 3].map(|n| (op(n), TicketEnd::Expired)));
}

#[test]
fn what_ends_in_one_turn_is_told_in_the_order_it_arrived() {
    let node = Node::with(1);
    node.0.lock().accepted = 1;
    let actor = actor(&node);
    let now = Instant::now();
    for n in [40, 7, 23, 99, 3, 61] {
        actor.enqueue(ticket(n, 1, None), now, 200).unwrap();
    }
    node.0.lock().drains = true;
    let told: Vec<OperationId> = ends(&actor.run(now)).iter().map(|(of, _)| *of).collect();
    assert_eq!(told, [3, 7, 23, 40, 61, 99].map(op));
}

#[test]
fn an_actor_whose_room_does_not_add_up_stops_and_refuses() {
    let node = Node::with(2);
    let actor = actor(&node);
    let now = Instant::now();
    actor.enqueue(ticket(1, 1, None), now, 10).unwrap();
    node.0.lock().oversold = true;
    actor.run(now);
    assert!(actor.stopped());
    assert_eq!(actor.held(), (0, 0));
    assert_eq!(node.left(), 2, "the offer's room went back");
    let refused = actor.enqueue(ticket(2, 1, None), now, 10).unwrap_err();
    assert_eq!(refused, Some(Refused::Stopped));
}

#[test]
fn each_refusal_names_its_code_and_only_a_full_queue_says_when_to_ask_again() {
    let of = |whose| Refused::Full(whose);
    let all = [
        (Refused::Stopped, "node_draining"),
        (Refused::Draining, "node_draining"),
        (Refused::DeadlinePassed, "request_deadline_exceeded"),
        (Refused::StaleGeneration, "stale_generation"),
        (Refused::OtherTicket, "duplicate_conflict"),
        (of(Places::Node), "node_busy"),
        (of(Places::Scheduler), "node_busy"),
        (of(Places::Tenant), "node_busy"),
        (of(Places::Classes), "node_busy"),
        (Refused::NoLiveOffer, "offer_invalid_or_expired"),
        (Refused::OtherRequest, "invalid_request"),
    ];
    for (refused, code) in all {
        assert_eq!(refused.code().as_str(), code, "{refused:?}");
        assert_eq!(
            refused.retry_after_ms().is_some(),
            code == "node_busy",
            "{refused:?}"
        );
    }
}

#[test]
fn an_offer_s_ttl_differs_by_its_operation() {
    let settings = ActorSettings::default();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..64 {
        let operation = OperationId::from_uuid(Uuid::now_v7());
        let ttl = super::offer_ttl(&settings, &operation);
        assert!((1_800..=2_200).contains(&ttl.as_millis()));
        assert_eq!(super::offer_ttl(&settings, &operation), ttl);
        seen.insert(ttl);
    }
    assert!(seen.len() > 32);
}
