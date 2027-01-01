use agentrun_identity::{NodeTag, Uuid};
use agentrun_scheduling::{Pressure, Share, WarmKeyText};

use std::collections::VecDeque;

use super::*;
use crate::error::TimeoutSnafu;
use crate::testkit::{self, open_view, tenant};
use agentrun_fact_wire::FactPayload;

fn scheduler() -> SchedulerInstanceId {
    SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap()
}

fn operation(n: u8) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([n; 16]))
}

fn request(n: u8, memory: u64) -> PlaceRequest {
    PlaceRequest {
        operation: operation(n),
        tenant: tenant(0),
        arrival: UnixMs(0),
        not_after: UnixMs(60_000),
        queue_until: UnixMs(u64::MAX),
        request: ResourceVector::of(&[("memory", memory), ("sandbox", 1)]).unwrap(),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        workload: b"{}".to_vec(),
        kind: CreateKind::Create { stock: None },
    }
}

struct Harness {
    engine: PlacementEngine,
    view: testkit::FedView,
    board: FaultBoard,
    claims: InFlightClaims,
    takes: TakeBoard,
}

impl Harness {
    fn new(nodes: usize) -> Self {
        Self::with(nodes, PlacementSettings::default())
    }

    fn with(nodes: usize, settings: PlacementSettings) -> Self {
        Harness {
            engine: PlacementEngine::new(settings, scheduler(), DomainId::default_domain())
                .unwrap(),
            view: open_view(nodes, 0, UnixMs(0)),
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            takes: TakeBoard::new(),
        }
    }

    fn round(&mut self, now: u64) -> Vec<Effect> {
        let mut ctx = Context {
            view: &mut self.view,
            board: &self.board,
            claims: &self.claims,
            takes: &self.takes,
        };
        self.engine.round(&mut ctx, UnixMs(now)).unwrap();
        self.engine.take_chosen(&mut ctx, UnixMs(now))
    }

    /// The sandbox an attempt of `op` names at `node`.
    fn derived(&self, op: OperationId, node: &NodeKey) -> SandboxId {
        let tag = self
            .view
            .inventory(node)
            .map_or(sandbox().tag(), |inventory| inventory.tag);
        SandboxId::create_attempt(tenant(0), op, node.incarnation, tag)
    }

    /// `reply` as the node at `node` gives it: [`sandbox`] stands for the one it was asked for.
    fn own(&self, node: &NodeKey, reply: &mut wire::CreateReply) {
        let Ok(operation) = convert::reply_operation(reply) else {
            return;
        };
        let Some(
            wire::create_reply::Outcome::Ready(accepted)
            | wire::create_reply::Outcome::Creating(accepted),
        ) = &mut reply.outcome
        else {
            return;
        };
        if accepted.sandbox_id == sandbox().to_string() {
            accepted.sandbox_id = self.derived(operation, node).to_string();
        }
    }

    fn result(&mut self, mut result: DispatchResult, now: u64) -> Vec<Effect> {
        match &mut result {
            DispatchResult::Direct {
                node,
                outcome: CallOutcome::Answered(reply),
                ..
            }
            | DispatchResult::Tickets {
                outcome: TicketsOutcome::Committed { node, reply, .. },
                ..
            } => self.own(node, reply),
            DispatchResult::Tickets {
                outcome:
                    TicketsOutcome::Redeemed {
                        offer,
                        outcome: CallOutcome::Answered(reply),
                        ..
                    },
                ..
            } => self.own(&offer.node, reply),
            _ => {}
        }
        let mut ctx = Context {
            view: &mut self.view,
            board: &self.board,
            claims: &self.claims,
            takes: &self.takes,
        };
        self.engine.apply_result(result, &mut ctx, UnixMs(now));
        self.engine.take_chosen(&mut ctx, UnixMs(now))
    }

    fn event(&mut self, mut event: NodeEvent, now: u64) -> Vec<Effect> {
        match &mut event {
            NodeEvent::Settled { node, reply }
            | NodeEvent::Query {
                node,
                answer: Ok(Some(reply)),
                ..
            } => self.own(node, reply),
            _ => {}
        }
        let mut ctx = Context {
            view: &mut self.view,
            board: &self.board,
            claims: &self.claims,
            takes: &self.takes,
        };
        self.engine.apply_event(event, &mut ctx, UnixMs(now));
        self.engine.take_chosen(&mut ctx, UnixMs(now))
    }

    /// How many refusals of `node` the next round's list carries.
    fn remembered(&mut self, node: &NodeKey) -> usize {
        self.view
            .nodes()
            .iter()
            .find(|listed| listed.key == *node)
            .map_or(0, |listed| listed.refusals.len())
    }

    /// Refreshes every node with a beat at `now`.
    fn beat(&mut self, now: u64) {
        let keys: Vec<NodeKey> = self.view.attached().cloned().collect();
        for key in keys {
            self.view.heard(&key, UnixMs(now));
        }
    }
}

/// Stands for the sandbox a node was asked for.
fn sandbox() -> SandboxId {
    SandboxId::new(tenant(0), 7, NodeTag::parse("node0001").unwrap())
}

fn accepted(op: OperationId, ready: bool, revision: u64) -> wire::CreateReply {
    let accepted = wire::CreateAccepted {
        node_operation_id: "n".to_owned(),
        capacity_revision: revision,
        served_from: wire::ServedFrom::Template as i32,
        sandbox_id: sandbox().to_string(),
        record: b"{}".to_vec(),
    };
    wire::CreateReply {
        operation_id: op.to_string(),
        outcome: Some(if ready {
            wire::create_reply::Outcome::Ready(accepted)
        } else {
            wire::create_reply::Outcome::Creating(accepted)
        }),
    }
}

fn rejected(op: OperationId, code: RejectionCode) -> wire::CreateReply {
    rejected_in(op, code, RejectionPhase::DirectCreate, "")
}

fn rejected_in(
    op: OperationId,
    code: RejectionCode,
    phase: RejectionPhase,
    detail: &str,
) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: op.to_string(),
        outcome: Some(wire::create_reply::Outcome::Rejected(wire::Rejection {
            operation_id: op.to_string(),
            code: convert::wire_rejection_code(code),
            phase: convert::wire_phase(phase),
            detail: detail.to_owned(),
            ..wire::Rejection::default()
        })),
    }
}

fn failed(op: OperationId, class: wire::FailureClass) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: op.to_string(),
        outcome: Some(wire::create_reply::Outcome::Failed(wire::CreateFailed {
            class: class as i32,
            code: wire::NodeErrorCode::VmmFailed as i32,
            ..wire::CreateFailed::default()
        })),
    }
}

/// A node's failure after admission with `code`, of class `class`.
fn failed_with(
    op: OperationId,
    class: wire::FailureClass,
    code: wire::NodeErrorCode,
) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: op.to_string(),
        outcome: Some(wire::create_reply::Outcome::Failed(wire::CreateFailed {
            class: class as i32,
            code: code as i32,
            detail: "no egress worker version is active".to_owned(),
            ..wire::CreateFailed::default()
        })),
    }
}

