use agentrun_identity::NodeTag;
use agentrun_scheduling::{Share, WarmKeyText};

use super::*;
use crate::error::TimeoutSnafu;
use crate::testkit::{self, MEMORY as MEMORY_ORDINAL, occupancy, open_view, tenant};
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
        request: ResourceVector::of(&[("memory", memory), ("sandbox", 1)]).unwrap(),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        workload: b"{}".to_vec(),
        warm_key: None,
    }
}

struct Harness {
    engine: PlacementEngine,
    view: NodeView,
    board: FaultBoard,
    claims: InFlightClaims,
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
        }
    }

    fn round(&mut self, now: u64) -> Vec<Effect> {
        let mut ctx = Context {
            view: &mut self.view,
            board: &self.board,
            claims: &self.claims,
        };
        self.engine.round(&mut ctx, UnixMs(now)).unwrap();
        self.engine.take_effects()
    }

    fn result(&mut self, result: DispatchResult, now: u64) -> Vec<Effect> {
        let mut ctx = Context {
            view: &mut self.view,
            board: &self.board,
            claims: &self.claims,
        };
        self.engine.apply_result(result, &mut ctx, UnixMs(now));
        self.engine.take_effects()
    }

    fn event(&mut self, event: NodeEvent, now: u64) -> Vec<Effect> {
        let mut ctx = Context {
            view: &mut self.view,
            board: &self.board,
            claims: &self.claims,
        };
        self.engine.apply_event(event, &mut ctx, UnixMs(now));
        self.engine.take_effects()
    }

    /// Refreshes every node with a beat at `now`.
    fn beat(&mut self, now: u64) {
        let keys: Vec<NodeKey> = self.view.attached().cloned().collect();
        for key in keys {
            self.view.heard(&key, UnixMs(now));
        }
    }
}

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
            phase: 0,
            detail: String::new(),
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
            phase: 0,
            detail: "no egress worker version is active".to_owned(),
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
    assert_eq!(harness.claims.sum(&node, UnixMs(10)).get("memory"), 64);

    let effects = harness.result(
        answered(op, dispatch, node.clone(), accepted(op, true, 5)),
        20,
    );
    let Some(Ok(placed)) = settled(&effects) else {
        panic!("not placed: {effects:?}");
    };
    assert_eq!(placed.node, node);
    assert_eq!(placed.sandbox, sandbox());
    assert_eq!(harness.engine.state(op), Some(OperationState::Ready));
    assert_eq!(
        harness.engine.fairness().charge_phase(op),
        Some(ChargePhase::Creating)
    );

    // A report at the commit's capacity revision settles the charge and the claim.
    let mut report = testkit::full_report(2, 5, &[], &[]);
    report.totals.as_mut().unwrap().committed = Some(occupancy(&[(MEMORY_ORDINAL, 64)]));
    report.tenants = None;
    harness
        .view
        .apply(&node, &FactPayload::state(report), UnixMs(30))
        .unwrap();
    harness.round(40);
    assert_eq!(harness.engine.fairness().charge_phase(op), None);
    assert!(harness.claims.sum(&node, UnixMs(40)).is_empty());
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
    assert_eq!(harness.view.refusals(&first).unwrap().len(), 1);
    assert!(harness.claims.sum(&first, UnixMs(20)).is_empty());
    let (_, _, second, wire) = try_create(&harness.round(30));
    assert_ne!(first, second);
    assert_eq!(wire.generation, 2);
}

/// A build of stock under `key`.
fn stock_build(n: u8, key: &str) -> PlaceRequest {
    PlaceRequest {
        warm_key: Some(warm_key(key)),
        ..request(n, 1)
    }
}

fn warm_key(text: &str) -> WarmKeyText {
    WarmKeyText::parse(text).unwrap()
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
        let mut harness = half_full(3, direct);
        for n in 1..=6 {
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
            [2, 2, 2],
            "direct {direct}"
        );
        // Another key is spread on its own, and a pick counts for five seconds at most.
        let node = sent.keys().next().unwrap();
        let counted =
            |key: &str, at: u64| harness.claims.stock_sent(node, &warm_key(key), UnixMs(at));
        assert_eq!(counted("k1", 5_009), 2);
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
            }
            // No report shows the take when its replacement is placed: the nodes read alike.
            harness
                .claims
                .take(&nodes[short], warm_key("k1"), 2, UnixMs(5));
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

#[test]
fn a_node_at_its_warm_ceiling_comes_last_for_a_stock_build() {
    let mut harness = half_full(2, true);
    harness
        .engine
        .submit(stock_build(1, "k1"), UnixMs(0))
        .unwrap();
    let (op, dispatch, first, _) = try_create(&harness.round(10));
    harness.result(
        answered(
            op,
            dispatch,
            first.clone(),
            rejected(op, RejectionCode::WarmCeiling),
        ),
        20,
    );
    // The refused build tries the other node anyway; builds of other keys are told by the mark.
    for n in 2..=8 {
        harness
            .engine
            .submit(stock_build(n, &format!("k{n}")), UnixMs(20))
            .unwrap();
    }
    let sent = picked(&harness.round(30));
    assert_eq!(sent.len(), 8);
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
    // The create fails with the node's code and its detail, which the caller reads.
    assert_eq!(
        refused(&effects),
        Some(Err(&Reason::Rejected {
            code: RejectionCode::InvalidRequest,
            detail: "a workload is 1 byte to 64 KiB".to_owned(),
        }))
    );
    assert_eq!(harness.engine.state(op), Some(OperationState::Failed));
    assert!(!harness.engine.fairness().holds(op));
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
    let Some(Err(Reason::Rejected { code, detail })) = refused(&effects) else {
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
        Some(Err(&Reason::Cancelled))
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
    let effects = harness.round(30);
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Cancel { node: target, .. } if *target == node))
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
        let mut report = testkit::full_report(2, 2, &[], &[]);
        report.totals.as_mut().unwrap().committed = Some(occupancy(&[(MEMORY_ORDINAL, 10)]));
        report.tenants = None;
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
        Some(Err(&Reason::Cancelled))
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
    let mut big = request(1, 250);
    big.request = ResourceVector::of(&[("memory", 250), ("sandbox", 1)]).unwrap();
    let keys: Vec<NodeKey> = harness.view.attached().cloned().collect();
    for key in &keys {
        let mut report = testkit::full_report(2, 2, &[], &[]);
        report.totals.as_mut().unwrap().committed = Some(occupancy(&[(MEMORY_ORDINAL, 10)]));
        report.tenants = None;
        harness
            .view
            .apply(key, &FactPayload::state(report), UnixMs(1))
            .unwrap();
    }
    harness.engine.submit(big, UnixMs(1)).unwrap();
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
    (dispatch, node, offer)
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
    assert_eq!(refused(&effects), Some(Err(&Reason::Cancelled)));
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