/// What a subscriber wrote.
#[derive(Clone, Default)]
struct Captured(Arc<parking_lot::Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn try_create(effects: &[Effect]) -> (OperationId, u64, NodeKey, wire::TryCreateRequest) {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::TryCreate {
                operation,
                dispatch,
                node,
                request,
            } => Some((*operation, *dispatch, node.clone(), (**request).clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no direct create in {effects:?}"))
}

fn settled(effects: &[Effect]) -> Option<&Outcome> {
    effects.iter().find_map(|effect| match effect {
        Effect::Settle { outcome, .. } => Some(outcome),
        _ => None,
    })
}

/// Why the settled operation was not placed, with no attempt ledger.
fn refused(effects: &[Effect]) -> Option<std::result::Result<&Placed, &Reason>> {
    settled(effects).map(|outcome| outcome.as_ref().map_err(|why| &why.reason))
}

/// The attempt ledger of the settled operation.
fn ledger(effects: &[Effect]) -> Vec<NodeKey> {
    match settled(effects) {
        Some(Err(why)) => why.attempts.clone(),
        _ => Vec::new(),
    }
}

fn answered(
    op: OperationId,
    dispatch: u64,
    node: NodeKey,
    reply: wire::CreateReply,
) -> DispatchResult {
    DispatchResult::Direct {
        operation: op,
        dispatch,
        node,
        outcome: CallOutcome::Answered(reply),
    }
}

#[test]
fn a_create_is_placed_directly_and_its_charge_settles_with_the_report() {
    let mut harness = Harness::new(3);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    assert_eq!(
        harness.engine.state(operation(1)),
        Some(OperationState::Queued)
    );
    let effects = harness.round(10);
    let (op, dispatch, node, wire) = try_create(&effects);
    assert_eq!(op, operation(1));
    assert_eq!(wire.generation, 1);
    assert_eq!(wire.not_after_unix_ms, 60_000);
    assert_eq!(wire.budget_ms, 59_990);
    assert_eq!(wire.scheduler_instance_id, scheduler().to_string());
    assert_eq!(harness.engine.state(op), Some(OperationState::Committing));
    assert_eq!(harness.claims.held(&node).unwrap().get("memory"), 64);

    let effects = harness.result(
        answered(op, dispatch, node.clone(), accepted(op, true, 5)),
        20,
    );
    let Some(Ok(placed)) = settled(&effects) else {
        panic!("not placed: {effects:?}");
    };
    assert_eq!(placed.node, node);
    assert_eq!(placed.sandbox, harness.derived(op, &placed.node));
    assert_eq!(harness.engine.state(op), Some(OperationState::Ready));
    assert_eq!(
        harness.engine.fairness().charge_phase(op),
        Some(ChargePhase::Creating)
    );

    // A report at the commit's capacity revision settles the charge and the claim.
    let report = testkit::committed_report(2, 5, 64);
    harness
        .view
        .apply(&node, &FactPayload::state(report), UnixMs(30))
        .unwrap();
    harness.round(40);
    assert_eq!(harness.engine.fairness().charge_phase(op), None);
    assert!(harness.claims.held(&node).is_none());
}

#[test]
fn a_refused_create_returns_to_the_queue_and_tries_another_node() {
    let mut harness = Harness::new(3);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, first, _) = try_create(&harness.round(10));
    let effects = harness.result(
        answered(
            op,
            dispatch,
            first.clone(),
            rejected(op, RejectionCode::CapacityUnavailable),
        ),
        20,
    );
    assert!(settled(&effects).is_none());
    assert_eq!(harness.engine.state(op), Some(OperationState::Queued));
    assert_eq!(harness.remembered(&first), 1);
    assert!(harness.claims.held(&first).is_none());
    let (_, _, second, wire) = try_create(&harness.round(30));
    assert_ne!(first, second);
    assert_eq!(wire.generation, 2);
}

/// What a node reports of a tenant, with what this replica charged, is past any number: the round
/// says so, serves the other tenants, and makes the sums again. The next report mends it.
#[test]
fn a_tenant_whose_use_adds_up_to_no_number_stops_no_other_tenant() {
    let mut harness = Harness::new(1);
    let mut round = |engine: &mut PlacementEngine, reported: u64| {
        let mut cell = harness.view.cell().expect("a live node");
        cell.headroom = ResourceVector::of(&[("memory", u64::MAX), ("sandbox", 9)]).unwrap();
        cell.bound = None;
        let usage = ResourceVector::of(&[("memory", reported)]).unwrap();
        cell.moved = vec![(tenant(0), usage)];
        engine.admit(Some(cell), UnixMs(10))
    };
    let engine = &mut harness.engine;
    let waits =
        |engine: &PlacementEngine, n| engine.state(operation(n)) == Some(OperationState::Queued);
    engine.submit(request(1, 1), UnixMs(0)).unwrap();
    round(engine, 1).unwrap();
    assert!(!waits(engine, 1));
    engine.submit(request(2, 1), UnixMs(0)).unwrap();
    let other = PlaceRequest {
        tenant: tenant(1),
        ..request(3, 1)
    };
    engine.submit(other, UnixMs(0)).unwrap();
    let rebuilt = PLACEMENT_METRICS.fairness_rebuilds_total.get(());
    assert!(round(engine, u64::MAX).is_err());
    assert!(PLACEMENT_METRICS.fairness_rebuilds_total.get(()) > rebuilt);
    assert!(waits(engine, 2));
    assert!(!waits(engine, 3));
    round(engine, 1).unwrap();
    assert!(!waits(engine, 2));
}

/// A build of stock under `key`.
fn stock_build(n: u8, key: &str) -> PlaceRequest {
    PlaceRequest {
        kind: CreateKind::Build { key: warm_key(key) },
        ..request(n, 1)
    }
}

fn warm_key(text: &str) -> WarmKeyText {
    WarmKeyText::parse(text).unwrap()
}

/// The stock of the tenant [`stock_build`] builds for.
fn stock_key(text: &str) -> agentrun_scheduling::StockKey {
    (stock_build(1, text).tenant, warm_key(text))
}

/// Half full nodes, where a create goes to the fullest: what a pick adds to a node's use draws the
/// next one there. `direct`: the engine sends creates, not tickets.
fn half_full(nodes: usize, direct: bool) -> Harness {
    let mut harness = Harness::with(
        nodes,
        PlacementSettings {
            offers_enabled: !direct,
            ..PlacementSettings::default()
        },
    );
    harness.view = open_view(nodes, 128, UnixMs(0));
    harness
}

/// The node of each create and each ticket among `effects`.
fn picked(effects: &[Effect]) -> Vec<NodeKey> {
    effects
        .iter()
        .flat_map(|effect| match effect {
            Effect::TryCreate { node, .. } => vec![node.clone()],
            Effect::Tickets { tickets, .. } => tickets
                .iter()
                .map(|ticket| ticket.parts().node.clone())
                .collect(),
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn stock_builds_of_one_key_in_one_round_are_spread_over_the_nodes() {
    for direct in [true, false] {
        let mut harness = half_full(8, direct);
        // Two callers build 24 each, one after the other in turn.
        for n in 1..=48 {
            harness
                .engine
                .submit(stock_build(n, "k1"), UnixMs(0))
                .unwrap();
        }
        // No node reports between them: each sees the picks before it.
        let mut sent = std::collections::BTreeMap::<NodeKey, u64>::new();
        for node in picked(&harness.round(10)) {
            *sent.entry(node).or_default() += 1;
        }
        assert_eq!(
            sent.values().copied().collect::<Vec<_>>(),
            [6; 8],
            "direct {direct}"
        );
        // Another key is spread on its own, and a pick counts for five seconds at most.
        let node = sent.keys().next().unwrap();
        let counted =
            |key: &str, at: u64| harness.claims.stock_sent(node, &stock_key(key), UnixMs(at));
        assert_eq!(counted("k1", 5_009), 6);
        assert_eq!(counted("k1", 5_010), 0);
        assert_eq!(counted("k2", 11), 0);
    }
}

#[test]
fn a_take_s_replacement_goes_to_the_node_the_take_left_short() {
    for direct in [true, false] {
        for short in 0..3 {
            let mut harness = half_full(3, direct);
            let nodes: Vec<NodeKey> = harness.view.attached().cloned().collect();
            for node in &nodes {
                harness
                    .view
                    .apply(node, &testkit::stock_report(2, 128, "k1", 1), UnixMs(1))
                    .unwrap();
                let stock = harness.view.stock_view(node).unwrap();
                harness.takes.open(node.clone(), stock.pulse.clone());
                harness.takes.publish(node, stock);
            }
            // No report shows the take when its replacement is placed: the nodes read alike.
            let mut others = nodes.clone();
            let short_of = others.remove(short);
            let taken = harness.takes.reserve(
                &harness.board,
                &stock_key("k1"),
                &operation(9),
                &others,
                UnixMs(5),
            );
            assert_eq!(taken.unwrap().node(), &short_of);
            harness
                .engine
                .submit(stock_build(1, "k1"), UnixMs(5))
                .unwrap();
            assert_eq!(
                picked(&harness.round(10)),
                [nodes[short].clone()],
                "direct {direct}"
            );
        }
    }
}

/// The end a build of stock that found no room for it answers.
const DECLINED: Reason = Reason::Unplaced(Unplaced::NoCapacity);

#[test]
fn a_refused_stock_build_ends_and_a_node_at_its_warm_ceiling_comes_last_for_the_next() {
    let mut harness = half_full(2, true);
    harness
        .engine
        .submit(stock_build(1, "k1"), UnixMs(0))
        .unwrap();
    let (op, dispatch, first, _) = try_create(&harness.round(10));
    let effects = harness.result(
        answered(
            op,
            dispatch,
            first.clone(),
            rejected(op, RejectionCode::WarmCeiling),
        ),
        20,
    );
    // One attempt: whoever asked for the stock asks again later.
    assert_eq!(refused(&effects), Some(Err(&DECLINED)));
    assert_eq!(ledger(&effects), std::slice::from_ref(&first));
    assert!(harness.claims.held(&first).is_none());
    assert_eq!(harness.engine.fairness().charge_phase(op), None);
    // Builds of other keys are told by the mark.
    for n in 2..=8 {
        harness
            .engine
            .submit(stock_build(n, &format!("k{n}")), UnixMs(20))
            .unwrap();
    }
    let sent = picked(&harness.round(30));
    assert_eq!(sent.len(), 7);
    assert!(!sent.contains(&first), "{sent:?}");
    // Past the mark the node takes stock again.
    harness.beat(5_020);
    for n in 11..=14 {
        harness
            .engine
            .submit(stock_build(n, "k11"), UnixMs(5_020))
            .unwrap();
    }
    assert!(picked(&harness.round(5_020)).contains(&first));
}

#[test]
fn a_stock_build_waits_for_no_room_where_a_caller_s_create_does() {
    // No node has room for either.
    let mut harness = half_full(3, false);
    let full = |n| PlaceRequest {
        request: ResourceVector::of(&[("memory", 160), ("sandbox", 1)]).unwrap(),
        ..stock_build(n, "k1")
    };
    harness.engine.submit(full(1), UnixMs(0)).unwrap();
    harness
        .engine
        .submit(
            PlaceRequest {
                kind: CreateKind::Create { stock: None },
                ..full(2)
            },
            UnixMs(0),
        )
        .unwrap();
    let effects = harness.round(10);
    let ended: Vec<OperationId> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Settle {
                operation, outcome, ..
            } => {
                assert_eq!(outcome.as_ref().unwrap_err().reason, DECLINED);
                Some(*operation)
            }
            _ => None,
        })
        .collect();
    assert_eq!(ended, [operation(1)]);
    assert!(effects.iter().any(
        |effect| matches!(effect, Effect::Tickets { operation: op, .. } if *op == operation(2))
    ));
    assert_eq!(harness.engine.fairness().charge_phase(operation(1)), None);
    assert_eq!(
        DECLINED.public_answer().code,
        PublicCode::CapacityUnavailable
    );
}

#[test]
fn a_stock_build_the_round_after_it_grants_nothing_ends() {
    let mut harness = half_full(2, false);
    harness
        .engine
        .submit(stock_build(1, "k1"), UnixMs(0))
        .unwrap();
    // Every node is silent: nothing is granted.
    let effects = harness.round(15_000);
    assert!(matches!(refused(&effects), Some(Err(Reason::Unplaced(_)))));
    assert!(picked(&effects).is_empty());
}

/// One node with room, where every create waits on tickets for its size.
fn lone_ticketing() -> Harness {
    Harness::with(
        1,
        PlacementSettings {
            large_above_vcpus: 0,
            ..PlacementSettings::default()
        },
    )
}

/// A create that idle stock of `key` may serve.
fn takes_stock(n: u8, key: &str) -> PlaceRequest {
    PlaceRequest {
        request: ResourceVector::of(&[("memory", 64), ("sandbox", 1), ("vcpu", 2_000)]).unwrap(),
        kind: CreateKind::Create {
            stock: Some(StockTake {
                key: warm_key(key),
                take: b"take".to_vec(),
            }),
        },
        ..request(n, 64)
    }
}

/// An idle sandbox of the stock: its ID names the operation that built it.
fn idle() -> SandboxId {
    SandboxId::new(tenant(0), 9, NodeTag::parse("node0002").unwrap())
}

/// The offer of [`idle`] at `node` for `op`.
fn offer_of_stock(op: OperationId, node: &NodeKey) -> Offer {
    let mut wire = offer_of(op, node).wire;
    wire.warm_sandbox_id = idle().to_string();
    convert::offer(&wire).unwrap()
}

/// What `redeem` hears of the take of an offer of stock.
fn took(op: OperationId, dispatch: u64, node: &NodeKey, outcome: CallOutcome) -> DispatchResult {
    DispatchResult::Tickets {
        operation: op,
        dispatch,
        outcome: TicketsOutcome::Redeemed {
            offer: Box::new(offer_of_stock(op, node)),
            outcome,
            refusals: Vec::new(),
        },
    }
}

fn no_warm(op: OperationId) -> wire::CreateReply {
    wire::CreateReply {
        operation_id: op.to_string(),
        outcome: Some(wire::create_reply::Outcome::NoWarm(wire::TakeNoWarm {
            stock_held: false,
        })),
    }
}

/// The dispatch, the tickets and the redeem of the tickets among `effects`.
fn tickets_of(effects: &[Effect]) -> (u64, Vec<WaitTicket>, Arc<Redeem>) {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Tickets {
                dispatch,
                tickets,
                redeem,
                ..
            } => Some((*dispatch, tickets.clone(), Arc::clone(redeem))),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no tickets in {effects:?}"))
}

#[test]
fn a_ticket_names_the_stock_that_may_serve_its_create_and_an_offer_of_it_is_taken() {
    let mut harness = lone_ticketing();
    let op = operation(1);
    harness
        .engine
        .submit(takes_stock(1, "k1"), UnixMs(0))
        .unwrap();
    let (dispatch, tickets, redeem) = tickets_of(&harness.round(10));
    for ticket in &tickets {
        assert_eq!(ticket.parts().warm_key, Some(warm_key("k1")));
    }
    let node = tickets[0].parts().node.clone();
    // An offer of stock is redeemed by the take of the sandbox it names, one of room by a create.
    let Some(crate::redeem::Redemption::Take(take)) = redeem.of(&offer_of_stock(op, &node), 900)
    else {
        panic!("not a take");
    };
    assert_eq!(take.operation_id, op.to_string());
    assert_eq!(take.sandbox_id, idle().to_string());
    assert_eq!(take.take, b"take");
    assert_eq!(take.budget_ms, 900);
    assert_eq!(take.instance_uid, node.incarnation.to_string());
    assert!(matches!(
        redeem.of(&offer_of(op, &node), 900),
        Some(crate::redeem::Redemption::Create(_))
    ));

    let mut reply = accepted(op, true, 5);
    if let Some(wire::create_reply::Outcome::Ready(ready)) = &mut reply.outcome {
        ready.sandbox_id = idle().to_string();
    }
    let effects = harness.result(took(op, dispatch, &node, CallOutcome::Answered(reply)), 20);
    let Some(Ok(placed)) = settled(&effects) else {
        panic!("not placed: {effects:?}");
    };
    assert_eq!(placed.born, Born::Stock);
    assert_eq!(placed.sandbox, idle());
    assert_eq!(placed.node, node);
    assert_eq!(harness.engine.state(op), Some(OperationState::Ready));
}

#[test]
fn a_ticket_of_a_create_that_takes_no_stock_names_none() {
    let mut harness = lone_ticketing();
    let op = operation(1);
    let create = PlaceRequest {
        kind: CreateKind::Create { stock: None },
        ..takes_stock(1, "k1")
    };
    harness.engine.submit(create, UnixMs(0)).unwrap();
    let (_, tickets, redeem) = tickets_of(&harness.round(10));
    assert!(!tickets.is_empty());
    assert!(
        tickets
            .iter()
            .all(|ticket| ticket.parts().warm_key.is_none())
    );
    // An offer that names a sandbox all the same redeems nothing.
    let node = tickets[0].parts().node.clone();
    assert_eq!(redeem.of(&offer_of_stock(op, &node), 900), None);
}

#[test]
fn a_take_that_finds_no_sandbox_spends_nothing_and_its_node_may_be_asked_again() {
    let op = operation(1);
    let ends: [fn(OperationId) -> CallOutcome; 3] = [
        |op| CallOutcome::Answered(no_warm(op)),
        // The stock's guest does not serve: the create starts one of its own.
        |op| CallOutcome::Answered(failed(op, wire::FailureClass::GuestFault)),
        |_| CallOutcome::NotSent,
    ];
    for end in ends {
        // One node: the create can go nowhere else.
        let mut harness = lone_ticketing();
        harness
            .engine
            .submit(takes_stock(1, "k1"), UnixMs(0))
            .unwrap();
        let (dispatch, tickets, _) = tickets_of(&harness.round(10));
        let node = tickets[0].parts().node.clone();
        let effects = harness.result(took(op, dispatch, &node, end(op)), 20);
        assert!(settled(&effects).is_none(), "{effects:?}");
        assert_eq!(harness.engine.state(op), Some(OperationState::Queued));
        assert!(harness.claims.held(&node).is_none());
        let (_, tickets, _) = tickets_of(&harness.round(30));
        assert_eq!(tickets[0].parts().node, node);
        assert_eq!(tickets[0].parts().generation.get(), 2);
    }
}

/// The answer of a take that failed with `class` and names `sandbox` as the stock it had picked.
fn failed_losing(
    op: OperationId,
    class: wire::FailureClass,
    sandbox: SandboxId,
    ended: bool,
) -> wire::CreateReply {
    let mut reply = failed(op, class);
    if let Some(wire::create_reply::Outcome::Failed(failed)) = &mut reply.outcome {
        failed.lost_stock = Some(wire::LostStock {
            sandbox_id: sandbox.to_string(),
            ended,
        });
    }
    reply
}

/// The stock `effects` say ended, each with its node and operation.
fn stock_ends(effects: &[Effect]) -> Vec<(NodeKey, OperationId, SandboxId)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::StockEnded {
                node,
                operation,
                sandbox,
            } => Some((node.clone(), *operation, *sandbox)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_stock_that_ended_with_a_failed_take_is_told_of_as_the_create_goes_on() {
    use wire::FailureClass::{GuestFault, HostFault};
    let other = SandboxId::new(tenant(0), 78, idle().tag());
    let foreign = SandboxId::new(tenant(1), 9, idle().tag());
    for (class, named, ended, told) in [
        (GuestFault, idle(), true, true),
        (HostFault, idle(), true, true),
        // It may still run: its charge stays.
        (GuestFault, idle(), false, false),
        // A node speaks of the sandbox it offered and of no other.
        (GuestFault, other, true, false),
        (GuestFault, foreign, true, false),
    ] {
        let mut harness = lone_ticketing();
        let op = operation(1);
        harness
            .engine
            .submit(takes_stock(1, "k1"), UnixMs(0))
            .unwrap();
        let (dispatch, tickets, _) = tickets_of(&harness.round(10));
        let node = tickets[0].parts().node.clone();
        let reply = CallOutcome::Answered(failed_losing(op, class, named, ended));
        let effects = harness.result(took(op, dispatch, &node, reply), 20);
        assert!(settled(&effects).is_none(), "{effects:?}");
        let expected: Vec<_> = told.then_some((node, op, idle())).into_iter().collect();
        assert_eq!(stock_ends(&effects), expected, "{named}, ended: {ended}");
    }
}

#[test]
fn the_stock_of_a_take_heard_of_after_its_caller_left_is_told_of_too() {
    let mut harness = lone_ticketing();
    let op = operation(1);
    harness
        .engine
        .submit(takes_stock(1, "k1"), UnixMs(0))
        .unwrap();
    let (dispatch, tickets, _) = tickets_of(&harness.round(10));
    let node = tickets[0].parts().node.clone();
    let silent = CallOutcome::Unknown(TimeoutSnafu { what: "take" }.build());
    harness.result(took(op, dispatch, &node, silent), 20);
    harness.engine.expire(op, UnixMs(3_000));
    let effects = harness.round(3_000);
    assert!(matches!(settled(&effects), Some(Err(_))), "{effects:?}");
    let effects = harness.event(
        NodeEvent::Query {
            node: node.clone(),
            operation: op,
            answer: Ok(Some(failed_losing(
                op,
                wire::FailureClass::GuestFault,
                idle(),
                true,
            ))),
        },
        3_100,
    );
    assert_eq!(stock_ends(&effects), [(node, op, idle())]);
}

/// A create that starts a sandbox of its own lost no stock, whatever its node says.
#[test]
fn a_failed_create_that_took_no_stock_ends_none() {
    let mut harness = Harness::new(1);
    let (op, dispatch, node) = harness.sends(1, 10);
    let own = harness.derived(op, &node);
    let reply = failed_losing(op, wire::FailureClass::HostFault, own, true);
    let effects = harness.result(answered(op, dispatch, node, reply), 20);
    assert_eq!(stock_ends(&effects), []);
}

#[test]
fn a_take_whose_answer_never_came_is_asked_about_and_its_ambiguous_end_names_the_sandbox() {
    let mut harness = lone_ticketing();
    let op = operation(1);
    harness
        .engine
        .submit(takes_stock(1, "k1"), UnixMs(0))
        .unwrap();
    let (dispatch, tickets, _) = tickets_of(&harness.round(10));
    let node = tickets[0].parts().node.clone();
    let lost = CallOutcome::Unknown(TimeoutSnafu { what: "take" }.build());
    let effects = harness.result(took(op, dispatch, &node, lost), 20);
    assert!(settled(&effects).is_none(), "{effects:?}");
    assert_eq!(
        harness.engine.state(op),
        Some(OperationState::Indeterminate)
    );
    let effects = harness.round(1_100);
    assert!(asks(&effects, &node, op), "{effects:?}");
    // Nothing is heard until past the deadline: the caller learns which sandbox it may hold.
    let effects = (1..=13)
        .map(|n| {
            harness.beat(n * 5_000);
            harness.round(n * 5_000)
        })
        .find(|effects| settled(effects).is_some())
        .unwrap();
    let Some(Err(why)) = settled(&effects) else {
        panic!("placed: {effects:?}");
    };
    assert_eq!(why.reason, Reason::Unplaced(Unplaced::OutcomeAmbiguous));
    assert_eq!(why.sandboxes, [idle()]);
    assert_eq!(why.attempts, [node]);
}

#[test]
fn a_final_refusal_fails_the_create() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    let effects = harness.result(
        answered(
            op,
            dispatch,
            node,
            rejected_in(
                op,
                RejectionCode::InvalidRequest,
                RejectionPhase::DirectCreate,
                "a workload is 1 byte to 64 KiB",
            ),
        ),
        20,
    );
    // The create fails with the node's code and its detail, which the log keeps.
    assert_eq!(
        refused(&effects),
        Some(Err(&Reason::Rejected {
            code: RejectionCode::InvalidRequest,
            detail: "a workload is 1 byte to 64 KiB".to_owned(),
            by_node: true,
        }))
    );
    assert_eq!(harness.engine.state(op), Some(OperationState::Failed));
    assert!(!harness.engine.fairness().holds(op));
}

/// A node that has not the disk version a create starts a disk from ends the create: the other
/// node is not asked, the tenant reads that the version is not there, and the node stays as
/// good a candidate as it was.
#[test]
fn a_version_that_is_not_on_its_node_ends_the_create_and_weighs_nothing() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    let reply = rejected_in(
        op,
        RejectionCode::DiskVersionNotFound,
        RejectionPhase::DirectCreate,
        "disk version x is not on this node",
    );
    let effects = harness.result(answered(op, dispatch, node.clone(), reply), 20);
    let Some(Err(why)) = refused(&effects) else {
        panic!("not refused: {effects:?}");
    };
    assert!(matches!(
        why,
        Reason::Rejected {
            code: RejectionCode::DiskVersionNotFound,
            by_node: true,
            ..
        }
    ));
    assert_eq!(why.public_answer().code, PublicCode::NotFound);
    assert_eq!(harness.engine.state(op), Some(OperationState::Failed));
    assert!(!harness.engine.fairness().holds(op));
    // The next create may go to the same node at once.
    harness.engine.submit(request(2, 64), UnixMs(30)).unwrap();
    let (next, ..) = try_create(&harness.round(40));
    assert_ne!(next, op);
}

#[test]
fn a_direct_create_s_settlement_names_the_code_its_phase_rewrote() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(
        answered(op, dispatch, node.clone(), accepted(op, false, 1)),
        20,
    );
    let reply = rejected_in(
        op,
        RejectionCode::OfferInvalidOrExpired,
        RejectionPhase::CreateWithOffer,
        "no live offer for the operation",
    );
    let effects = harness.event(NodeEvent::Settled { node, reply }, 30);
    let Some(Err(Reason::Rejected { code, detail, .. })) = refused(&effects) else {
        panic!("not rejected: {effects:?}");
    };
    assert_eq!(*code, RejectionCode::InvalidRequest);
    assert!(
        detail.starts_with("offer_invalid_or_expired is not legal in direct_create"),
        "{detail}"
    );
}

#[test]
fn creates_a_lone_node_fails_for_want_of_its_network_end_unplaced_host_faults_never_invalid() {
    let mut harness = Harness::new(1);
    for n in 1..=3 {
        harness.engine.submit(request(n, 64), UnixMs(0)).unwrap();
    }
    let mut ended = Vec::new();
    for now in [10, 30, 50, 70] {
        harness.beat(now);
        let effects = harness.round(now);
        ended.extend(
            effects
                .iter()
                .filter_map(|effect| match effect {
                    Effect::Settle { outcome, .. } => Some(outcome.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>(),
        );
        let creates: Vec<_> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::TryCreate {
                    operation,
                    dispatch,
                    node,
                    ..
                } => Some((*operation, *dispatch, node.clone())),
                _ => None,
            })
            .collect();
        for (op, dispatch, node) in creates {
            // The node took the create and settles it later, failed for want of its network.
            harness.result(
                answered(op, dispatch, node.clone(), accepted(op, false, 1)),
                now + 1,
            );
            let reply = failed_with(
                op,
                wire::FailureClass::HostFault,
                wire::NodeErrorCode::NetworkUnavailable,
            );
            let effects = harness.event(NodeEvent::Settled { node, reply }, now + 2);
            ended.extend(effects.into_iter().filter_map(|effect| match effect {
                Effect::Settle { outcome, .. } => Some(outcome),
                _ => None,
            }));
        }
    }
    assert_eq!(ended.len(), 3, "{ended:?}");
    for outcome in &ended {
        let Err(why) = outcome else {
            panic!("placed: {outcome:?}");
        };
        assert_eq!(why.reason, Reason::Unplaced(Unplaced::HostFaults));
        assert_eq!(
            why.public_answer(),
            PublicCode::CapacityUnavailable.answer()
        );
    }
}

#[test]
fn each_create_s_end_is_logged_with_its_reason_its_node_and_its_attempts() {
    // The process's subscriber: a subscriber of this thread alone misses a log site another
    // test's thread met first. Its operations are this test's own.
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    tracing::callsite::rebuild_interest_cache();
    let (placed, refused) = (operation(201), operation(202));
    let mut harness = Harness::new(2);
    harness.engine.submit(request(201, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(answered(op, dispatch, node, accepted(op, true, 1)), 20);
    harness.engine.submit(request(202, 64), UnixMs(30)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(40));
    let reply = rejected(op, RejectionCode::InvalidRequest);
    harness.result(answered(op, dispatch, node, reply), 50);
    let text = String::from_utf8(captured.0.lock().clone()).unwrap();
    let line = |operation: OperationId| {
        text.lines()
            .find(|line| line.contains(&format!("operation={operation}")))
            .unwrap_or_else(|| panic!("no line of {operation} in {text}"))
            .to_owned()
    };
    let placed = line(placed);
    assert!(placed.contains("a create is placed"), "{placed}");
    assert!(placed.contains("node=node-") && placed.contains("attempts=1"));
    let refused = line(refused);
    assert!(refused.contains("a create is not placed"), "{refused}");
    assert!(refused.contains("Rejected") && refused.contains("attempts=1"));
    assert!(refused.contains("node=node-"), "{refused}");
}

#[test]
fn when_every_node_refused_the_create_ends_unplaced() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let mut tried = Vec::new();
    for now in [10, 30] {
        let (op, dispatch, node, _) = try_create(&harness.round(now));
        tried.push(node.clone());
        harness.result(
            answered(
                op,
                dispatch,
                node,
                rejected(op, RejectionCode::NodeDraining),
            ),
            now + 5,
        );
    }
    let effects = harness.round(50);
    assert_eq!(
        refused(&effects),
        Some(Err(&Reason::Unplaced(Unplaced::NoCapacity)))
    );
    // The ledger names every node an attempt went to, in dispatch order.
    assert_eq!(ledger(&effects), tried);
}

/// A create both nodes refused with `code`: how it ended.
fn refused_by_both(code: RejectionCode) -> Option<Reason> {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    for now in [10, 30] {
        let (op, dispatch, node, _) = try_create(&harness.round(now));
        harness.result(answered(op, dispatch, node, rejected(op, code)), now + 5);
    }
    let effects = harness.round(50);
    refused(&effects).map(|outcome| outcome.unwrap_err().clone())
}

#[test]
fn a_create_every_node_refused_as_busy_ends_with_no_capacity_and_one_refused_as_faulty_host_faults()
{
    assert_eq!(
        refused_by_both(RejectionCode::NodeBusy),
        Some(Reason::Unplaced(Unplaced::NoCapacity)),
        "a busy refusal is no fault"
    );
    assert_eq!(
        refused_by_both(RejectionCode::NodeFault),
        Some(Reason::Unplaced(Unplaced::HostFaults))
    );
}

#[test]
fn a_host_fault_is_retried_once_then_ends_host_faults() {
    let mut harness = Harness::new(3);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    let effects = harness.result(
        answered(
            op,
            dispatch,
            node,
            failed(op, wire::FailureClass::HostFault),
        ),
        20,
    );
    assert!(settled(&effects).is_none());
    let (op, dispatch, node, wire) = try_create(&harness.round(30));
    assert_eq!(wire.generation, 2);
    let effects = harness.result(
        answered(
            op,
            dispatch,
            node,
            failed(op, wire::FailureClass::HostFault),
        ),
        40,
    );
    assert_eq!(
        refused(&effects),
        Some(Err(&Reason::Unplaced(Unplaced::HostFaults)))
    );
}

#[test]
fn a_guest_fault_fails_as_sandbox_not_ready() {
    let mut harness = Harness::new(1);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    let effects = harness.result(
        answered(
            op,
            dispatch,
            node,
            failed(op, wire::FailureClass::GuestFault),
        ),
        20,
    );
    let Some(Err(why)) = settled(&effects) else {
        panic!("not failed");
    };
    assert_eq!(why.public_answer(), PublicCode::SandboxNotReady.answer());
}

#[test]
fn an_unknown_outcome_is_asked_about_and_settled_by_the_answer() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(
        DispatchResult::Direct {
            operation: op,
            dispatch,
            node: node.clone(),
            outcome: CallOutcome::Unknown(TimeoutSnafu { what: "try create" }.build()),
        },
        20,
    );
    assert_eq!(
        harness.engine.state(op),
        Some(OperationState::Indeterminate)
    );
    assert_eq!(
        harness.engine.fairness().charge_phase(op),
        Some(ChargePhase::Indeterminate)
    );
    let effects = harness.round(30);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Query { node: asked, operation } if *asked == node && *operation == op
    )));
    let effects = harness.event(
        NodeEvent::Query {
            node: node.clone(),
            operation: op,
            answer: Ok(Some(accepted(op, true, 3))),
        },
        40,
    );
    assert!(matches!(settled(&effects), Some(Ok(_))));
    assert_eq!(harness.engine.state(op), Some(OperationState::Ready));
}

/// `reply` with `sandbox` in place of the one it names.
fn naming(mut reply: wire::CreateReply, sandbox: SandboxId) -> wire::CreateReply {
    if let Some(
        wire::create_reply::Outcome::Ready(accepted)
        | wire::create_reply::Outcome::Creating(accepted),
    ) = &mut reply.outcome
    {
        accepted.sandbox_id = sandbox.to_string();
    }
    reply
}

#[test]
fn a_node_that_names_another_sandbox_places_nothing_and_has_none_killed() {
    let op = operation(1);
    let tag = NodeTag::parse("node0001").unwrap();
    let older = SandboxId::new(tenant(0), 99, tag);
    let foreign = SandboxId::new(tenant(1), 99, tag);
    for named in [older, foreign] {
        for ready in [true, false] {
            let mut harness = Harness::new(2);
            harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
            let (_, dispatch, node, _) = try_create(&harness.round(10));
            let answered_before = PLACEMENT_METRICS.foreign_answers_total.get(());
            let reply = naming(accepted(op, ready, 3), named);
            let mut effects = harness.result(answered(op, dispatch, node.clone(), reply), 20);
            assert_eq!(
                harness.engine.state(op),
                Some(OperationState::Indeterminate)
            );
            // Asked again, the node repeats itself: that is no answer either.
            for (at, ready) in [(1_100, true), (2_200, false)] {
                effects.extend(harness.round(at));
                let answer = Ok(Some(naming(accepted(op, ready, 3), named)));
                let event = NodeEvent::Query {
                    node: node.clone(),
                    operation: op,
                    answer,
                };
                effects.extend(harness.event(event, at));
            }
            assert!(settled(&effects).is_none(), "{effects:?}");
            let killed = |effect: &Effect| matches!(effect, Effect::Stray { .. });
            assert!(!effects.iter().any(killed), "{effects:?}");
            assert!(PLACEMENT_METRICS.foreign_answers_total.get(()) >= answered_before + 3);

            // Its end names the sandbox the attempt derived, never the one the node named.
            harness.engine.expire(op, UnixMs(3_000));
            let effects = harness.round(3_000);
            let Some(Err(why)) = settled(&effects) else {
                panic!("not refused: {effects:?}");
            };
            assert_eq!(why.reason, Reason::Unplaced(Unplaced::OutcomeAmbiguous));
            assert_eq!(why.sandboxes, [harness.derived(op, &node)]);
            assert!(why.unnamed.is_empty());
        }
    }
}

#[test]
fn an_offer_of_stock_hands_over_the_sandbox_it_named_and_no_other() {
    let mut harness = lone_ticketing();
    let op = operation(1);
    harness
        .engine
        .submit(takes_stock(1, "k1"), UnixMs(0))
        .unwrap();
    let (dispatch, tickets, _) = tickets_of(&harness.round(10));
    let node = tickets[0].parts().node.clone();
    let other = SandboxId::new(tenant(0), 78, idle().tag());
    let reply = CallOutcome::Answered(naming(accepted(op, true, 5), other));
    let effects = harness.result(took(op, dispatch, &node, reply), 20);
    assert!(settled(&effects).is_none(), "{effects:?}");
    assert_eq!(
        harness.engine.state(op),
        Some(OperationState::Indeterminate)
    );
}

#[test]
fn a_late_answer_of_a_forgotten_create_is_a_stray_only_where_the_id_is_the_operation_s() {
    let mut harness = Harness::new(1);
    let op = operation(9);
    let node = harness.view.attached().next().unwrap().clone();
    let settled = |reply| NodeEvent::Settled {
        node: node.clone(),
        reply,
    };
    let own = harness.derived(op, &node);
    let effects = harness.event(settled(accepted(op, true, 3)), 10);
    let strays = |effects: &[Effect]| -> Vec<SandboxId> {
        let sandbox = |effect: &Effect| match effect {
            Effect::Stray { sandbox, .. } => Some(*sandbox),
            _ => None,
        };
        effects.iter().filter_map(sandbox).collect()
    };
    assert_eq!(strays(&effects), [own]);
    let other = SandboxId::new(own.tenant(), 99, own.tag());
    let effects = harness.event(settled(naming(accepted(op, true, 3), other)), 20);
    assert!(strays(&effects).is_empty(), "{effects:?}");
}

#[test]
fn an_attempt_the_node_has_no_record_of_is_passed_over() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(
        DispatchResult::Direct {
            operation: op,
            dispatch,
            node: node.clone(),
            outcome: CallOutcome::Unknown(TimeoutSnafu { what: "try create" }.build()),
        },
        20,
    );
    harness.event(
        NodeEvent::Query {
            node,
            operation: op,
            answer: Ok(None),
        },
        30,
    );
    assert_eq!(harness.engine.state(op), Some(OperationState::Queued));
    let (_, _, _, wire) = try_create(&harness.round(40));
    assert_eq!(wire.generation, 2);
}

#[test]
fn an_unknown_attempt_past_its_deadline_ends_ambiguous_with_a_cancel() {
    let mut harness = Harness::new(1);
    let mut short = request(1, 64);
    short.not_after = UnixMs(1_000);
    harness.engine.submit(short, UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(
        DispatchResult::Direct {
            operation: op,
            dispatch,
            node: node.clone(),
            outcome: CallOutcome::Unknown(TimeoutSnafu { what: "try create" }.build()),
        },
        20,
    );
    harness.beat(2_001);
    let effects = harness.round(2_001);
    assert_eq!(
        refused(&effects),
        Some(Err(&Reason::Unplaced(Unplaced::OutcomeAmbiguous)))
    );
    assert_eq!(ledger(&effects), vec![node.clone()]);
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Cancel { .. }))
    );
    // The charge waits for the node's answer to the cancel.
    assert_eq!(
        harness.engine.fairness().charge_phase(op),
        Some(ChargePhase::Indeterminate)
    );
    harness.event(
        NodeEvent::Cancelled {
            node,
            operation: op,
            answer: Ok(CancelAnswer::Ended),
        },
        2_003,
    );
    assert_eq!(harness.engine.fairness().charge_phase(op), None);
}

#[test]
fn a_caller_that_leaves_cancels_and_a_late_sandbox_is_a_stray() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    harness.engine.submit(request(2, 64), UnixMs(0)).unwrap();
    harness.engine.cancel(operation(2), UnixMs(1));
    let effects = harness.engine.take_effects();
    assert_eq!(refused(&effects), Some(Err(&Reason::Cancelled)));
    let effects = harness.round(10);
    let (op, dispatch, node, _) = try_create(&effects);
    assert_eq!(op, operation(1));
    harness.engine.cancel(op, UnixMs(11));
    assert_eq!(
        refused(&harness.engine.take_effects()),
        Some(Err(&UNANSWERED))
    );
    let effects = harness.result(
        answered(op, dispatch, node.clone(), accepted(op, true, 2)),
        20,
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Stray { .. }))
    );
    assert!(settled(&effects).is_none());
    // The kill of the stray ends it: nothing is left to cancel.
    assert!(!cancels(&harness.round(30), &node));
    assert_eq!(
        harness.engine.fairness().charges_in(ChargePhase::Creating),
        1
    );
}

#[test]
fn the_queue_limit_and_the_running_limit_refuse_at_submit() {
    let mut harness = Harness::new(1);
    harness
        .engine
        .set_terms(
            tenant(0),
            TenantTerms {
                max_queued_operations: 1,
                ..TenantTerms::default()
            },
        )
        .unwrap();
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    assert_eq!(
        harness.engine.submit(request(2, 64), UnixMs(0)),
        Err(Reason::QueueFull)
    );
    assert_eq!(
        harness.engine.submit(request(1, 64), UnixMs(0)),
        Err(Reason::Duplicate)
    );
    let mut harness = Harness::new(1);
    harness
        .engine
        .set_terms(
            tenant(0),
            TenantTerms {
                max_running_sandboxes: 1,
                max_share: Share::WHOLE,
                ..TenantTerms::default()
            },
        )
        .unwrap();
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(answered(op, dispatch, node, accepted(op, false, 9)), 20);
    assert_eq!(
        harness.engine.submit(request(2, 64), UnixMs(30)),
        Err(Reason::QuotaExceeded)
    );
}

#[test]
fn a_request_larger_than_every_node_is_unsupported() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 1_000), UnixMs(0)).unwrap();
    let effects = harness.round(10);
    assert_eq!(refused(&effects), Some(Err(&Reason::Unsupported)));
    assert_eq!(
        Reason::Unsupported.public_answer(),
        PublicCode::UnsupportedCombination.answer()
    );
}

#[test]
fn with_no_live_node_nothing_is_admitted() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    // Every node is silent after three beats.
    let effects = harness.round(15_000);
    assert!(effects.is_empty());
    assert_eq!(
        harness.engine.state(operation(1)),
        Some(OperationState::Queued)
    );
    harness.beat(15_001);
    assert!(!harness.round(15_002).is_empty());
}

#[test]
fn under_high_pressure_a_create_waits_on_tickets_and_redeems_an_offer() {
    let mut harness = Harness::new(4);
    // Every node is full for this shape: tickets to the best three.
    let mut big = request(1, 250);
    big.request = ResourceVector::of(&[("memory", 250), ("sandbox", 1)]).unwrap();
    let keys: Vec<NodeKey> = harness.view.attached().cloned().collect();
    for key in &keys {
        let report = testkit::committed_report(2, 2, 10);
        harness
            .view
            .apply(key, &FactPayload::state(report), UnixMs(1))
            .unwrap();
    }
    harness.engine.submit(big, UnixMs(1)).unwrap();
    // Headroom across nodes admits it; no node has 250 free.
    let effects = harness.round(10);
    let (dispatch, tickets) = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Tickets {
                dispatch, tickets, ..
            } => Some((*dispatch, tickets.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no tickets in {effects:?}"));
    assert_eq!(tickets.len(), 3);
    assert_eq!(
        harness.engine.state(operation(1)),
        Some(OperationState::WaitingNode)
    );
    let node = tickets[0].parts().node.clone();
    let offer = convert::offer(&wire::ReadyOffer {
        offer_id: "0190f1e2d3c47a5b8c6d7e8f90a1b2c9".to_owned(),
        offer_fence: 1,
        operation_id: operation(1).to_string(),
        node_id: node.node_id.to_string(),
        instance_uid: node.incarnation.to_string(),
        resource_digest: vec![0; 32],
        generation: 1,
        remaining_ttl_ms: 1_000,
        warm_sandbox_id: String::new(),
    })
    .unwrap();
    let effects = harness.result(
        DispatchResult::Tickets {
            operation: operation(1),
            dispatch,
            outcome: TicketsOutcome::Redeemed {
                offer: Box::new(offer),
                outcome: CallOutcome::Answered(accepted(operation(1), true, 3)),
                refusals: Vec::new(),
            },
        },
        20,
    );
    assert!(matches!(settled(&effects), Some(Ok(_))));
    assert_eq!(
        harness.engine.state(operation(1)),
        Some(OperationState::Ready)
    );
}

#[test]
fn tickets_that_bring_no_offer_return_the_create_to_the_queue() {
    // Every create is large here: it waits on eight tickets, nodes with room first.
    let settings = PlacementSettings {
        large_above_vcpus: 0,
        ..PlacementSettings::default()
    };
    let mut harness = Harness::with(10, settings);
    let mut large = request(2, 64);
    large.request = ResourceVector::of(&[("memory", 64), ("sandbox", 1), ("vcpu", 2_000)]).unwrap();
    harness.engine.submit(large, UnixMs(0)).unwrap();
    let effects = harness.round(10);
    let (dispatch, tickets) = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Tickets {
                dispatch, tickets, ..
            } => Some((*dispatch, tickets.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no tickets in {effects:?}"));
    assert_eq!(tickets.len(), 8);
    let nodes: BTreeSet<NodeKey> = tickets
        .iter()
        .map(|ticket| ticket.parts().node.clone())
        .collect();
    assert_eq!(nodes.len(), 8);
    harness.result(
        DispatchResult::Tickets {
            operation: operation(2),
            dispatch,
            outcome: TicketsOutcome::Reprobe {
                refusals: Vec::new(),
            },
        },
        5_100,
    );
    assert_eq!(
        harness.engine.state(operation(2)),
        Some(OperationState::Queued)
    );
    // A stale result of the same dispatch changes nothing.
    harness.result(
        DispatchResult::Tickets {
            operation: operation(2),
            dispatch,
            outcome: TicketsOutcome::Aborted,
        },
        5_200,
    );
    assert_eq!(
        harness.engine.state(operation(2)),
        Some(OperationState::Queued)
    );
}

fn timed_out(op: OperationId, dispatch: u64, node: NodeKey) -> DispatchResult {
    DispatchResult::Direct {
        operation: op,
        dispatch,
        node,
        outcome: CallOutcome::Unknown(TimeoutSnafu { what: "try create" }.build()),
    }
}

fn asks(effects: &[Effect], node: &NodeKey, op: OperationId) -> bool {
    effects.iter().any(|effect| {
        matches!(effect, Effect::Query { node: asked, operation } if asked == node && *operation == op)
    })
}

fn cancels(effects: &[Effect], node: &NodeKey) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, Effect::Cancel { node: target, .. } if target == node))
}

/// The membership after `node`'s host restarted: the node at incarnation 2.
fn restart(harness: &mut Harness, node: &NodeKey) {
    let mut membership = harness.view.membership().clone();
    membership.remove(node);
    membership.insert(testkit::key(node.node_id.as_str(), 2));
    harness.view.set_membership(membership);
}

#[test]
fn a_create_its_node_took_is_asked_about_when_its_channel_comes_back() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(
        answered(op, dispatch, node.clone(), accepted(op, false, 5)),
        20,
    );
    assert_eq!(harness.engine.state(op), Some(OperationState::Committing));
    // The channel ends, and the create_settled with it: nothing repeats it.
    harness.event(NodeEvent::Detached { node: node.clone() }, 30);
    assert!(!asks(&harness.round(40), &node, op));
    // The redial's full report attaches the node: the create is asked about at once, once.
    harness.event(NodeEvent::Attached { node: node.clone() }, 50);
    assert!(asks(&harness.round(60), &node, op));
    assert!(!asks(&harness.round(1_200), &node, op));
    let effects = harness.event(
        NodeEvent::Query {
            node,
            operation: op,
            answer: Ok(Some(accepted(op, true, 6))),
        },
        1_300,
    );
    assert!(matches!(settled(&effects), Some(Ok(_))));
    assert_eq!(harness.engine.state(op), Some(OperationState::Ready));
}

#[test]
fn a_create_on_an_incarnation_that_was_replaced_ends_as_a_host_fault() {
    let mut harness = Harness::new(3);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(
        answered(op, dispatch, node.clone(), accepted(op, false, 5)),
        20,
    );
    assert_eq!(
        harness.engine.fairness().charge_phase(op),
        Some(ChargePhase::Creating)
    );
    // The host restarts: everything its old incarnation ran is dead.
    restart(&mut harness, &node);
    harness.event(NodeEvent::Detached { node: node.clone() }, 30);
    let effects = harness.round(40);
    // The create retries on another node under its next generation; nothing is asked of the
    // dead incarnation, and its creating charge does not wait for a report of it.
    assert!(settled(&effects).is_none());
    let (_, _, retried, wire) = try_create(&effects);
    assert_ne!(retried, node);
    assert_eq!(wire.generation, 2);
    assert_eq!(
        harness.engine.fairness().charge_phase(op),
        Some(ChargePhase::Admitted)
    );
    assert!(!asks(&effects, &node, op));
    assert!(!cancels(&effects, &node));
}

#[test]
fn a_charge_left_on_an_incarnation_that_was_replaced_leaves() {
    // One create is placed and its charge waits for the report at revision 5; another's caller
    // left while its node was creating it.
    let mut harness = Harness::new(1);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (placed, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(
        answered(placed, dispatch, node.clone(), accepted(placed, true, 5)),
        20,
    );
    harness.engine.submit(request(2, 64), UnixMs(30)).unwrap();
    let (left, dispatch, _, _) = try_create(&harness.round(40));
    harness.result(
        answered(left, dispatch, node.clone(), accepted(left, false, 6)),
        50,
    );
    harness.engine.cancel(left, UnixMs(60));
    assert_eq!(
        refused(&harness.engine.take_effects()),
        Some(Err(&UNANSWERED))
    );
    assert!(cancels(&harness.round(70), &node));
    for op in [placed, left] {
        assert_eq!(
            harness.engine.fairness().charge_phase(op),
            Some(ChargePhase::Creating)
        );
    }
    restart(&mut harness, &node);
    let effects = harness.round(400);
    for op in [placed, left] {
        assert_eq!(harness.engine.fairness().charge_phase(op), None);
    }
    // A cancel at a dead incarnation is never answered: it is dropped.
    assert!(!cancels(&effects, &node));
    assert!(!cancels(&harness.round(3_000), &node));
}

#[test]
fn a_ready_answer_to_a_cancel_is_a_stray_to_kill() {
    let mut harness = Harness::new(1);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(timed_out(op, dispatch, node.clone()), 20);
    harness.engine.cancel(op, UnixMs(25));
    assert_eq!(ledger(&harness.engine.take_effects()), vec![node.clone()]);
    assert!(cancels(&harness.round(30), &node));
    let effects = harness.event(
        NodeEvent::Cancelled {
            node: node.clone(),
            operation: op,
            answer: Ok(CancelAnswer::Ready),
        },
        40,
    );
    // The attempt's sandbox is the one its node names for this operation.
    let expected = SandboxId::create_attempt(
        tenant(0),
        op,
        node.incarnation,
        NodeTag::parse("node0001").unwrap(),
    );
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            Effect::Stray { node: at, operation, sandbox }
                if *at == node && *operation == op && *sandbox == expected
        )),
        "{effects:?}"
    );
    // Its charge waits for the node's report; the attempt has its end.
    assert_eq!(
        harness.engine.fairness().charge_phase(op),
        Some(ChargePhase::Creating)
    );
    harness.beat(3_000);
    assert!(!cancels(&harness.round(3_000), &node));
}

/// A create waiting on three tickets, and the offer of the first ticket's node.
fn ticketed(harness: &mut Harness) -> (u64, NodeKey, Offer) {
    let (dispatch, nodes) = waiting(harness);
    let offer = offer_of(operation(1), &nodes[0]);
    (dispatch, nodes[0].clone(), offer)
}

/// A create waiting on tickets, and their nodes: each could hold it and has no room for it now.
fn waiting(harness: &mut Harness) -> (u64, Vec<NodeKey>) {
    let mut big = request(1, 250);
    big.request = ResourceVector::of(&[("memory", 250), ("sandbox", 1)]).unwrap();
    let keys: Vec<NodeKey> = harness.view.attached().cloned().collect();
    for key in &keys {
        let report = testkit::committed_report(2, 2, 10);
        harness
            .view
            .apply(key, &FactPayload::state(report), UnixMs(1))
            .unwrap();
    }
    harness.engine.submit(big, UnixMs(1)).unwrap();
    let effects = harness.round(10);
    tickets_for(&effects, operation(1)).unwrap_or_else(|| panic!("no tickets in {effects:?}"))
}

#[test]
fn a_caller_that_leaves_during_a_redeem_is_answered_with_the_redeems_node() {
    let mut harness = Harness::new(4);
    let (dispatch, node, offer) = ticketed(&mut harness);
    let op = operation(1);
    assert_eq!(harness.engine.state(op), Some(OperationState::WaitingNode));
    // The caller leaves while the dispatch, unknown to the engine, redeems an offer.
    harness.engine.cancel(op, UnixMs(15));
    let effects = harness.engine.take_effects();
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Abort { .. }))
    );
    assert!(settled(&effects).is_none(), "{effects:?}");
    // The redeem's answer was lost: the caller learns of the attempt, so its quota charge stays,
    // and the attempt is ended at its node.
    let effects = harness.result(
        DispatchResult::Tickets {
            operation: op,
            dispatch,
            outcome: TicketsOutcome::Redeemed {
                offer: Box::new(offer),
                outcome: CallOutcome::Unknown(TimeoutSnafu { what: "redeem" }.build()),
                refusals: Vec::new(),
            },
        },
        20,
    );
    assert_eq!(refused(&effects), Some(Err(&UNANSWERED)));
    assert_eq!(ledger(&effects), vec![node.clone()]);
    assert!(cancels(&harness.round(30), &node));
}

#[test]
fn an_offered_create_s_settlement_is_read_in_the_offer_s_phase() {
    let mut harness = Harness::new(4);
    let (dispatch, node, offer) = ticketed(&mut harness);
    let op = operation(1);
    harness.result(
        DispatchResult::Tickets {
            operation: op,
            dispatch,
            outcome: TicketsOutcome::Redeemed {
                offer: Box::new(offer),
                outcome: CallOutcome::Answered(accepted(op, false, 3)),
                refusals: Vec::new(),
            },
        },
        20,
    );
    assert_eq!(harness.engine.state(op), Some(OperationState::Committing));
    // The offer was gone by the time the create was admitted: legal in a create with an offer,
    // so the create goes on elsewhere, not failed as a request no node runs.
    let reply = rejected_in(
        op,
        RejectionCode::OfferInvalidOrExpired,
        RejectionPhase::CreateWithOffer,
        "no live offer for the operation",
    );
    let effects = harness.event(
        NodeEvent::Settled {
            node: node.clone(),
            reply,
        },
        30,
    );
    assert!(settled(&effects).is_none(), "{effects:?}");
    assert_eq!(harness.engine.state(op), Some(OperationState::Queued));
}

#[test]
fn a_caller_that_leaves_while_tickets_wait_is_answered_when_they_end() {
    let mut harness = Harness::new(4);
    let (dispatch, _, _) = ticketed(&mut harness);
    let op = operation(1);
    harness.engine.cancel(op, UnixMs(15));
    assert!(settled(&harness.engine.take_effects()).is_none());
    let effects = harness.result(
        DispatchResult::Tickets {
            operation: op,
            dispatch,
            outcome: TicketsOutcome::Aborted,
        },
        20,
    );
    assert_eq!(refused(&effects), Some(Err(&Reason::Cancelled)));
    assert!(ledger(&effects).is_empty());
    assert!(!harness.engine.fairness().holds(op));
}

#[test]
fn past_its_deadline_an_unknown_attempt_is_cancelled_until_its_node_answers_and_no_more() {
    let mut harness = Harness::new(1);
    let mut short = request(1, 64);
    short.not_after = UnixMs(1_000);
    harness.engine.submit(short, UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(timed_out(op, dispatch, node.clone()), 20);
    harness.beat(2_001);
    let effects = harness.round(2_001);
    assert!(cancels(&effects, &node));
    assert_eq!(
        refused(&effects),
        Some(Err(&Reason::Unplaced(Unplaced::OutcomeAmbiguous)))
    );
    // Unanswered, the cancel is sent again on its backoff, not every round.
    assert!(!cancels(&harness.round(2_101), &node));
    assert!(cancels(&harness.round(2_201), &node));
    harness.event(
        NodeEvent::Cancelled {
            node: node.clone(),
            operation: op,
            answer: Ok(CancelAnswer::Ended),
        },
        2_250,
    );
    assert_eq!(harness.engine.fairness().charge_phase(op), None);
    for now in (2_300..6_000).step_by(100) {
        harness.beat(now);
        let effects = harness.round(now);
        assert!(!cancels(&effects, &node), "at {now}: {effects:?}");
        assert!(settled(&effects).is_none(), "at {now}: {effects:?}");
    }
}

#[test]
fn only_a_create_that_left_no_sandbox_gives_its_quota_charge_back() {
    let ambiguous = Reason::Unplaced(Unplaced::OutcomeAmbiguous);
    let failed = Reason::Failed {
        class: FailureClass::Ambiguous,
        code: NodeErrorCode::Ambiguous,
        told: String::new(),
    };
    let node = testkit::key("node-0", 1);
    for (reason, attempted, left_none) in [
        (Reason::Unplaced(Unplaced::NoCapacity), true, true),
        (Reason::DeadlineExceeded, true, true),
        (Reason::Cancelled, false, true),
        // Its attempts ended: one that may still hold a sandbox makes the end ambiguous.
        (Reason::Cancelled, true, true),
        (ambiguous.clone(), true, false),
        (failed, true, false),
        // The engine stopped before it could say what it sent.
        (ambiguous, false, false),
    ] {
        let why = Unplaceable {
            attempts: attempted.then(|| node.clone()).into_iter().collect(),
            ..Unplaceable::before_any_attempt(reason)
        };
        assert_eq!(why.leaves_no_sandbox(), left_none, "{why:?}");
    }
}

// ---- what becomes of attempts

impl Harness {
    /// A cell where every create is sent to a node, none waits on tickets.
    fn direct(nodes: usize) -> Self {
        Self::with(
            nodes,
            PlacementSettings {
                offers_enabled: false,
                ..PlacementSettings::default()
            },
        )
    }

    /// Queues create `n` and sends it at `now`.
    fn sends(&mut self, n: u8, now: u64) -> (OperationId, u64, NodeKey) {
        self.sends_shape(n, 64, now)
    }

    /// Queues create `n` of `memory` and sends it at `now`.
    fn sends_shape(&mut self, n: u8, memory: u64, now: u64) -> (OperationId, u64, NodeKey) {
        self.engine.submit(request(n, memory), UnixMs(now)).unwrap();
        let (op, dispatch, node, _) = try_create(&self.round(now));
        assert_eq!(op, operation(n));
        (op, dispatch, node)
    }

    /// The channel to `node` ends; it stays a member.
    fn detaches(&mut self, node: &NodeKey, now: u64) -> Vec<Effect> {
        self.view.detach(node);
        self.event(NodeEvent::Detached { node: node.clone() }, now)
    }

    /// The channel to `node` is back with a full report.
    fn returns(&mut self, node: &NodeKey, now: u64) {
        self.reports(node, 1, 0, now, true);
        self.event(NodeEvent::Attached { node: node.clone() }, now);
    }

    /// `node` reports `committed` memory at capacity revision `revision`; with `anew`, on a new
    /// channel.
    fn reports(&mut self, node: &NodeKey, revision: u64, committed: u64, now: u64, anew: bool) {
        if anew {
            self.view.attach(node.clone(), UnixMs(now));
            let inventory = testkit::inventory(node.node_id.as_str(), node.incarnation_number());
            self.view
                .apply(node, &FactPayload::inventory(inventory), UnixMs(now))
                .unwrap();
        }
        let report = testkit::committed_report(revision, revision, committed);
        self.view
            .apply(node, &FactPayload::state(report), UnixMs(now))
            .unwrap();
    }

    /// The membership loses `node`.
    fn leaves(&mut self, node: &NodeKey, now: u64) {
        let mut membership = self.view.membership().clone();
        membership.remove(node);
        self.view.set_membership(membership);
        self.detaches(node, now);
    }

    fn charges(&self) -> usize {
        [
            ChargePhase::Admitted,
            ChargePhase::Creating,
            ChargePhase::Indeterminate,
        ]
        .into_iter()
        .map(|phase| self.engine.fairness().charges_in(phase))
        .sum()
    }

    /// Every file of the attempts equals one made anew from the attempts, and every charge that
    /// waits for a report is one.
    fn check_files(&self) {
        let mut made = Track::default();
        for (operation, op) in &self.engine.operations {
            let ends_at = op
                .request
                .not_after
                .plus(self.engine.settings.clock_skew_allowance_ms);
            let mut seen = BTreeSet::new();
            for attempt in op.attempts.iter().rev() {
                if seen.insert(&attempt.node) {
                    made.refile(
                        *operation,
                        &attempt.node,
                        &Filed::default(),
                        &attempt.filed(ends_at),
                    );
                }
            }
        }
        assert_eq!(self.engine.track.attempts_only(), made);
        for (operation, (node, _)) in self.engine.track.commits() {
            assert_eq!(
                self.engine.fairness().charge_phase(*operation),
                Some(ChargePhase::Creating),
                "{operation} at {node}"
            );
        }
    }
}

trait IncarnationNumber {
    fn incarnation_number(&self) -> u8;
}

impl IncarnationNumber for NodeKey {
    fn incarnation_number(&self) -> u8 {
        (1..=9)
            .find(|n| testkit::incarnation(*n) == self.incarnation)
            .unwrap()
    }
}

const UNANSWERED: Reason = Reason::Unplaced(Unplaced::OutcomeAmbiguous);
const HOST_FAULTS: Reason = Reason::Unplaced(Unplaced::HostFaults);

fn sends_nothing(effects: &[Effect]) -> bool {
    !effects
        .iter()
        .any(|effect| matches!(effect, Effect::TryCreate { .. } | Effect::Tickets { .. }))
}

fn host_fault(op: OperationId) -> wire::CreateReply {
    failed(op, wire::FailureClass::HostFault)
}

fn says(node: &NodeKey, op: OperationId, reply: Option<wire::CreateReply>) -> NodeEvent {
    NodeEvent::Query {
        node: node.clone(),
        operation: op,
        answer: Ok(reply),
    }
}

fn no_word(node: &NodeKey, op: OperationId) -> NodeEvent {
    NodeEvent::Query {
        node: node.clone(),
        operation: op,
        answer: TimeoutSnafu { what: "query" }.fail(),
    }
}

fn strays(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Stray { .. }))
        .count()
}

#[test]
fn a_retry_goes_to_another_node_and_the_budget_bounds_the_nodes_a_create_breaks() {
    let mut harness = Harness::new(3);
    let (op, dispatch, first) = harness.sends(1, 10);
    assert!(
        settled(&harness.result(answered(op, dispatch, first.clone(), host_fault(op)), 20))
            .is_none()
    );
    let (_, dispatch, second, _) = try_create(&harness.round(30));
    assert_ne!(first, second);
    let effects = harness.result(answered(op, dispatch, second.clone(), host_fault(op)), 40);
    assert_eq!(refused(&effects), Some(Err(&HOST_FAULTS)));
    assert_eq!(ledger(&effects), vec![first, second]);
    assert!(sends_nothing(&harness.round(50)));

    // With no retry the first fault is the end.
    let mut harness = Harness::with(
        3,
        PlacementSettings {
            create_retries: 0,
            ..PlacementSettings::default()
        },
    );
    let (op, dispatch, node) = harness.sends(1, 10);
    let effects = harness.result(answered(op, dispatch, node, host_fault(op)), 20);
    assert_eq!(refused(&effects), Some(Err(&HOST_FAULTS)));
}

#[test]
fn a_lone_node_that_failed_is_not_asked_again() {
    let mut harness = Harness::new(1);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(answered(op, dispatch, node, host_fault(op)), 20);
    let effects = harness.round(30);
    assert!(sends_nothing(&effects), "{effects:?}");
    assert_eq!(refused(&effects), Some(Err(&HOST_FAULTS)));
}

#[test]
fn an_attempt_found_creating_is_waited_for_until_its_deadline() {
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(timed_out(op, dispatch, node.clone()), 20);
    assert!(asks(&harness.round(30), &node, op));
    harness.event(says(&node, op, Some(accepted(op, false, 3))), 40);
    let end = 61_000;
    for now in (1_000..end).step_by(1_000) {
        harness.beat(now);
        let effects = harness.round(now);
        assert!(
            settled(&effects).is_none() && sends_nothing(&effects),
            "at {now}"
        );
        if asks(&effects, &node, op) {
            harness.event(says(&node, op, Some(accepted(op, false, 3))), now + 1);
        }
    }
    assert_eq!(harness.engine.state(op), Some(OperationState::Committing));
    harness.beat(end);
    let effects = harness.round(end);
    assert_eq!(refused(&effects), Some(Err(&UNANSWERED)));
    assert!(cancels(&effects, &node));
}

#[test]
fn an_attempt_first_unknown_then_admitted_spends_one_retry() {
    let mut harness = Harness::new(3);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(timed_out(op, dispatch, node.clone()), 20);
    harness.round(30);
    harness.event(says(&node, op, Some(accepted(op, false, 3))), 40);
    let effects = harness.event(
        NodeEvent::Settled {
            node: node.clone(),
            reply: host_fault(op),
        },
        50,
    );
    assert!(settled(&effects).is_none());
    let (_, dispatch, second, _) = try_create(&harness.round(60));
    assert_ne!(node, second);
    let effects = harness.result(answered(op, dispatch, second, accepted(op, true, 1)), 70);
    assert!(matches!(settled(&effects), Some(Ok(_))));
}

/// What a node pushes is taken as the end of a create only where it states one: anything less must
/// not take the create out of the table while its sandbox may start.
#[test]
fn a_push_that_states_no_end_leaves_the_create_open() {
    let mut harness = Harness::new(1);
    let (op, dispatch, node) = harness.sends(1, 10);
    let creating = accepted(op, false, 3);
    harness.result(answered(op, dispatch, node.clone(), creating.clone()), 20);
    let silent = wire::CreateReply {
        outcome: None,
        ..creating.clone()
    };
    let nameless = wire::CreateReply {
        operation_id: String::new(),
        ..accepted(op, true, 3)
    };
    let push = |harness: &mut Harness, reply, now| {
        let node = node.clone();
        harness.event(NodeEvent::Settled { node, reply }, now)
    };
    for (now, reply) in [(30, creating), (31, silent), (32, nameless)] {
        let effects = push(&mut harness, reply, now);
        assert!(settled(&effects).is_none(), "{effects:?}");
        assert_eq!(harness.engine.state(op), Some(OperationState::Committing));
    }
    // The node does not know what became of it: it is asked until it does.
    let unknown = wire::CreateReply {
        operation_id: op.to_string(),
        outcome: Some(wire::create_reply::Outcome::Indeterminate(
            wire::CreateIndeterminate::default(),
        )),
    };
    let effects = push(&mut harness, unknown, 40);
    assert!(settled(&effects).is_none());
    assert!(harness.engine.state(op).is_some());
    let mut asked = asks(&effects, &node, op);
    for now in (1_000..=10_000).step_by(1_000) {
        harness.beat(now);
        asked |= asks(&harness.round(now), &node, op);
    }
    assert!(asked);
    let effects = push(&mut harness, accepted(op, true, 3), 10_001);
    assert!(matches!(settled(&effects), Some(Ok(_))));
}

#[test]
fn a_certain_refusal_removes_the_doubt_of_an_unknown_attempt() {
    let mut harness = Harness::with(
        2,
        PlacementSettings {
            create_retries: 0,
            ..PlacementSettings::default()
        },
    );
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(timed_out(op, dispatch, node.clone()), 20);
    harness.round(30);
    let refusal = rejected(op, RejectionCode::CapacityUnavailable);
    let effects = harness.event(says(&node, op, Some(refusal)), 40);
    assert!(settled(&effects).is_none());
    let (_, dispatch, second, _) = try_create(&harness.round(50));
    let effects = harness.result(answered(op, dispatch, second, host_fault(op)), 60);
    assert_eq!(refused(&effects), Some(Err(&HOST_FAULTS)));
}

#[test]
fn what_the_nodes_refused_decides_how_an_unplaced_create_ends() {
    use RejectionCode::{
        CapacityUnavailable as Capacity, DuplicateConflict, NodeFault, SenderMismatch,
        SnapshotNotReady,
    };
    for (codes, ends) in [
        ([SenderMismatch, DuplicateConflict], Unplaced::Internal),
        ([SenderMismatch, Capacity], Unplaced::NoCapacity),
        (
            [SnapshotNotReady, SnapshotNotReady],
            Unplaced::SnapshotNotReady,
        ),
        ([SnapshotNotReady, Capacity], Unplaced::NoCapacity),
        ([Capacity, SnapshotNotReady], Unplaced::NoCapacity),
        ([NodeFault, SnapshotNotReady], Unplaced::HostFaults),
        (
            [SenderMismatch, SnapshotNotReady],
            Unplaced::SnapshotNotReady,
        ),
    ] {
        let mut harness = Harness::new(2);
        harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
        let mut now = 10;
        for code in codes {
            let (op, dispatch, node, _) = try_create(&harness.round(now));
            let effects = harness.result(
                answered(op, dispatch, node.clone(), rejected(op, code)),
                now + 1,
            );
            assert!(settled(&effects).is_none(), "{codes:?}: {effects:?}");
            let remembered = harness.remembered(&node);
            assert_eq!(remembered > 0, code == Capacity, "{code:?}");
            now += 10;
        }
        assert_eq!(
            refused(&harness.round(now)),
            Some(Err(&Reason::Unplaced(ends))),
            "{codes:?}"
        );
    }
}

#[test]
fn a_cancelled_unknown_create_is_not_retried_and_what_it_left_is_killed() {
    // Its cancel is answered; its cancel lapses, and the node speaks only then.
    for lapses in [false, true] {
        let mut harness = Harness::new(2);
        let mut short = request(1, 64);
        short.not_after = UnixMs(20_000);
        harness.engine.submit(short, UnixMs(0)).unwrap();
        let (op, dispatch, node, _) = try_create(&harness.round(10));
        harness.result(timed_out(op, dispatch, node.clone()), 20);
        harness.engine.cancel(op, UnixMs(25));
        assert_eq!(
            refused(&harness.engine.take_effects()),
            Some(Err(&UNANSWERED))
        );
        let last = if lapses { 40_000 } else { 5_000 };
        let mut cancelled = Vec::new();
        for now in (100..=last).step_by(100) {
            harness.beat(now);
            let effects = harness.round(now);
            assert!(sends_nothing(&effects), "at {now}: {effects:?}");
            if cancels(&effects, &node) {
                cancelled.push(now);
            }
        }
        // 20 s of budget, 1 s of skew, 5 s of grace: then the room is the tenant's again.
        assert_eq!(harness.charges(), usize::from(!lapses));
        if lapses {
            assert!(cancelled.iter().all(|at| *at <= 26_000), "{cancelled:?}");
        }
        let effects = if lapses {
            let reply = accepted(op, true, 3);
            harness.event(
                NodeEvent::Settled {
                    node: node.clone(),
                    reply,
                },
                last + 1,
            )
        } else {
            harness.event(
                NodeEvent::Cancelled {
                    node: node.clone(),
                    operation: op,
                    answer: Ok(CancelAnswer::Ready),
                },
                last + 1,
            )
        };
        assert_eq!(strays(&effects), 1, "{effects:?}");
        harness.check_files();
    }
}

#[test]
fn a_node_that_can_hear_again_is_told_of_every_cancel_it_may_have_missed() {
    // It comes back on a new channel before or after the cancel lapsed, or speaks again on the
    // same one.
    for (back_at, new_channel) in [(25_900, true), (40_000, true), (40_000, false)] {
        let mut harness = Harness::direct(2);
        let mut short = request(1, 64);
        short.not_after = UnixMs(20_000);
        harness.engine.submit(short, UnixMs(0)).unwrap();
        let (op, dispatch, node, _) = try_create(&harness.round(10));
        harness.result(timed_out(op, dispatch, node.clone()), 20);
        harness.engine.cancel(op, UnixMs(25));
        harness.engine.take_effects();
        if new_channel {
            harness.detaches(&node, 30);
        }
        let other = if node == testkit::key("node-0", 1) {
            testkit::key("node-1", 1)
        } else {
            testkit::key("node-0", 1)
        };
        for now in (100..back_at).step_by(100) {
            harness.view.heard(&other, UnixMs(now));
            harness.round(now);
        }
        if new_channel {
            harness.returns(&node, back_at);
        } else {
            harness.view.heard(&node, UnixMs(back_at));
        }
        let effects = harness.round(back_at + 1);
        assert!(cancels(&effects, &node), "back at {back_at}: {effects:?}");
        let effects = harness.event(
            NodeEvent::Cancelled {
                node: node.clone(),
                operation: op,
                answer: Ok(CancelAnswer::Ready),
            },
            back_at + 10,
        );
        assert_eq!(strays(&effects), 1);
        harness.check_files();
    }
}

#[test]
fn a_create_on_a_node_that_left_goes_on_and_leaves_no_charge() {
    let mut harness = Harness::direct(4);
    // One placed and not yet reported, one its node still builds, one with no answer.
    let mut left = BTreeSet::new();
    for (n, answer) in [(1, Some(true)), (2, Some(false)), (3, None)] {
        let (op, dispatch, node) = harness.sends(n, u64::from(n) * 10);
        let result = match answer {
            Some(ready) => answered(op, dispatch, node.clone(), accepted(op, ready, 5)),
            None => timed_out(op, dispatch, node.clone()),
        };
        harness.result(result, u64::from(n) * 10 + 1);
        left.insert(node);
    }
    assert_eq!(harness.charges(), 3);
    for node in &left {
        harness.leaves(node, 50);
    }
    // The two with no end go to the nodes that stay, each told of at its old node at most once.
    let (mut told, mut placed) = (0, BTreeSet::new());
    for now in [60, 70].into_iter().chain((1_000..700_000).step_by(1_000)) {
        harness.beat(now);
        for effect in harness.round(now) {
            match effect {
                Effect::Cancel { node, .. } => {
                    assert!(left.contains(&node));
                    told += 1;
                }
                Effect::TryCreate {
                    operation: op,
                    dispatch,
                    node,
                    ..
                } => {
                    assert!(!left.contains(&node));
                    harness.result(
                        answered(op, dispatch, node.clone(), accepted(op, true, 6)),
                        now,
                    );
                    harness.reports(&node, 100 + now, 0, now, false);
                    placed.insert(op);
                }
                // What became of the one at the node that left.
                Effect::Ended { operation: op } => assert!(placed.contains(&op)),
                other => panic!("{other:?}"),
            }
        }
        if now == 70 {
            assert_eq!(harness.engine.fairness().charge_phase(operation(1)), None);
            assert_eq!(placed, BTreeSet::from([operation(2), operation(3)]));
        }
    }
    assert_eq!(told, 2);
    assert_eq!(harness.charges(), 0);
    assert_eq!(harness.engine.operations(), 0);
    harness.check_files();
}

#[test]
fn a_detached_node_is_lost_only_once_its_silent_beats_passed() {
    // Back after one second: it is asked, once, and nothing was given up.
    let mut harness = Harness::direct(2);
    let (op, dispatch, node) = harness.sends(1, 1);
    harness.result(timed_out(op, dispatch, node.clone()), 2);
    harness.detaches(&node, 3);
    harness.round(100);
    assert_eq!(
        harness.engine.state(op),
        Some(OperationState::Indeterminate)
    );
    harness.returns(&node, 1_000);
    let effects = harness.round(1_001);
    assert!(asks(&effects, &node, op), "{effects:?}");
    assert!(sends_nothing(&effects));

    // Gone: three beats of 5 s after it was last heard the create goes on.
    let mut harness = Harness::direct(2);
    let (op, dispatch, node) = harness.sends(1, 1);
    harness.result(timed_out(op, dispatch, node.clone()), 2);
    harness.detaches(&node, 3);
    let other = harness.view.attached().next().unwrap().clone();
    for now in (1_000..15_000).step_by(1_000).chain([14_999]) {
        harness.view.heard(&other, UnixMs(now));
        assert!(sends_nothing(&harness.round(now)), "at {now}");
        assert_eq!(
            harness.engine.state(op),
            Some(OperationState::Indeterminate)
        );
    }
    // The nodes are looked at ten times a second.
    harness.view.heard(&other, UnixMs(15_000));
    let mut effects = harness.round(15_099);
    effects.extend(harness.round(15_100));
    let (_, dispatch, second, _) = try_create(&effects);
    assert_eq!(second, other);
    let effects = harness.result(
        answered(op, dispatch, second, accepted(op, true, 1)),
        15_110,
    );
    assert!(matches!(settled(&effects), Some(Ok(_))));
    harness.check_files();
}

#[test]
fn an_attempt_whose_call_ends_after_its_node_detached_is_passed_over() {
    let mut harness = Harness::direct(2);
    let (op, dispatch, node) = harness.sends(1, 1);
    harness.detaches(&node, 2);
    harness.result(timed_out(op, dispatch, node.clone()), 3);
    let other = harness.view.attached().next().unwrap().clone();
    harness.view.heard(&other, UnixMs(15_000));
    let mut effects = harness.round(15_000);
    effects.extend(harness.round(15_001));
    assert_eq!(try_create(&effects).2, other);
}

#[test]
fn silence_alone_or_no_answer_alone_is_no_loss() {
    // It answers its questions and sends no report.
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(
        answered(op, dispatch, node.clone(), accepted(op, false, 3)),
        20,
    );
    for now in (1_000..31_000).step_by(500) {
        let effects = harness.round(now);
        assert!(sends_nothing(&effects), "at {now}: {effects:?}");
        if asks(&effects, &node, op) {
            harness.event(says(&node, op, Some(accepted(op, false, 3))), now + 1);
        }
    }
    assert_eq!(harness.engine.state(op), Some(OperationState::Committing));

    // It reports and answers no question.
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(timed_out(op, dispatch, node.clone()), 20);
    for now in (1_000..31_000).step_by(500) {
        if now % 4_000 == 0 {
            harness.beat(now);
        }
        let effects = harness.round(now);
        assert!(sends_nothing(&effects), "at {now}: {effects:?}");
        if asks(&effects, &node, op) {
            harness.event(no_word(&node, op), now + 1);
        }
    }
    assert_eq!(
        harness.engine.state(op),
        Some(OperationState::Indeterminate)
    );
}

#[test]
fn a_silent_node_that_answers_nothing_is_lost_with_what_it_took() {
    // It took the create, or gave no answer to it.
    for took in [true, false] {
        let mut harness = Harness::new(2);
        let (op, dispatch, node) = harness.sends(1, 10);
        let result = if took {
            answered(op, dispatch, node.clone(), accepted(op, false, 3))
        } else {
            timed_out(op, dispatch, node.clone())
        };
        harness.result(result, 20);
        let other = harness
            .view
            .attached()
            .find(|key| **key != node)
            .unwrap()
            .clone();
        let mut moved = None;
        for now in (500..30_000).step_by(500) {
            harness.view.heard(&other, UnixMs(now));
            let effects = harness.round(now);
            if asks(&effects, &node, op) {
                harness.event(no_word(&node, op), now + 1);
            }
            if !sends_nothing(&effects) {
                assert_eq!(try_create(&effects).2, other);
                moved = Some(now);
                break;
            }
        }
        let moved = moved.unwrap();
        assert!((15_000..=17_500).contains(&moved), "took {took}: {moved}");
        // Both nodes lost: out of nodes, it ends, and does not wait for its deadline.
        let (mut end, mut now) = (None, moved);
        while end.is_none() && now < 59_000 {
            now += 500;
            let effects = harness.round(now);
            for lost in [&node, &other] {
                if asks(&effects, lost, op) {
                    harness.event(no_word(lost, op), now + 1);
                }
            }
            end = refused(&effects).map(|outcome| outcome.err().cloned());
            if now == moved + 500 {
                harness.engine.take_effects();
                let dispatch = harness.engine.operations[&op].dispatch.unwrap();
                harness.result(timed_out(op, dispatch, other.clone()), now);
            }
        }
        assert_eq!(end, Some(Some(UNANSWERED)), "took {took}");
        assert!(now < 40_000, "{now}");
        harness.check_files();
    }
}

#[test]
fn one_question_without_an_answer_tells_of_every_attempt_at_a_silent_node() {
    // More attempts than a round has questions, all at one node.
    const OPEN: u8 = 200;
    let mut harness = Harness::new(1);
    for n in 1..=OPEN {
        let (op, dispatch, node) = harness.sends_shape(n, 1, 10);
        harness.result(answered(op, dispatch, node, accepted(op, false, 1)), 20);
    }
    let node = testkit::key("node-0", 1);
    // It speaks last at 10 s, and one question sent after that gets no answer.
    harness.beat(10_000);
    let first = operation(1);
    let mut asked = false;
    for now in (10_500..25_000).step_by(500) {
        let effects = harness.round(now);
        assert!(!cancels(&effects, &node), "at {now}");
        if !asked && asks(&effects, &node, first) {
            harness.event(no_word(&node, first), now + 1);
            asked = true;
        }
    }
    assert!(asked);
    // One look at the node ends them all.
    let mut effects = harness.round(25_000);
    effects.extend(harness.round(25_100));
    let told: BTreeSet<OperationId> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Cancel { operation, .. } => Some(*operation),
            _ => None,
        })
        .collect();
    assert_eq!(told.len(), usize::from(OPEN));
    harness.check_files();
}

#[test]
fn a_node_that_takes_channels_and_drops_them_is_lost_like_one_that_takes_none() {
    let mut harness = Harness::direct(2);
    let (op, dispatch, node) = harness.sends(1, 1);
    harness.result(timed_out(op, dispatch, node.clone()), 2);
    harness.detaches(&node, 3);
    let other = harness.view.attached().next().unwrap().clone();
    let mut moved = None;
    for now in (1_000..30_000).step_by(1_000) {
        harness.view.heard(&other, UnixMs(now));
        // A channel opens, carries nothing, and ends.
        harness.view.attach(node.clone(), UnixMs(now));
        harness.event(NodeEvent::Attached { node: node.clone() }, now);
        let mut effects = harness.round(now + 100);
        if asks(&effects, &node, op) {
            harness.event(no_word(&node, op), now + 200);
        }
        effects.extend(harness.detaches(&node, now + 300));
        effects.extend(harness.round(now + 400));
        if !sends_nothing(&effects) {
            assert_eq!(try_create(&effects).2, other);
            moved = Some(now);
            break;
        }
    }
    assert_eq!(moved, Some(15_000));
    harness.check_files();
}

#[test]
fn a_create_its_node_took_as_it_left_goes_on_elsewhere_at_once() {
    let mut harness = Harness::direct(2);
    let (op, dispatch, node) = harness.sends(1, 1);
    harness.leaves(&node, 2);
    harness.round(3);
    // Its answer was on the way.
    harness.result(
        answered(op, dispatch, node.clone(), accepted(op, false, 3)),
        4,
    );
    let effects = harness.round(5);
    assert_ne!(try_create(&effects).2, node);
    assert!(cancels(&effects, &node), "{effects:?}");
    harness.check_files();
}

#[test]
fn an_attempt_that_ended_while_its_channel_was_away_is_heard_of_when_it_is_back() {
    for (class, retried) in [
        (wire::FailureClass::HostFault, true),
        (wire::FailureClass::Ambiguous, false),
    ] {
        let mut harness = Harness::new(2);
        let (op, dispatch, node) = harness.sends(1, 10);
        harness.result(
            answered(op, dispatch, node.clone(), accepted(op, false, 3)),
            20,
        );
        harness.detaches(&node, 30);
        harness.returns(&node, 500);
        assert!(asks(&harness.round(501), &node, op));
        let effects = harness.event(says(&node, op, Some(failed(op, class))), 510);
        let next = harness.round(520);
        if retried {
            assert!(settled(&effects).is_none());
            assert_ne!(try_create(&next).2, node);
        } else {
            assert!(matches!(
                refused(&effects),
                Some(Err(Reason::Failed {
                    class: FailureClass::Ambiguous,
                    ..
                }))
            ));
            assert!(sends_nothing(&next));
        }
    }
}

/// Create 1 of `harness` was passed over at a node that has no record of it, and is at another:
/// the first node, then the present dispatch and its node.
fn passed_over(harness: &mut Harness) -> (OperationId, NodeKey, u64, NodeKey) {
    let (op, dispatch, first) = harness.sends(1, 10);
    harness.result(timed_out(op, dispatch, first.clone()), 20);
    harness.round(30);
    harness.event(says(&first, op, None), 40);
    let effects = harness.round(50);
    assert!(cancels(&effects, &first));
    let (_, dispatch, second, _) = try_create(&effects);
    (op, first, dispatch, second)
}

#[test]
fn a_create_that_ends_for_another_reason_tells_of_an_attempt_that_may_still_start() {
    let guest = |op| failed(op, wire::FailureClass::GuestFault);
    let invalid = |op| rejected(op, RejectionCode::InvalidRequest);
    for ends in [guest, invalid] {
        // The first node answered its cancel, or did not.
        for known in [false, true] {
            let mut harness = Harness::new(3);
            let (op, first, dispatch, second) = passed_over(&mut harness);
            if known {
                harness.event(
                    NodeEvent::Cancelled {
                        node: first.clone(),
                        operation: op,
                        answer: Ok(CancelAnswer::Ended),
                    },
                    55,
                );
            }
            let effects = harness.result(answered(op, dispatch, second.clone(), ends(op)), 60);
            let Some(Err(why)) = settled(&effects) else {
                panic!("not refused: {effects:?}");
            };
            assert_eq!(why.reason != UNANSWERED, known, "{why:?}");
            assert_eq!(why.leaves_no_sandbox(), known);
            assert_eq!(why.attempts, [first, second]);
        }
    }
}

#[test]
fn a_node_whose_clock_runs_ahead_costs_a_create_nothing_and_is_tripped() {
    // The node says that the deadline passed, or that it holds a cancel: neither ends a create
    // whose own replica has time left and heard no cancel.
    for code in [
        RejectionCode::RequestDeadlineExceeded,
        RejectionCode::CreateCancelled,
    ] {
        let mut harness = Harness::new(2);
        let (op, dispatch, ahead) = harness.sends(1, 10);
        let before = PLACEMENT_METRICS.clock_skew_refusals_total.get(());
        let effects = harness.result(
            answered(op, dispatch, ahead.clone(), rejected(op, code)),
            20,
        );
        assert!(settled(&effects).is_none(), "{effects:?}");
        let (_, dispatch, other, _) = try_create(&harness.round(30));
        assert_ne!(other, ahead);
        let effects = harness.result(answered(op, dispatch, other, accepted(op, true, 1)), 40);
        assert!(matches!(settled(&effects), Some(Ok(_))));
        let skewed = code == RejectionCode::RequestDeadlineExceeded;
        assert_eq!(harness.board.is_empty(), !skewed);
        let counted = PLACEMENT_METRICS.clock_skew_refusals_total.get(()) - before;
        assert!(counted >= u64::from(skewed));
    }
    // Clocks may differ by a second: a refusal that close to the deadline tells nothing.
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    let late = rejected(op, RejectionCode::RequestDeadlineExceeded);
    harness.result(answered(op, dispatch, node, late), 59_000);
    assert!(harness.board.is_empty());
}

/// A node with no place for a create's ticket is asked again after the wait it named and not
/// before, so the create comes to the nodes behind it and not to the same three for ever.
#[test]
fn a_create_whose_ticket_found_no_place_goes_to_the_nodes_behind_it() {
    let mut harness = Harness::new(4);
    let op = operation(1);
    let refuses = |harness: &mut Harness, dispatch, nodes: &[NodeKey], now| {
        let busy = NodeRejection::new(
            RejectionCode::NodeBusy,
            RejectionPhase::TicketAdmission,
            "every place is taken",
        );
        let refusals = nodes.iter().map(|node| (node.clone(), busy.clone()));
        let outcome = TicketsOutcome::Reprobe {
            refusals: refusals
                .map(|(node, busy)| (node, busy.advising(700)))
                .collect(),
        };
        let told = DispatchResult::Tickets {
            operation: op,
            dispatch,
            outcome,
        };
        harness.result(told, now);
    };
    let (first, asked) = waiting(&mut harness);
    let all: BTreeSet<NodeKey> = harness.view.attached().cloned().collect();
    assert_eq!(asked.len(), 3);
    // Its places were taken: the next round's ticket goes to the one node that was not asked.
    refuses(&mut harness, first, &asked, 20);
    let (second, last) = tickets_for(&harness.round(110), op).expect("a node is left");
    let whole: BTreeSet<NodeKey> = asked.iter().chain(&last).cloned().collect();
    assert_eq!((last.len(), whole), (1, all));
    // It has none either: nothing is sent, and no round is woken, until a wait is over.
    refuses(&mut harness, second, &last, 120);
    harness.engine.take_wake();
    for now in [210, 700] {
        assert!(harness.round(now).is_empty(), "at {now}");
        assert_eq!(harness.engine.state(op), Some(OperationState::Queued));
        assert!(!harness.engine.take_wake());
    }
    let (_, again) = tickets_for(&harness.round(710), op).expect("the wait of three is over");
    assert_eq!(BTreeSet::from_iter(again), BTreeSet::from_iter(asked));
}

#[test]
fn a_node_that_refuses_tickets_as_busy_stays_open_and_one_that_refuses_creates_so_is_tripped() {
    let busy = |phase| NodeRejection::new(RejectionCode::NodeBusy, phase, "every place is taken");
    // Four waits of one tenant, each refused at the node: its places are taken.
    let mut harness = Harness::new(4);
    let (mut dispatch, node, _) = ticketed(&mut harness);
    let op = operation(1);
    for n in 1..=4u64 {
        let refusals = vec![(node.clone(), busy(RejectionPhase::TicketAdmission))];
        harness.result(
            DispatchResult::Tickets {
                operation: op,
                dispatch,
                outcome: TicketsOutcome::Reprobe { refusals },
            },
            n * 100,
        );
        assert_eq!(harness.engine.state(op), Some(OperationState::Queued));
        if n < 4 {
            (dispatch, _) = tickets_for(&harness.round(n * 100 + 50), op).expect("it waits again");
        }
    }
    assert!(harness.board.is_empty());
    // What the node can never do is remembered all the same.
    let never = NodeRejection::new(
        RejectionCode::StaticInfeasible,
        RejectionPhase::TicketAdmission,
        "larger than the node",
    );
    (dispatch, _) = tickets_for(&harness.round(500), op).expect("it waits again");
    harness.result(
        DispatchResult::Tickets {
            operation: op,
            dispatch,
            outcome: TicketsOutcome::Reprobe {
                refusals: vec![(node.clone(), never)],
            },
        },
        510,
    );
    assert_eq!(harness.remembered(&node), 1);
    assert!(harness.board.is_empty());

    // The same answer to a create says that the node starts nothing now.
    let mut harness = Harness::direct(1);
    let node = testkit::key("node-0", 1);
    for n in 1..=4u8 {
        let now = u64::from(n) * 10;
        let (op, dispatch, _) = harness.sends(n, now);
        let refusal = rejected(op, RejectionCode::NodeBusy);
        harness.result(answered(op, dispatch, node.clone(), refusal), now + 1);
    }
    assert_eq!(harness.board.census(UnixMs(50)).tripped, 1);
}

#[test]
fn the_late_word_of_a_channel_s_end_takes_nothing_of_the_next_channel() {
    let mut harness = Harness::new(1);
    let node = testkit::key("node-0", 1);
    // The channel ended and came back before the engine turned; what was sent since is of the new
    // one, and so is what the node did wrong since.
    let request = Arc::new(ResourceVector::of(&[("memory", 64)]).unwrap());
    harness
        .claims
        .claim(&node, operation(9), request, None, UnixMs(10));
    harness
        .board
        .weigh(&node, Answer::NoAnswer, &[], 0, UnixMs(10));
    harness.event(NodeEvent::Detached { node: node.clone() }, 20);
    assert_eq!(harness.claims.count(&node), 1);
    assert!(!harness.board.is_empty());
}

#[test]
fn an_attempt_its_node_has_no_record_of_is_cancelled_and_moves() {
    let mut harness = Harness::new(3);
    let (op, dispatch, first) = harness.sends(1, 10);
    harness.result(timed_out(op, dispatch, first.clone()), 20);
    harness.round(30);
    harness.event(says(&first, op, None), 40);
    // The create may still be on the wire: a cancel stops it.
    let effects = harness.round(50);
    assert!(cancels(&effects, &first));
    let (_, dispatch, second, _) = try_create(&effects);
    assert_ne!(first, second);
    // It spent the one retry: a second loss is the end, and the first may still have run.
    harness.result(timed_out(op, dispatch, second.clone()), 60);
    harness.round(70);
    let mut effects = harness.event(says(&second, op, None), 80);
    effects.extend(harness.round(90));
    assert_eq!(refused(&effects), Some(Err(&UNANSWERED)));
    assert_eq!(ledger(&effects), vec![first, second]);
}

#[test]
fn a_retry_that_finds_no_node_leaves_no_charge() {
    let mut harness = Harness::direct(1);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(timed_out(op, dispatch, node.clone()), 20);
    harness.event(says(&node, op, None), 30);
    // Admitted again, with its one node tried: nothing is sent, and the first attempt may run.
    let effects = harness.round(40);
    assert!(sends_nothing(&effects), "{effects:?}");
    assert_eq!(refused(&effects), Some(Err(&UNANSWERED)));
    assert_eq!(harness.charges(), 0);
}

#[test]
fn a_create_waits_for_a_node_no_longer_than_its_queue_time() {
    let short = |n| PlaceRequest {
        queue_until: UnixMs(50),
        ..request(n, 64)
    };
    // Queued: its time to find a node is over long before its own.
    let mut harness = Harness::new(0);
    harness.engine.submit(short(1), UnixMs(0)).unwrap();
    assert!(refused(&harness.round(49)).is_none());
    let effects = harness.round(50);
    assert_eq!(refused(&effects), Some(Err(&Reason::DeadlineExceeded)));

    // Sent in time: it goes on, for a start may take the rest of its caller's time.
    let mut harness = Harness::new(2);
    harness.engine.submit(short(1), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    assert!(refused(&harness.round(50)).is_none());
    assert!(refused(&harness.round(1_100)).is_none());
    // Refused after all, it does not wait again.
    let refusal = rejected(op, RejectionCode::CapacityUnavailable);
    let effects = harness.result(answered(op, dispatch, node, refusal), 1_110);
    assert_eq!(refused(&effects), Some(Err(&Reason::DeadlineExceeded)));
}

#[test]
fn a_create_whose_time_ends_says_whether_an_attempt_may_exist() {
    let expires = |harness: &mut Harness, now| {
        harness.engine.expire(operation(1), UnixMs(now));
        harness.engine.take_effects()
    };
    // Queued, nothing sent.
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let effects = expires(&mut harness, 5);
    assert_eq!(refused(&effects), Some(Err(&Reason::DeadlineExceeded)));

    // Sent.
    let mut harness = Harness::new(2);
    let (_, _, node) = harness.sends(1, 10);
    let effects = expires(&mut harness, 20);
    assert_eq!(refused(&effects), Some(Err(&UNANSWERED)));
    assert_eq!(ledger(&effects), vec![node]);

    // Refused, and queued again.
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    let refusal = rejected(op, RejectionCode::CapacityUnavailable);
    harness.result(answered(op, dispatch, node, refusal), 20);
    let effects = expires(&mut harness, 30);
    assert_eq!(refused(&effects), Some(Err(&Reason::DeadlineExceeded)));

    // Queued again after an attempt nobody knows the end of.
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(timed_out(op, dispatch, node.clone()), 20);
    harness.event(says(&node, op, None), 30);
    let effects = expires(&mut harness, 40);
    assert_eq!(refused(&effects), Some(Err(&UNANSWERED)));

    // Waiting on tickets: told once the wait ended, or once an offer is being redeemed.
    let mut harness = Harness::new(4);
    let (dispatch, node, offer) = ticketed(&mut harness);
    assert!(settled(&expires(&mut harness, 15)).is_none());
    let mut other = Harness::new(4);
    ticketed(&mut other);
    assert!(settled(&expires(&mut other, 15)).is_none());
    let ended = |outcome| DispatchResult::Tickets {
        operation: operation(1),
        dispatch,
        outcome,
    };
    let effects = harness.result(ended(TicketsOutcome::Aborted), 20);
    assert_eq!(refused(&effects), Some(Err(&Reason::DeadlineExceeded)));
    let effects = other.result(
        DispatchResult::Redeeming {
            operation: operation(1),
            dispatch,
            node: node.clone(),
            warm_sandbox: None,
        },
        20,
    );
    assert_eq!(refused(&effects), Some(Err(&UNANSWERED)));
    assert_eq!(ledger(&effects), vec![node.clone()]);
    // The redeem got its sandbox after all.
    let effects = other.result(
        ended(TicketsOutcome::Redeemed {
            offer: Box::new(offer),
            outcome: CallOutcome::Answered(accepted(operation(1), true, 3)),
            refusals: Vec::new(),
        }),
        30,
    );
    assert_eq!(strays(&effects), 1, "{effects:?}");
    other.check_files();
}

#[test]
fn a_create_never_sent_goes_back_to_the_queue_with_nothing_spent() {
    let mut harness = Harness::with(
        1,
        PlacementSettings {
            create_retries: 0,
            ..PlacementSettings::default()
        },
    );
    let (op, dispatch, node) = harness.sends(1, 10);
    let effects = harness.result(
        DispatchResult::Direct {
            operation: op,
            dispatch,
            node: node.clone(),
            outcome: CallOutcome::NotSent,
        },
        20,
    );
    assert!(settled(&effects).is_none());
    assert!(harness.claims.held(&node).is_none());
    // The same node is asked once its channel is back.
    let (_, dispatch, again, _) = try_create(&harness.round(30));
    assert_eq!(again, node);
    let effects = harness.result(answered(op, dispatch, node, accepted(op, true, 1)), 40);
    assert!(matches!(settled(&effects), Some(Ok(_))));
}

#[test]
fn one_create_that_cannot_be_sent_ends_alone() {
    let mut harness = Harness::new(3);
    for n in 1..=3 {
        let mut one = request(n, 16);
        if n == 2 {
            one.constraints.memory_backends = vec!["no such backend".to_owned()];
        }
        harness.engine.submit(one, UnixMs(0)).unwrap();
    }
    let effects = harness.round(10);
    let sent: Vec<OperationId> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::TryCreate { operation, .. } => Some(*operation),
            _ => None,
        })
        .collect();
    assert_eq!(sent, [operation(1), operation(3)]);
    assert!(refused(&effects).is_some_and(|outcome| outcome.is_err()));
    assert_eq!(harness.charges(), 2);
    harness.check_files();
}

#[derive(Clone, Debug)]
enum Step {
    Submit,
    Round,
    Answer(u8, u8),
    Offer(u8),
    Question(u8),
    CancelAnswer(u8),
    Leave(u8),
    Expire(u8),
    Detach(u8),
    Return(u8),
    Report(u8),
    Beat,
}

fn steps() -> impl proptest::strategy::Strategy<Value = Vec<(Step, u16)>> {
    use proptest::prelude::*;
    let step = prop_oneof![
        3 => Just(Step::Submit),
        4 => Just(Step::Round),
        5 => (any::<u8>(), 0u8..7).prop_map(|(n, how)| Step::Answer(n, how)),
        2 => (0u8..9).prop_map(Step::Offer),
        3 => (0u8..5).prop_map(Step::Question),
        2 => (0u8..4).prop_map(Step::CancelAnswer),
        1 => any::<u8>().prop_map(Step::Leave),
        1 => any::<u8>().prop_map(Step::Expire),
        1 => any::<u8>().prop_map(Step::Detach),
        1 => any::<u8>().prop_map(Step::Return),
        2 => any::<u8>().prop_map(Step::Report),
        2 => Just(Step::Beat),
    ];
    proptest::collection::vec((step, 0u16..3_000), 1..80)
}

fn offer_of(op: OperationId, node: &NodeKey) -> Offer {
    convert::offer(&wire::ReadyOffer {
        offer_id: "0190f1e2d3c47a5b8c6d7e8f90a1b2c9".to_owned(),
        offer_fence: 1,
        operation_id: op.to_string(),
        node_id: node.node_id.to_string(),
        instance_uid: node.incarnation.to_string(),
        resource_digest: vec![0; 32],
        generation: 1,
        remaining_ttl_ms: 1_000,
        warm_sandbox_id: String::new(),
    })
    .unwrap()
}

fn reply_kind(op: OperationId, how: u8) -> Option<wire::CreateReply> {
    Some(match how {
        0 => accepted(op, true, 3),
        1 => accepted(op, false, 3),
        2 => rejected(op, RejectionCode::CapacityUnavailable),
        3 => host_fault(op),
        4 => failed(op, wire::FailureClass::GuestFault),
        5 => rejected(op, RejectionCode::SenderMismatch),
        _ => return None,
    })
}

proptest::proptest! {
    /// Whatever arrives in whatever order: the files say what the attempts say, each caller is
    /// answered once, no create is sent while an attempt of it may still be taken as its own,
    /// and once the nodes rest nothing is held.
    #[test]
    fn whatever_arrives_the_files_equal_the_attempts_and_all_of_it_ends(steps in steps()) {
        let mut harness = Harness::new(3);
        let nodes: Vec<NodeKey> = harness.view.attached().cloned().collect();
        let mut now = 1u64;
        let mut submitted = 0u8;
        let mut calls: Vec<(OperationId, u64, NodeKey)> = Vec::new();
        let mut waits: Vec<(OperationId, u64, NodeKey)> = Vec::new();
        let mut questions: Vec<(NodeKey, OperationId)> = Vec::new();
        let mut cancelled: Vec<(NodeKey, OperationId)> = Vec::new();
        let mut answers = BTreeMap::<OperationId, usize>::new();
        let mut revision = 10u64;
        let step_all = steps
            .into_iter()
            .chain((0..700).map(|_| (Step::Round, 1_000)));
        for (n, (step, pause)) in step_all.enumerate() {
            now += u64::from(pause);
            let resting = pause == 1_000 && matches!(step, Step::Round) && n >= 80;
            let pick = |of: usize, by: u8| usize::from(by) % of.max(1);
            let effects = match step {
                Step::Submit => {
                    submitted += 1;
                    let mut one = request(submitted, 64);
                    one.arrival = UnixMs(now);
                    one.not_after = UnixMs(now + 30_000);
                    harness.engine.submit(one, UnixMs(now)).unwrap();
                    Vec::new()
                }
                Step::Round => harness.round(now),
                Step::Answer(which, how) if !calls.is_empty() => {
                    let (op, dispatch, node) = calls.swap_remove(pick(calls.len(), which));
                    let outcome = match reply_kind(op, how) {
                        Some(reply) => CallOutcome::Answered(reply),
                        None => CallOutcome::Unknown(TimeoutSnafu { what: "create" }.build()),
                    };
                    harness.result(
                        DispatchResult::Direct { operation: op, dispatch, node, outcome },
                        now,
                    )
                }
                Step::Offer(how) if !waits.is_empty() => {
                    let (op, dispatch, node) = waits.remove(0);
                    let ended = |outcome| DispatchResult::Tickets {
                        operation: op,
                        dispatch,
                        outcome,
                    };
                    match how {
                        7 => harness.result(ended(TicketsOutcome::Reprobe { refusals: Vec::new() }), now),
                        8 => harness.result(ended(TicketsOutcome::Dropped { refusals: Vec::new() }), now),
                        how => {
                            let mut effects = harness.result(
                                DispatchResult::Redeeming {
                                    operation: op,
                                    dispatch,
                                    node: node.clone(),
                                    warm_sandbox: None,
                                },
                                now,
                            );
                            let outcome = match reply_kind(op, how) {
                                Some(reply) => CallOutcome::Answered(reply),
                                None => CallOutcome::Unknown(TimeoutSnafu { what: "redeem" }.build()),
                            };
                            effects.extend(harness.result(
                                ended(TicketsOutcome::Redeemed {
                                    offer: Box::new(offer_of(op, &node)),
                                    outcome,
                                    refusals: Vec::new(),
                                }),
                                now,
                            ));
                            effects
                        }
                    }
                }
                Step::Question(how) if !questions.is_empty() => {
                    let (node, op) = questions.remove(0);
                    let event = match how {
                        4 => no_word(&node, op),
                        3 => says(&node, op, None),
                        how => says(&node, op, reply_kind(op, how)),
                    };
                    harness.event(event, now)
                }
                Step::CancelAnswer(how) if !cancelled.is_empty() => {
                    let (node, operation) = cancelled.remove(0);
                    let answer = match how {
                        0 => Ok(CancelAnswer::Ended),
                        1 => Ok(CancelAnswer::Ready),
                        _ => TimeoutSnafu { what: "cancel" }.fail(),
                    };
                    harness.event(NodeEvent::Cancelled { node, operation, answer }, now)
                }
                Step::Leave(which) if submitted > 0 => {
                    harness.engine.cancel(operation(1 + which % submitted), UnixMs(now));
                    harness.engine.take_effects()
                }
                Step::Expire(which) if submitted > 0 => {
                    harness.engine.expire(operation(1 + which % submitted), UnixMs(now));
                    harness.engine.take_effects()
                }
                Step::Detach(which) => {
                    let node = &nodes[pick(nodes.len(), which)];
                    if harness.view.is_attached(node) {
                        harness.detaches(node, now)
                    } else {
                        Vec::new()
                    }
                }
                Step::Return(which) => {
                    let node = &nodes[pick(nodes.len(), which)];
                    if !harness.view.is_attached(node) {
                        harness.returns(node, now);
                    }
                    harness.engine.take_effects()
                }
                Step::Report(which) => {
                    let node = &nodes[pick(nodes.len(), which)];
                    if harness.view.is_attached(node) {
                        revision += 1;
                        harness.reports(node, revision, 0, now, false);
                    }
                    Vec::new()
                }
                Step::Beat => {
                    harness.beat(now);
                    Vec::new()
                }
                _ => Vec::new(),
            };
            let mut effects = VecDeque::from(effects);
            while let Some(effect) = effects.pop_front() {
                match effect {
                    Effect::TryCreate { operation, dispatch, node, .. } => {
                        calls.push((operation, dispatch, node));
                    }
                    Effect::Tickets { operation, dispatch, tickets, .. } => {
                        waits.push((operation, dispatch, tickets[0].parts().node.clone()));
                    }
                    Effect::Abort { operation } => {
                        let at = waits.iter().position(|(waiting, _, _)| *waiting == operation);
                        let (_, dispatch, _) = waits.swap_remove(at.unwrap());
                        let outcome = TicketsOutcome::Aborted;
                        effects.extend(harness.result(
                            DispatchResult::Tickets { operation, dispatch, outcome },
                            now,
                        ));
                    }
                    Effect::Query { node, operation } => questions.push((node, operation)),
                    Effect::Cancel { node, operation, .. } => cancelled.push((node, operation)),
                    Effect::Settle { operation, outcome, ended } => {
                        *answers.entry(operation).or_default() += 1;
                        // While an attempt may have left a sandbox no other end is told.
                        if let (Err(why), false) = (&outcome, ended) {
                            proptest::prop_assert_eq!(&why.reason, &UNANSWERED);
                        }
                    }
                    _ => {}
                }
            }
            if resting {
                // The worker bounds every call, and the nodes that are here report.
                for (operation, dispatch, node) in std::mem::take(&mut calls) {
                    for effect in harness.result(timed_out(operation, dispatch, node), now) {
                        if let Effect::Settle { operation, .. } = effect {
                            *answers.entry(operation).or_default() += 1;
                        }
                    }
                }
                for (operation, dispatch, _) in std::mem::take(&mut waits) {
                    let outcome = TicketsOutcome::Reprobe { refusals: Vec::new() };
                    let ended = DispatchResult::Tickets { operation, dispatch, outcome };
                    for effect in harness.result(ended, now) {
                        if let Effect::Settle { operation, .. } = effect {
                            *answers.entry(operation).or_default() += 1;
                        }
                    }
                }
                questions.clear();
                cancelled.clear();
                for node in nodes.iter().filter(|node| harness.view.is_attached(node)).cloned().collect::<Vec<_>>() {
                    revision += 1;
                    harness.reports(&node, revision, 0, now, false);
                }
            }
            if n < 90 || n % 100 == 0 {
                harness.check_files();
            }
        }
        harness.check_files();
        proptest::prop_assert_eq!(harness.engine.operations(), 0);
        proptest::prop_assert_eq!(harness.charges(), 0);
        proptest::prop_assert_eq!(answers.len(), usize::from(submitted));
        proptest::prop_assert!(answers.values().all(|count| *count == 1));
    }
}

#[test]
fn a_node_whose_count_began_again_leaves_no_charge_waiting() {
    let mut harness = Harness::direct(1);
    let node = testkit::key("node-0", 1);
    harness.reports(&node, 90, 0, 5, false);
    let (first, dispatch, _) = harness.sends(1, 10);
    harness.result(
        answered(first, dispatch, node.clone(), accepted(first, true, 100)),
        20,
    );
    // Another create is on its way when the node goes; its answer names the count before.
    let (late, dispatch, _) = harness.sends(2, 30);
    assert_eq!(harness.charges(), 2);
    harness.detaches(&node, 40);
    harness.reports(&node, 1, 64, 50, true);
    harness.event(NodeEvent::Attached { node: node.clone() }, 50);
    harness.round(60);
    assert_eq!(harness.engine.fairness().charge_phase(first), None);
    harness.result(
        answered(late, dispatch, node.clone(), accepted(late, true, 101)),
        70,
    );
    assert_eq!(harness.charges(), 0);
    assert!(harness.claims.held(&node).is_none());

    // A create sent after the fall waits for its own report again.
    let (next, dispatch, _) = harness.sends(3, 80);
    harness.result(
        answered(next, dispatch, node.clone(), accepted(next, true, 3)),
        90,
    );
    harness.reports(&node, 2, 128, 95, false);
    harness.round(100);
    assert_eq!(harness.charges(), 1);
    harness.reports(&node, 3, 192, 105, false);
    harness.round(110);
    assert_eq!(harness.charges(), 0);
    harness.check_files();
}

#[test]
fn a_charge_and_its_claim_stay_until_a_report_reaches_the_create() {
    let mut harness = Harness::direct(1);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(
        answered(op, dispatch, node.clone(), accepted(op, true, 2)),
        20,
    );
    for round in 1..=20 {
        let now = 20 + round * 100;
        harness.beat(now);
        harness.round(now);
        assert_eq!(harness.charges(), 1, "round {round}");
        let claimed = harness.claims.held(&node).unwrap();
        assert_eq!(claimed.get("memory"), 64, "round {round}");
    }
    harness.reports(&node, 2, 64, 2_100, false);
    harness.round(2_110);
    assert_eq!(harness.charges(), 0);
    assert!(harness.claims.held(&node).is_none());
}

// ---- what a round does with the nodes it knows

/// The dispatch and the tickets of `op` among `effects`.
fn tickets_for(effects: &[Effect], op: OperationId) -> Option<(u64, Vec<NodeKey>)> {
    effects.iter().find_map(|effect| match effect {
        Effect::Tickets {
            operation,
            dispatch,
            tickets,
            ..
        } if *operation == op => Some((
            *dispatch,
            tickets.iter().map(|t| t.parts().node.clone()).collect(),
        )),
        _ => None,
    })
}

/// The creates `effects` sends, by operation.
fn sent(effects: &[Effect]) -> Vec<(OperationId, u64, NodeKey)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::TryCreate {
                operation,
                dispatch,
                node,
                ..
            } => Some((*operation, *dispatch, node.clone())),
            _ => None,
        })
        .collect()
}

/// A cell of `nodes` where every node but the first has a member's place and no report yet.
fn one_reports(nodes: usize) -> (Harness, Vec<NodeKey>) {
    let mut harness = Harness::direct(nodes);
    let keys: Vec<NodeKey> = harness.view.attached().cloned().collect();
    harness.view = testkit::FedView::new();
    harness.view.set_membership(keys.iter().cloned().collect());
    harness.reports(&keys[0], 1, 0, 0, true);
    (harness, keys)
}

#[test]
fn a_member_that_never_reported_holds_no_room_and_stops_no_create() {
    let (mut harness, keys) = one_reports(2);
    // Its channel is open; its state is not known.
    harness.view.attach(keys[1].clone(), UnixMs(0));
    assert_eq!(harness.view.membership().len(), 2);
    harness.engine.submit(request(1, 64), UnixMs(1)).unwrap();
    let effects = harness.round(10);
    let (op, dispatch, node, _) = try_create(&effects);
    assert_eq!(node, keys[0], "only a node that reported is asked");
    assert_eq!(harness.view.totals().headroom.get("memory"), 256);
    assert_eq!(harness.view.live_nodes(), 1);
    let effects = harness.result(answered(op, dispatch, node, accepted(op, true, 2)), 20);
    assert!(matches!(settled(&effects), Some(Ok(_))));

    // It reports, holding 16: its room counts beside the other's from the next round.
    harness.reports(&keys[1], 1, 16, 30, true);
    harness.round(40);
    assert_eq!(harness.view.totals().headroom.get("memory"), 256 + 240);
    assert_eq!(harness.view.live_nodes(), 2);
}

#[test]
fn no_create_ends_for_good_before_most_of_the_cell_reported() {
    // A node that did not report yet may hold what the others cannot.
    let (mut harness, keys) = one_reports(10);
    harness.engine.submit(request(1, 1_000), UnixMs(1)).unwrap();
    for (at, key) in keys.iter().enumerate().take(8).skip(1) {
        harness.reports(key, 1, 0, 0, true);
        let effects = harness.round(10 * at as u64);
        assert!(effects.is_empty(), "{effects:?}");
        assert_eq!(
            harness.engine.state(operation(1)),
            Some(OperationState::Queued)
        );
    }
    harness.reports(&keys[8], 1, 0, 0, true);
    let effects = harness.round(100);
    assert_eq!(refused(&effects), Some(Err(&Reason::Unsupported)));

    // Where the others never report, it waits half a minute.
    let (mut harness, keys) = one_reports(10);
    harness.engine.submit(request(1, 1_000), UnixMs(1)).unwrap();
    harness.round(10);
    harness.beat(30_000);
    assert!(harness.round(30_009).is_empty());
    let effects = harness.round(30_010);
    assert_eq!(refused(&effects), Some(Err(&Reason::Unsupported)));
    // And from then on the cell that is seen decides.
    harness
        .engine
        .submit(request(2, 1_000), UnixMs(30_020))
        .unwrap();
    let effects = harness.round(30_030);
    assert_eq!(refused(&effects), Some(Err(&Reason::Unsupported)));
    assert_eq!(harness.view.live_nodes(), 1);
    assert_eq!(keys.len(), 10);
}

#[test]
fn with_offers_off_a_create_waits_for_a_node_with_room_and_asks_no_other() {
    let mut harness = Harness::with(
        3,
        PlacementSettings {
            offers_enabled: false,
            ..PlacementSettings::default()
        },
    );
    let keys: Vec<NodeKey> = harness.view.attached().cloned().collect();
    for key in &keys {
        harness.reports(key, 2, 256, 0, true);
    }
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    for round in 1..=10 {
        let effects = harness.round(100 * round);
        assert!(effects.is_empty(), "{effects:?}");
    }
    // One node frees room: the next round places the create there.
    harness.reports(&keys[1], 3, 128, 1_010, true);
    let (op, _, node, _) = try_create(&harness.round(1_100));
    assert_eq!((op, node), (operation(1), keys[1].clone()));
}

#[test]
fn a_node_that_joins_adds_its_room_and_stops_no_create() {
    let mut harness = Harness::direct(1);
    let first: Vec<NodeKey> = harness.view.attached().cloned().collect();
    let (op, dispatch, node) = harness.sends(1, 10);
    assert_eq!(node, first[0]);
    harness.result(answered(op, dispatch, node, accepted(op, true, 1)), 11);
    harness.round(12);
    assert_eq!(harness.view.totals().headroom.get("memory"), 256);

    let joined = testkit::key("node-new", 1);
    harness
        .view
        .set_membership([first[0].clone(), joined.clone()].into_iter().collect());
    // The round between its admission and its first report grants as before.
    let (op, dispatch, node) = harness.sends(2, 20);
    assert_eq!(node, first[0]);
    harness.result(answered(op, dispatch, node, accepted(op, true, 1)), 21);
    harness.reports(&joined, 1, 0, 30, true);
    let (_, _, _) = harness.sends(3, 40);
    assert_eq!(harness.view.live_nodes(), 2);
    assert_eq!(harness.view.totals().headroom.get("memory"), 512);
}

#[test]
fn a_resource_one_node_states_first_stops_no_create() {
    let mut harness = Harness::direct(1);
    let node: Vec<NodeKey> = harness.view.attached().cloned().collect();
    // The node now sells a resource that no other node, no tenant and no create names.
    let mut inventory = testkit::inventory(node[0].node_id.as_str(), 1);
    inventory.inventory_revision = 2;
    let catalog = inventory.catalog.as_mut().unwrap();
    let sandbox = catalog.descriptors.iter().find(|d| d.name == "sandbox");
    let mut entry = sandbox.unwrap().clone();
    entry.name = "accelerator".to_owned();
    catalog.descriptors.push(entry);
    let allocatable = inventory.allocatable.as_mut().unwrap();
    allocatable
        .entries
        .push(agentrun_fact_wire::node::v1::ResourceEntry {
            name: "accelerator".to_owned(),
            quantity: 4,
        });
    allocatable.entries.sort_by(|a, b| a.name.cmp(&b.name));
    harness
        .view
        .apply(&node[0], &FactPayload::inventory(inventory), UnixMs(5))
        .unwrap();
    harness.reports(&node[0], 2, 0, 6, false);
    let (_, _, asked) = harness.sends(1, 10);
    assert_eq!(asked, node[0]);
}

#[test]
fn four_rounds_of_one_create_each_send_and_place_one_each() {
    let mut harness = Harness::direct(2);
    let mut held: BTreeMap<NodeKey, (u64, u64)> = BTreeMap::new();
    for n in 1..=4u8 {
        let now = u64::from(n) * 100;
        harness.engine.submit(request(n, 64), UnixMs(now)).unwrap();
        let grants = sent(&harness.round(now));
        assert_eq!(grants.len(), 1, "round {n}");
        let (op, dispatch, node) = grants[0].clone();
        assert_eq!(op, operation(n));
        let of = held.entry(node.clone()).or_insert((1, 0));
        *of = (of.0 + 1, of.1 + 64);
        let (revision, committed) = *of;
        let effects = harness.result(
            answered(op, dispatch, node.clone(), accepted(op, true, revision)),
            now + 1,
        );
        assert!(matches!(settled(&effects), Some(Ok(_))), "round {n}");
        harness.reports(&node, revision, committed, now + 2, false);
        assert!(sent(&harness.round(now + 3)).is_empty(), "no grant is left");
        assert_eq!(harness.charges(), 0, "round {n}");
    }
}

#[test]
fn the_pressure_of_a_shape_is_the_room_some_node_has_for_it() {
    let mut harness = Harness::with(2, PlacementSettings::default());
    // 40 free on each node: 80 in all, more than either create asks for.
    let nodes: Vec<NodeKey> = harness.view.attached().cloned().collect();
    for node in &nodes {
        harness.reports(node, 2, 216, 1, false);
    }
    let (small, large) = (request(1, 32), request(2, 64));
    harness.engine.submit(small.clone(), UnixMs(2)).unwrap();
    let effects = harness.round(10);
    assert_eq!(sent(&effects).len(), 1, "32 fits a node now");
    assert_ne!(
        harness.engine.acquisition.pressure(&small.request),
        Pressure::High
    );
    let (op, dispatch, node) = sent(&effects)[0].clone();
    harness.result(
        answered(
            op,
            dispatch,
            node.clone(),
            rejected(op, RejectionCode::NodeBusy),
        ),
        11,
    );
    harness.engine.cancel(op, UnixMs(12));
    harness.round(13);
    harness.engine.submit(large.clone(), UnixMs(5_000)).unwrap();
    harness.beat(5_000);
    let effects = harness.round(5_001);
    assert!(sent(&effects).is_empty(), "no one node has 64: {effects:?}");
    let (_, asked) = tickets_for(&effects, operation(2)).unwrap();
    assert_eq!(asked.len(), 2);
    assert_eq!(
        harness.engine.acquisition.pressure(&large.request),
        Pressure::High
    );
    assert_ne!(
        harness.engine.acquisition.pressure(&small.request),
        Pressure::High,
        "the pressure of one shape is not another's"
    );
}

#[test]
fn a_refusal_for_good_is_asked_for_once_by_every_create_of_the_shape() {
    let mut harness = Harness::direct(1);
    let (op, dispatch, node) = harness.sends(1, 10);
    let effects = harness.result(
        answered(
            op,
            dispatch,
            node.clone(),
            rejected(op, RejectionCode::StaticInfeasible),
        ),
        11,
    );
    let mut ends = refused(&effects).map(|end| end.unwrap_err().clone());
    if ends.is_none() {
        ends = refused(&harness.round(12)).map(|end| end.unwrap_err().clone());
    }
    let first = ends.unwrap();

    harness.engine.submit(request(2, 64), UnixMs(20)).unwrap();
    let effects = harness.round(20);
    assert!(
        sent(&effects).is_empty(),
        "the same shape is not asked again"
    );
    assert_eq!(refused(&effects), Some(Err(&first)));
    assert!(ledger(&effects).is_empty(), "and names no attempt");

    let (_, _, asked) = harness.sends_shape(3, 32, 30);
    assert_eq!(asked, node, "another shape is");
}

#[test]
fn a_run_of_refusals_sends_the_create_to_tickets_at_nodes_it_has_not_tried() {
    // Six nodes look empty and refuse for want of room: what they report is behind.
    let mut harness = Harness::new(6);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let op = operation(1);
    let mut tried: Vec<NodeKey> = Vec::new();
    let mut now = 10;
    let waits = loop {
        let effects = harness.round(now);
        if let Some((_, nodes)) = tickets_for(&effects, op) {
            break nodes;
        }
        let (_, dispatch, node) = sent(&effects)[0].clone();
        assert!(!tried.contains(&node), "{node} was tried twice");
        tried.push(node.clone());
        assert!(tried.len() < 6, "it never waited");
        harness.result(
            answered(
                op,
                dispatch,
                node,
                rejected(op, RejectionCode::CapacityUnavailable),
            ),
            now + 1,
        );
        now += 10;
    };
    assert!(tried.len() > 1, "one refusal is no pressure");
    assert!(waits.iter().all(|node| !tried.contains(node)), "{waits:?}");
    assert_eq!(
        harness.engine.acquisition.pressure(&request(1, 64).request),
        Pressure::High
    );
    assert_eq!(
        harness.engine.operations[&op].retries_left,
        PlacementSettings::default().create_retries,
        "no retry is spent"
    );
}

#[test]
fn a_create_no_node_could_ever_hold_ends_at_once_beside_one_that_is_placed() {
    let mut harness = Harness::direct(2);
    harness.engine.submit(request(1, 1_000), UnixMs(0)).unwrap();
    harness.engine.submit(request(2, 64), UnixMs(0)).unwrap();
    let effects = harness.round(10);
    assert_eq!(refused(&effects), Some(Err(&Reason::Unsupported)));
    assert!(ledger(&effects).is_empty());
    let grants = sent(&effects);
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].0, operation(2));
}

#[test]
fn a_node_whose_channel_ends_ends_the_charge_that_waits_for_its_report() {
    let mut harness = Harness::direct(1);
    let (op, dispatch, node) = harness.sends(1, 10);
    let effects = harness.result(
        answered(op, dispatch, node.clone(), accepted(op, true, 9)),
        11,
    );
    assert!(matches!(settled(&effects), Some(Ok(_))));
    harness.round(12);
    assert_eq!(harness.charges(), 1, "it waits for the node's report");
    // The node's room left the total with its channel: a charge would be taken from the others'.
    harness.detaches(&node, 20);
    harness.round(21);
    assert_eq!(harness.charges(), 0);
    // It is back and holds the create in what it reports: nothing is charged a second time.
    harness.reports(&node, 9, 64, 30, true);
    harness.event(NodeEvent::Attached { node: node.clone() }, 30);
    harness.round(31);
    assert_eq!(harness.charges(), 0);
    assert_eq!(harness.view.totals().headroom.get("memory"), 256 - 64);
}

#[test]
fn a_retry_under_high_pressure_waits_at_the_nodes_it_did_not_try() {
    let mut harness = Harness::new(3);
    let (op, dispatch, first) = harness.sends(1, 10);
    // The cell fills while the create is under way: no node has room for it now.
    let nodes: Vec<NodeKey> = harness.view.attached().cloned().collect();
    for node in &nodes {
        harness.reports(node, 2, 200, 11, false);
    }
    harness.result(answered(op, dispatch, first.clone(), host_fault(op)), 12);
    let effects = harness.round(20);
    let (_, asked) = tickets_for(&effects, op).unwrap_or_else(|| panic!("{effects:?}"));
    let others: BTreeSet<NodeKey> = nodes.iter().filter(|n| **n != first).cloned().collect();
    assert_eq!(asked.into_iter().collect::<BTreeSet<_>>(), others);
}

fn unknown_direct(op: OperationId, dispatch: u64, node: &NodeKey) -> DispatchResult {
    DispatchResult::Direct {
        operation: op,
        dispatch,
        node: node.clone(),
        outcome: CallOutcome::Unknown(TimeoutSnafu { what: "try create" }.build()),
    }
}

/// An answer to an earlier dispatch of an operation that went back to the queue changes nothing
/// of its present one.
#[test]
fn an_answer_to_an_earlier_dispatch_does_not_end_the_present_one() {
    let mut harness = Harness::new(3);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, first, old, _) = try_create(&harness.round(10));
    let full = || rejected(op, RejectionCode::CapacityUnavailable);
    harness.result(answered(op, first, old.clone(), full()), 20);
    let (_, second, node, wire) = try_create(&harness.round(30));
    assert_eq!(wire.generation, 2);
    let effects = harness.result(answered(op, first, old, full()), 40);
    assert!(settled(&effects).is_none());
    assert_eq!(harness.engine.state(op), Some(OperationState::Committing));
    assert_eq!(harness.claims.held(&node).unwrap().get("memory"), 64);
    let effects = harness.result(answered(op, second, node, accepted(op, true, 1)), 50);
    assert!(matches!(settled(&effects), Some(Ok(_))));
}

/// Another create under an operation in use is refused, and the first goes on as it was asked.
#[test]
fn an_operation_names_one_create() {
    let mut harness = Harness::new(1);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    assert_eq!(
        harness.engine.submit(request(1, 128), UnixMs(1)),
        Err(Reason::Duplicate)
    );
    assert_eq!(harness.engine.load(tenant(0)).queued, 1);
    let effects = harness.round(10);
    let (_, _, node, _) = try_create(&effects);
    assert_eq!(harness.claims.held(&node).unwrap().get("memory"), 64);
    // It is admitted once: the next round has nothing to send.
    assert!(sends_nothing(&harness.round(20)));
    assert_eq!(
        harness.engine.fairness().charges_in(ChargePhase::Admitted),
        1
    );
}

/// The queue a tenant's limit is held to follows each create into it and out of it, and an ended
/// create is forgotten after its time.
#[test]
fn the_depth_of_a_queue_follows_each_create_and_an_ended_one_is_forgotten() {
    let mut harness = Harness::new(3);
    let queued = |harness: &Harness| harness.engine.load(tenant(0)).queued;
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    harness.engine.submit(request(2, 64), UnixMs(0)).unwrap();
    assert_eq!(queued(&harness), 2);
    let effects = harness.round(10);
    assert_eq!(queued(&harness), 0);
    let (op, dispatch, node, _) = try_create(&effects);
    let full = rejected(op, RejectionCode::CapacityUnavailable);
    harness.result(answered(op, dispatch, node, full), 20);
    assert_eq!(queued(&harness), 1);
    harness.engine.cancel(op, UnixMs(30));
    assert_eq!(queued(&harness), 0);
    let forgotten = 30 + FORGET_TERMINAL_AFTER_MS;
    harness.round(forgotten - 1);
    assert_eq!(harness.engine.state(op), Some(OperationState::Cancelled));
    harness.round(forgotten);
    assert_eq!(harness.engine.state(op), None);
    assert!(harness.engine.take_forgotten().contains(&op));
}

/// A create that came earlier goes first, whichever reached the engine first.
#[test]
fn a_tenant_s_creates_go_in_the_order_they_came() {
    let mut harness = Harness::new(1);
    for (n, arrival) in [(1, 500), (2, 100)] {
        let mut create = request(n, 64);
        create.arrival = UnixMs(arrival);
        harness.engine.submit(create, UnixMs(500)).unwrap();
    }
    let effects = harness.round(510);
    let sent: Vec<OperationId> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::TryCreate { operation, .. } => Some(*operation),
            _ => None,
        })
        .collect();
    assert_eq!(sent, vec![operation(2), operation(1)]);
}

/// The node of an attempt is on record before its call leaves, so a caller that leaves at once
/// is still told of it, the node is told to end it, and the operation is not forgotten while its
/// node owes an answer.
#[test]
fn an_attempt_is_on_record_before_its_call_leaves() {
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, _, node, _) = try_create(&harness.round(10));
    let recorded = &harness.engine.operations[&op];
    assert_eq!(recorded.attempts.len(), 1);
    assert_eq!(recorded.attempts[0].node, node);
    assert_eq!(recorded.attempts[0].knowledge, AttemptKnowledge::Sent);
    assert!(recorded.tried.contains(&node));

    harness.engine.cancel(op, UnixMs(11));
    let effects = harness.engine.take_effects();
    assert_eq!(refused(&effects), Some(Err(&UNANSWERED)));
    assert_eq!(ledger(&effects), vec![node.clone()]);
    assert!(cancels(&harness.round(20), &node));
    assert!(harness.engine.fairness().holds(op));
    // Its dispatch never told how the call went.
    harness.round(11 + FORGET_TERMINAL_AFTER_MS);
    assert_eq!(harness.engine.state(op), Some(OperationState::Cancelled));
}

/// A create a node's host failed starts over at another node: one retry spent, the first node on
/// record as tried and holding nothing of it.
#[test]
fn a_retry_starts_over_and_keeps_the_node_it_tried() {
    let mut harness = Harness::new(3);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    let retries = harness.engine.operations[&op].retries_left;
    harness.result(answered(op, dispatch, node.clone(), host_fault(op)), 20);
    let waiting = &harness.engine.operations[&op];
    assert_eq!(waiting.state, OperationState::Queued);
    assert_eq!(waiting.retries_left, retries - 1);
    assert_eq!(waiting.dispatch, None);
    assert!(waiting.tried.contains(&node));
    assert!(harness.claims.held(&node).is_none());
    assert_eq!(harness.engine.fairness().charge_phase(op), None);
}

/// Only what lets a create go elsewhere starts a round: one that waits for room waits for the
/// next arrival or tick, or a full cell would run round after round.
#[test]
fn a_create_back_in_the_queue_wakes_a_round_only_where_something_changed() {
    // No node has room, and offers are off.
    let mut harness = Harness::with(
        1,
        PlacementSettings {
            offers_enabled: false,
            ..PlacementSettings::default()
        },
    );
    harness.engine.submit(request(1, 200), UnixMs(0)).unwrap();
    harness.engine.submit(request(2, 200), UnixMs(0)).unwrap();
    let effects = harness.round(10);
    assert_eq!(effects.len(), 1, "one fits: {effects:?}");
    assert!(!harness.engine.take_wake());
    let (op, dispatch, node, _) = try_create(&effects);
    // A refusal says nothing of other nodes.
    let full = rejected(op, RejectionCode::CapacityUnavailable);
    harness.result(answered(op, dispatch, node, full), 20);
    assert_eq!(harness.engine.state(op), Some(OperationState::Queued));
    assert!(!harness.engine.take_wake());

    // A call that never left, and an attempt its node has no record of.
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    let unsent = DispatchResult::Direct {
        operation: op,
        dispatch,
        node,
        outcome: CallOutcome::NotSent,
    };
    harness.engine.take_wake();
    harness.result(unsent, 20);
    assert!(harness.engine.take_wake());
    let (_, dispatch, node, _) = try_create(&harness.round(30));
    harness.result(unknown_direct(op, dispatch, &node), 40);
    harness.round(50);
    harness.engine.take_wake();
    harness.event(says(&node, op, None), 60);
    assert_eq!(harness.engine.state(op), Some(OperationState::Queued));
    assert!(harness.engine.take_wake());
}

/// Whether an answered create is told to have no attempt left in doubt: with its answer, or later.
fn all_ended(effects: &[Effect], op: OperationId) -> Option<bool> {
    effects.iter().rev().find_map(|effect| match effect {
        Effect::Settle {
            operation, ended, ..
        } if *operation == op => Some(*ended),
        Effect::Ended { operation } if *operation == op => Some(true),
        _ => None,
    })
}

/// Whoever holds something for a create hears when nothing it sent is in doubt any more: with its
/// answer where nothing is, else once each attempt's end is known, and once.
#[test]
fn the_end_of_the_last_attempt_in_doubt_is_told_once() {
    // Cancelled in the queue; placed; refused for good.
    let mut harness = Harness::new(2);
    harness.engine.submit(request(1, 64), UnixMs(0)).unwrap();
    harness.engine.cancel(operation(1), UnixMs(1));
    let effects = harness.engine.take_effects();
    assert_eq!(all_ended(&effects, operation(1)), Some(true));
    let (op, dispatch, node) = harness.sends(2, 10);
    let effects = harness.result(answered(op, dispatch, node, accepted(op, true, 1)), 20);
    assert_eq!(all_ended(&effects, op), Some(true));

    // Its caller leaves while the call is out: told when the node said what became of it, the
    // late sandbox being a stray to kill.
    for says_what in [
        accepted(operation(3), true, 1),
        host_fault(operation(3)),
        rejected(operation(3), RejectionCode::CapacityUnavailable),
    ] {
        let mut harness = Harness::new(2);
        let (op, dispatch, node) = harness.sends(3, 10);
        harness.engine.cancel(op, UnixMs(20));
        let effects = harness.engine.take_effects();
        assert_eq!(all_ended(&effects, op), Some(false));
        assert_eq!(all_ended(&harness.round(30), op), None);
        let effects = harness.result(answered(op, dispatch, node, says_what), 40);
        assert_eq!(all_ended(&effects, op), Some(true));
        assert_eq!(all_ended(&harness.round(50), op), None);
    }
}

/// An operation that ended in doubt keeps its attempt; what its node says later ends the charge
/// and places nothing again.
#[test]
fn an_ambiguous_end_keeps_its_attempt_and_is_not_placed_again() {
    let mut harness = Harness::new(2);
    let mut short = request(1, 64);
    short.not_after = UnixMs(1_000);
    harness.engine.submit(short, UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(unknown_direct(op, dispatch, &node), 20);
    harness.beat(2_001);
    let effects = harness.round(2_001);
    assert_eq!(
        refused(&effects),
        Some(Err(&Reason::Unplaced(Unplaced::OutcomeAmbiguous)))
    );
    let retries = harness.engine.operations[&op].retries_left;
    let effects = harness.event(says(&node, op, Some(host_fault(op))), 2_010);
    assert!(settled(&effects).is_none() && sends_nothing(&effects));
    assert!(sends_nothing(&harness.round(2_020)));
    let ended = &harness.engine.operations[&op];
    assert_eq!(ended.state, OperationState::Failed);
    assert_eq!(ended.retries_left, retries);
    assert_eq!(ended.attempts.len(), 1);
    assert_eq!(harness.engine.fairness().charge_phase(op), None);
}

/// An ended create stays on record without its start, whoever still reads it.
#[test]
fn an_ended_create_keeps_no_start() {
    let big = |n: u8| {
        let mut create = request(n, 16);
        create.workload = vec![7; 64 << 10];
        create.constraints.origin = Some("s3-main".to_owned());
        create
    };
    let mut harness = Harness::new(2);
    // One is placed; one ends while its dispatch still holds it.
    harness.engine.submit(big(1), UnixMs(0)).unwrap();
    let (op, dispatch, node, _) = try_create(&harness.round(10));
    harness.result(answered(op, dispatch, node, accepted(op, true, 1)), 20);
    harness.engine.submit(big(2), UnixMs(20)).unwrap();
    let read = Arc::clone(&harness.engine.operations[&operation(2)].request);
    harness.engine.cancel(operation(2), UnixMs(30));
    for n in [1, 2] {
        let kept = &harness.engine.operations[&operation(n)].request;
        assert!(kept.workload.is_empty());
        assert_eq!(kept.constraints, PlacementConstraints::default());
        assert_eq!(kept.workload(), read.workload());
        assert_eq!(kept.shape(), read.shape());
        assert_eq!(kept.subjects(), read.subjects());
        assert_eq!(kept.not_after, read.not_after);
    }
    assert_eq!(read.workload.len(), 64 << 10);
}

/// The late sandbox of a caller that left is killed once, and its operation is forgotten after
/// its time.
#[test]
fn a_late_sandbox_s_operation_is_forgotten_after_its_time() {
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.engine.cancel(op, UnixMs(20));
    harness.engine.take_effects();
    let effects = harness.result(
        answered(op, dispatch, node.clone(), accepted(op, true, 2)),
        30,
    );
    assert_eq!(strays(&effects), 1);
    harness
        .view
        .apply(
            &node,
            &FactPayload::state(testkit::committed_report(2, 2, 64)),
            UnixMs(40),
        )
        .unwrap();
    let forgotten = 20 + FORGET_TERMINAL_AFTER_MS;
    assert!(!cancels(&harness.round(forgotten - 1), &node));
    assert!(harness.engine.state(op).is_some());
    harness.round(forgotten);
    assert_eq!(harness.engine.state(op), None);
}

/// The creates that wait on tickets are counted by shape, whatever ends each wait: a count that
/// drifted would hold its shape at high pressure for good.
#[test]
fn the_waiting_creates_of_a_shape_are_counted_as_they_come_and_go() {
    let mut harness = Harness::new(12);
    let nodes: Vec<NodeKey> = harness.view.attached().cloned().collect();
    for node in &nodes {
        harness.reports(node, 2, 216, 1, false);
    }
    // 40 free on each node, 480 in all, and 64 or 80 asked: every create is granted and waits.
    for n in 1..=7 {
        let memory = if n == 7 { 80 } else { 64 };
        harness
            .engine
            .submit(request(n, memory), UnixMs(2))
            .unwrap();
    }
    let effects = harness.round(10);
    let count = |harness: &Harness, memory| {
        let shape = request(0, memory).request;
        harness.engine.parked(&shape)
    };
    assert_eq!((count(&harness, 64), count(&harness, 80)), (6, 1));
    let (dispatch, _) = tickets_for(&effects, operation(1)).unwrap();
    // One has its caller leave, and one finds that nobody took its tickets.
    harness.engine.cancel(operation(2), UnixMs(11));
    let (left, _) = tickets_for(&effects, operation(2)).unwrap();
    for (n, dispatch) in [(1, dispatch), (2, left)] {
        harness.result(
            DispatchResult::Tickets {
                operation: operation(n),
                dispatch,
                outcome: TicketsOutcome::Reprobe {
                    refusals: Vec::new(),
                },
            },
            12,
        );
    }
    assert_eq!((count(&harness, 64), count(&harness, 80)), (4, 1));
    for n in 3..=7 {
        let (dispatch, _) = tickets_for(&effects, operation(n)).unwrap();
        harness.result(
            DispatchResult::Tickets {
                operation: operation(n),
                dispatch,
                outcome: TicketsOutcome::Reprobe {
                    refusals: Vec::new(),
                },
            },
            13,
        );
    }
    assert!(harness.engine.parked.is_empty());
}

/// A snapshot a node has not built yet says nothing of the next create of it: the same node is
/// asked again and serves it.
#[test]
fn a_snapshot_that_was_not_ready_is_asked_for_again() {
    let mut harness = Harness::new(1);
    let (op, dispatch, node) = harness.sends(1, 10);
    let early = rejected(op, RejectionCode::SnapshotNotReady);
    harness.result(answered(op, dispatch, node.clone(), early), 20);
    let effects = harness.round(30);
    assert_eq!(
        refused(&effects),
        Some(Err(&Reason::Unplaced(Unplaced::SnapshotNotReady)))
    );
    assert_eq!(harness.remembered(&node), 0);
    let (op, dispatch, again) = harness.sends(2, 40);
    assert_eq!(again, node);
    let effects = harness.result(answered(op, dispatch, node, accepted(op, true, 1)), 50);
    assert!(matches!(settled(&effects), Some(Ok(_))));
}

/// A caller that left a create whose node cannot be reached leaves its charge behind: a sandbox
/// may exist, until the node says otherwise or can start none any more.
#[test]
fn a_node_that_cannot_be_reached_keeps_the_charge_of_a_caller_that_left_until_its_time_is_over() {
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.result(unknown_direct(op, dispatch, &node), 20);
    harness.engine.cancel(op, UnixMs(30));
    let effects = harness.engine.take_effects();
    assert_eq!(ledger(&effects), vec![node.clone()]);
    for now in (1..=60).map(|second| second * 1_000) {
        harness.beat(now);
        for effect in harness.round(now) {
            if let Effect::Cancel {
                node, operation, ..
            } = effect
            {
                harness.event(
                    NodeEvent::Cancelled {
                        node,
                        operation,
                        answer: Err(TimeoutSnafu { what: "cancel" }.build()),
                    },
                    now,
                );
            }
        }
        assert_eq!(
            harness
                .engine
                .fairness()
                .charges_in(ChargePhase::Indeterminate),
            1
        );
        assert_eq!(harness.engine.state(op), Some(OperationState::Cancelled));
    }
    // Past its deadline the node starts nothing: a few cancels more, and what it may hold is for
    // its reports to say.
    let ends = 60_000 + harness.engine.settings().clock_skew_allowance_ms + CANCEL_GRACE_MS;
    for now in (61_000..90_000).step_by(1_000) {
        harness.beat(now);
        let effects = harness.round(now);
        assert!(now <= ends || !cancels(&effects, &node), "at {now}");
        // It is given up as the next one would be due.
        let over = now >= ends + CANCEL_BACKOFF_MAX_MS;
        assert_eq!(harness.charges(), usize::from(!over), "at {now}");
    }
}

/// Whoever leaves while a node has not answered yet would otherwise pay for a start nobody wants: the
/// node hears of it in the next round, and its answer meets what is known.
#[test]
fn a_create_whose_call_is_out_is_cancelled_as_its_caller_leaves() {
    let mut harness = Harness::new(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    harness.engine.cancel(op, UnixMs(11));
    let sent: Vec<_> = harness
        .round(12)
        .into_iter()
        .filter(|effect| matches!(effect, Effect::Cancel { .. }))
        .collect();
    assert!(
        matches!(&sent[..], [Effect::Cancel { node: at, operation, .. }] if *at == node && *operation == op),
        "{sent:?}"
    );
    assert!(!cancels(&harness.round(100), &node), "not every round");
    assert!(
        cancels(&harness.round(212), &node),
        "the node did not answer"
    );
    // It had started the sandbox meanwhile: that is killed, once.
    let effects = harness.result(
        answered(op, dispatch, node.clone(), accepted(op, true, 2)),
        220,
    );
    assert_eq!(strays(&effects), 1);
    let event = NodeEvent::Cancelled {
        node: node.clone(),
        operation: op,
        answer: Ok(CancelAnswer::Ready),
    };
    assert_eq!(strays(&harness.event(event, 230)), 0);
    assert!(!cancels(&harness.round(3_000), &node));
}

/// Two tenants may build under one key text, of a source both may read. What the one holds, sends or
/// takes is no stock of the other's.
#[test]
fn the_stock_of_a_tenant_does_not_move_the_builds_of_another() {
    let other = tenant(1);
    let build = |n| PlaceRequest {
        tenant: other,
        ..stock_build(n, "k1")
    };
    let mut harness = half_full(2, true);
    let nodes: Vec<NodeKey> = harness.view.attached().cloned().collect();
    let report = testkit::stock_report(2, 128, "k1", 5);
    harness.view.apply(&nodes[0], &report, UnixMs(1)).unwrap();
    for n in 1..=2 {
        harness.engine.submit(build(n), UnixMs(2)).unwrap();
    }
    let sent: BTreeSet<NodeKey> = picked(&harness.round(10)).into_iter().collect();
    assert_eq!(sent, nodes.iter().cloned().collect(), "one on each");

    // Whichever node the first tenant took stock from, the second's build goes where it would.
    let mut went = BTreeSet::new();
    for short in 0..3 {
        let mut harness = half_full(3, true);
        let nodes: Vec<NodeKey> = harness.view.attached().cloned().collect();
        for node in &nodes {
            let report = testkit::stock_report(2, 128, "k1", 1);
            harness.view.apply(node, &report, UnixMs(1)).unwrap();
            let stock = harness.view.stock_view(node).unwrap();
            harness.takes.open(node.clone(), stock.pulse.clone());
            harness.takes.publish(node, stock);
        }
        let mut others = nodes.clone();
        others.remove(short);
        let (board, key) = (&harness.board, stock_key("k1"));
        let taken = harness
            .takes
            .reserve(board, &key, &operation(9), &others, UnixMs(5));
        assert_eq!(taken.unwrap().node(), &nodes[short]);
        harness.engine.submit(build(1), UnixMs(5)).unwrap();
        went.extend(picked(&harness.round(10)));
    }
    assert_eq!(went.len(), 1, "{went:?}");
}

/// A census may read every node of a full cell, so a shape is observed once in a round, however many
/// of its creates the round grants.
#[test]
fn a_round_observes_a_shape_once() {
    let mut harness = Harness::new(3);
    let small = |n| request(n, 1);
    let shape = small(1).request;
    for n in 1..=5 {
        harness.engine.submit(small(n), UnixMs(0)).unwrap();
    }
    assert_eq!(picked(&harness.round(0)).len(), 5);
    // The second look at the shape starts the second in which it must stay recovered.
    harness.engine.submit(small(6), UnixMs(1_000)).unwrap();
    harness.round(1_000);
    assert_eq!(
        harness.engine.acquisition.pressure(&shape),
        Pressure::Suspect
    );
    harness.engine.submit(small(7), UnixMs(2_000)).unwrap();
    harness.round(2_000);
    assert_eq!(harness.engine.acquisition.pressure(&shape), Pressure::Low);

    // Creates that are each of a shape of their own have a bounded number of them counted.
    let mut harness = Harness::new(5);
    for n in 1..=40 {
        harness
            .engine
            .submit(request(n, u64::from(n)), UnixMs(0))
            .unwrap();
    }
    assert_eq!(picked(&harness.round(0)).len(), 40);
    assert_eq!(harness.engine.acquisition.len(), CENSUSES_PER_ROUND);
}

/// An ended create is kept for ten minutes, and a busy replica keeps hundreds of thousands: a round
/// that read each of them would grow longer for as long as creates come.
#[test]
fn a_round_reads_no_create_that_ended() {
    let mut harness = Harness::new(1);
    for n in 0u32..30_000 {
        let mut bytes = [9; 16];
        bytes[..4].copy_from_slice(&n.to_be_bytes());
        let operation = OperationId::from_uuid(Uuid::from_bytes(bytes));
        let create = PlaceRequest {
            operation,
            ..request(1, 1)
        };
        harness.engine.submit(create, UnixMs(0)).unwrap();
        harness.engine.cancel(operation, UnixMs(0));
    }
    harness.engine.take_effects();
    assert_eq!(harness.engine.track.ended(), 30_000);
    // Against the time of reading them once, on this host as it is now.
    let least = |mut run: Box<dyn FnMut() + '_>| {
        (0..20)
            .map(|_| {
                let began = std::time::Instant::now();
                run();
                began.elapsed()
            })
            .min()
            .unwrap()
    };
    let once = least(Box::new(|| {
        let answered = harness.engine.operations.values();
        let answered = answered.filter(|op| op.caller_answered()).count();
        assert_eq!(std::hint::black_box(answered), 30_000);
    }));
    let mut now = 10;
    let round = least(Box::new(|| {
        now += 1;
        assert!(harness.round(now).is_empty());
    }));
    assert!(
        round * 5 < once,
        "a round took {round:?}, reading them {once:?}"
    );
}

/// The drain ends: a create told that no node can ever hold it would not come back for that.
#[test]
fn a_create_only_a_draining_node_can_hold_waits_for_the_drain_to_end() {
    // The others hold it together and none of them alone.
    let mut harness = Harness::direct(6);
    let nodes: Vec<NodeKey> = harness.view.attached().cloned().collect();
    let mut large = testkit::inventory(nodes[0].node_id.as_str(), 1);
    large.inventory_revision = 2;
    for entry in &mut large.allocatable.as_mut().unwrap().entries {
        if entry.name == "memory" {
            entry.quantity = 1_024;
        }
    }
    let drains = |harness: &mut Harness, seq, draining, now| {
        let mut report = testkit::committed_report(seq, seq, 0);
        report.host = Some(testkit::host(draining));
        let state = FactPayload::state(report);
        harness.view.apply(&nodes[0], &state, UnixMs(now)).unwrap();
    };
    harness
        .view
        .apply(&nodes[0], &FactPayload::inventory(large), UnixMs(1))
        .unwrap();
    drains(&mut harness, 2, true, 1);
    harness.engine.submit(request(1, 1_000), UnixMs(5)).unwrap();
    for now in [10, 200, 1_000] {
        let effects = harness.round(now);
        assert!(effects.is_empty(), "{effects:?}");
    }
    drains(&mut harness, 3, false, 1_100);
    assert_eq!(try_create(&harness.round(1_110)).2, nodes[0]);
}

/// A create that waits for the one trial of a node goes on as the trial ends, not at the next tick.
#[test]
fn the_end_of_a_trial_wakes_a_round() {
    let mut harness = Harness::direct(1);
    let node = testkit::key("node-0", 1);
    for _ in 0..2 {
        harness
            .board
            .weigh(&node, Answer::NoAnswer, &[], 0, UnixMs(1));
    }
    let (op, dispatch, _) = harness.sends(1, 10);
    harness.engine.submit(request(2, 64), UnixMs(11)).unwrap();
    assert!(sends_nothing(&harness.round(20)));
    harness.engine.take_wake();
    let ready = accepted(op, true, 1);
    harness.result(answered(op, dispatch, node.clone(), ready), 30);
    assert!(harness.engine.take_wake());
    assert_eq!(try_create(&harness.round(31)).0, operation(2));
}

/// The time in the queue is told of each stay there: a node that is slow to refuse would look like
/// a queue that is slow to grant.
#[test]
fn a_create_s_time_in_the_queue_starts_anew_when_it_returns() {
    let mut harness = Harness::direct(2);
    let (op, dispatch, node) = harness.sends(1, 10);
    assert_eq!(harness.engine.operations[&op].queued_at, UnixMs(10));
    let refusal = rejected(op, RejectionCode::CapacityUnavailable);
    harness.result(answered(op, dispatch, node, refusal), 4_000);
    assert_eq!(harness.engine.operations[&op].queued_at, UnixMs(4_000));
}
