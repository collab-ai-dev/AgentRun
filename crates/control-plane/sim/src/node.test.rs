use agentrun_placement_wire::convert::{NodeReply, reply};
use agentrun_scheduling::{AdmissionGeneration, DomainId, PlacementConstraints, WaitTicketParts};

use super::*;

const NOW: UnixMs = UnixMs(1_767_225_600_000);

fn tenant() -> TenantId {
    TenantId::from_value(77).unwrap()
}

fn scheduler() -> SchedulerInstanceId {
    SchedulerInstanceId::from_uuid(Uuid::from_bytes([3; 16]))
}

/// A node to which the scheduler holds a channel.
fn node(class: FailureClass) -> SimNode {
    let spec = NodeSpec {
        vcpus: 4,
        memory_mib: 4_096,
        slots: 4,
        beat_secs: 1,
    };
    let mut node = SimNode::new(
        0,
        NodeId::parse("node-0").unwrap(),
        NodeTag::from_value(1).unwrap(),
        InstanceId::from_boot(1_767_225_600, Uuid::from_bytes([1; 16])),
        spec,
        class,
        SimRng::new(1),
        NOW,
    );
    node.subscribe(scheduler(), NOW);
    node
}

fn op(n: u8) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([n; 16]))
}

fn request(memory_mib: u64) -> ResourceVector {
    ResourceVector::of(&[(MEMORY, memory_mib << 20), (SANDBOX, 1), (VCPU, 1_000)]).unwrap()
}

fn start(warm: Option<&str>) -> Vec<u8> {
    Start {
        tenant: tenant().to_string(),
        ttl_secs: 30,
        warm_key: warm.map(str::to_owned),
    }
    .encode()
}

fn try_create(
    node: &SimNode,
    operation: OperationId,
    memory_mib: u64,
    not_after: UnixMs,
) -> wire::TryCreateRequest {
    wire::TryCreateRequest {
        version: None,
        operation_id: operation.to_string(),
        node_id: node.node_id.to_string(),
        instance_uid: node.incarnation.to_string(),
        generation: 1,
        not_after_unix_ms: not_after.0,
        domain_id: String::new(),
        resource_request: Some(agentrun_fact_wire::convert::wire_resource_vector(&request(
            memory_mib,
        ))),
        workload: start(None),
        meanings: Vec::new(),
        constraints: None,
        scheduler_instance_id: scheduler().to_string(),
        budget_ms: 10_000,
    }
}

fn replies(outs: &[NodeOut]) -> Vec<(u64, NodeReply)> {
    outs.iter()
        .filter_map(|out| match out {
            NodeOut::Reply { call, reply: r } => {
                let operation = OperationId::parse(&r.operation_id).unwrap();
                Some((
                    *call,
                    reply(r, operation, RejectionPhase::DirectCreate).unwrap(),
                ))
            }
            _ => None,
        })
        .collect()
}

fn timers(outs: &[NodeOut]) -> Vec<NodeTimer> {
    outs.iter()
        .filter_map(|out| match out {
            NodeOut::Timer { timer, .. } => Some(timer.clone()),
            _ => None,
        })
        .collect()
}

fn slow() -> FailureClass {
    FailureClass {
        start_min_ms: 200,
        start_max_ms: 200,
        ..FailureClass::HEALTHY
    }
}

#[test]
fn a_create_is_admitted_named_by_its_attempt_and_settled_by_a_push() {
    let mut n = node(slow());
    let out = n.try_create(1, &try_create(&n, op(1), 512, NOW.plus(5_000)), NOW);
    let answers = replies(&out);
    assert_eq!(answers.len(), 1);
    let NodeReply::Creating(accepted) = &answers[0].1 else {
        panic!("{answers:?}");
    };
    let named = SandboxId::create_attempt(tenant(), op(1), n.incarnation, n.tag);
    assert_eq!(accepted.sandbox, named);
    assert_eq!(accepted.capacity_revision, n.capacity_revision());
    assert!(
        out.iter()
            .any(|o| matches!(o, NodeOut::Admitted { sandbox, .. } if *sandbox == named))
    );
    let [NodeTimer::StartDone(id)] = timers(&out)[..] else {
        panic!("one start timer");
    };
    let done = n.timer(NodeTimer::StartDone(id), NOW.plus(200));
    let settled: Vec<_> = done
        .iter()
        .filter_map(|o| match o {
            NodeOut::Settled {
                scheduler: s,
                reply: r,
            } => Some((*s, r.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].0, scheduler());
    assert!(matches!(
        reply(&settled[0].1, op(1), RejectionPhase::DirectCreate).unwrap(),
        NodeReply::Ready(_)
    ));
    assert_eq!(n.sandbox(&named).unwrap().state, SandboxState::Running);
    assert!(n.sandbox(&named).unwrap().expires_at.is_some());
    // The query answers the record; a repeated create answers it again, admitting nothing.
    assert!(matches!(
        reply(
            &n.query(op(1)).unwrap(),
            op(1),
            RejectionPhase::DirectCreate
        )
        .unwrap(),
        NodeReply::Ready(_)
    ));
    let again = n.try_create(
        2,
        &try_create(&n, op(1), 512, NOW.plus(5_000)),
        NOW.plus(300),
    );
    assert!(matches!(replies(&again)[0].1, NodeReply::Ready(_)));
    assert_eq!(n.sandboxes().count(), 1);
}

#[test]
fn a_start_however_short_is_answered_creating_and_told_ready_by_a_push() {
    let fast = FailureClass {
        start_min_ms: 0,
        start_max_ms: 0,
        ..FailureClass::HEALTHY
    };
    let mut n = node(fast);
    let out = n.try_create(9, &try_create(&n, op(1), 512, NOW.plus(5_000)), NOW);
    let answers = replies(&out);
    assert_eq!((answers.len(), answers[0].0), (1, 9));
    assert!(matches!(answers[0].1, NodeReply::Creating(_)));
    let [NodeTimer::StartDone(id)] = timers(&out)[..] else {
        panic!();
    };
    let done = n.timer(NodeTimer::StartDone(id), NOW);
    assert!(replies(&done).is_empty());
    assert!(done.iter().any(|o| matches!(o, NodeOut::Settled { .. })));
}

#[test]
fn the_ledger_refuses_what_it_cannot_hold() {
    let mut n = node(slow());
    for i in 0..4 {
        let out = n.try_create(
            i,
            &try_create(&n, op(i as u8 + 1), 512, NOW.plus(5_000)),
            NOW,
        );
        assert!(matches!(replies(&out)[0].1, NodeReply::Creating(_)));
    }
    let out = n.try_create(9, &try_create(&n, op(9), 512, NOW.plus(5_000)), NOW);
    let NodeReply::Rejected(refusal) = &replies(&out)[0].1 else {
        panic!();
    };
    assert_eq!(refusal.code(), RejectionCode::CapacityUnavailable);
    assert!(n.free().get(SANDBOX) == 0);
}

#[test]
fn a_late_or_misaddressed_create_is_refused() {
    let mut n = node(slow());
    let late = n.try_create(1, &try_create(&n, op(1), 512, NOW), NOW.plus(1));
    let NodeReply::Rejected(r) = &replies(&late)[0].1 else {
        panic!()
    };
    assert_eq!(r.code(), RejectionCode::RequestDeadlineExceeded);
    let mut other = try_create(&n, op(2), 512, NOW.plus(5_000));
    other.instance_uid = InstanceId::from_boot(1, Uuid::from_bytes([9; 16])).to_string();
    let wrong = n.try_create(2, &other, NOW);
    let NodeReply::Rejected(r) = &replies(&wrong)[0].1 else {
        panic!()
    };
    assert_eq!(r.code(), RejectionCode::NodeIncarnationMismatch);
    n.set_draining(true, NOW);
    let draining = n.try_create(3, &try_create(&n, op(3), 512, NOW.plus(5_000)), NOW);
    let NodeReply::Rejected(r) = &replies(&draining)[0].1 else {
        panic!()
    };
    assert_eq!(r.code(), RejectionCode::NodeDraining);
}

#[test]
fn a_start_past_its_budget_fails_and_frees_its_room() {
    let mut n = node(slow());
    let out = n.try_create(1, &try_create(&n, op(1), 512, NOW.plus(100)), NOW);
    let [NodeTimer::StartDone(id)] = timers(&out)[..] else {
        panic!()
    };
    let done = n.timer(NodeTimer::StartDone(id), NOW.plus(200));
    assert!(done.iter().any(|o| matches!(
        o,
        NodeOut::Ended {
            why: EndReason::StartFailed,
            ..
        }
    )));
    assert_eq!(n.sandboxes().count(), 0);
    let failed = done
        .iter()
        .find_map(|o| match o {
            NodeOut::Settled { reply: r, .. } => {
                Some(reply(r, op(1), RejectionPhase::DirectCreate).unwrap())
            }
            _ => None,
        })
        .unwrap();
    assert!(matches!(
        failed,
        NodeReply::Failed {
            class: agentrun_scheduling::FailureClass::Refused,
            ..
        }
    ));
}

#[test]
fn a_cancel_ends_a_start_and_answers_ready_for_a_run() {
    let mut n = node(slow());
    let out = n.try_create(1, &try_create(&n, op(1), 512, NOW.plus(5_000)), NOW);
    let (answer, ended) = n.cancel_create(op(1), NOW);
    assert_eq!(answer, agentrun_cp_placement::client::CancelAnswer::Ended);
    assert!(ended.iter().any(|o| matches!(
        o,
        NodeOut::Ended {
            why: EndReason::Cancelled,
            ..
        }
    )));
    let [NodeTimer::StartDone(id)] = timers(&out)[..] else {
        panic!()
    };
    assert!(n.timer(NodeTimer::StartDone(id), NOW.plus(200)).is_empty());
    let out = n.try_create(2, &try_create(&n, op(2), 512, NOW.plus(5_000)), NOW);
    let [NodeTimer::StartDone(id)] = timers(&out)[..] else {
        panic!()
    };
    n.timer(NodeTimer::StartDone(id), NOW.plus(200));
    let (answer, _) = n.cancel_create(op(2), NOW.plus(300));
    assert_eq!(answer, agentrun_cp_placement::client::CancelAnswer::Ready);
    let (answer, _) = n.cancel_create(op(3), NOW.plus(300));
    assert_eq!(answer, agentrun_cp_placement::client::CancelAnswer::Ended);
}

fn ticket(n: &SimNode, operation: OperationId, memory_mib: u64, not_after: UnixMs) -> WaitTicket {
    WaitTicket::new(WaitTicketParts {
        ticket_id: WaitTicketId::from_uuid(Uuid::from_bytes(*operation.as_bytes())),
        operation,
        node: n.key(),
        scheduler: scheduler(),
        tenant: tenant(),
        domain: DomainId::default_domain(),
        generation: AdmissionGeneration::FIRST,
        not_after,
        arrival: NOW,
        request: request(memory_mib),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        warm_key: None,
    })
    .unwrap()
}

fn offer_of(outs: &[NodeOut]) -> Option<wire::ReadyOffer> {
    outs.iter().find_map(|o| match o {
        NodeOut::Offer { offer, .. } => Some(offer.clone()),
        _ => None,
    })
}

fn redeem(offer: &wire::ReadyOffer, not_after: UnixMs) -> wire::CreateWithOfferRequest {
    wire::CreateWithOfferRequest {
        version: None,
        offer: Some(offer.clone()),
        resource_request: None,
        workload: start(None),
        meanings: Vec::new(),
        constraints: None,
        budget_ms: 1_000,
        not_after_unix_ms: not_after.0,
        scheduler_instance_id: scheduler().to_string(),
    }
}

#[test]
fn a_ticket_gets_an_offer_that_a_redeem_turns_into_a_sandbox() {
    let mut n = node(slow());
    let before = n.capacity_revision();
    let out = n.enqueue_ticket(ticket(&n, op(1), 512, NOW.plus(5_000)), NOW);
    let offer = offer_of(&out).expect("room is free: an offer");
    let parsed = agentrun_placement_wire::convert::offer(&offer).unwrap();
    assert_eq!(parsed.operation, op(1));
    // The offer holds its room. It took room, so nobody the node refused has reason to ask again.
    assert_eq!(n.report(NOW).offered.get(SANDBOX), 1);
    assert_eq!(n.capacity_revision(), before);
    let created = n.create_with_offer(4, &redeem(&offer, NOW.plus(5_000)), NOW.plus(10));
    let answers: Vec<_> = created
        .iter()
        .filter_map(|o| match o {
            NodeOut::Reply { reply: r, .. } => {
                Some(reply(r, op(1), RejectionPhase::CreateWithOffer).unwrap())
            }
            _ => None,
        })
        .collect();
    assert!(matches!(answers[..], [NodeReply::Creating(_)]));
    assert_eq!(n.report(NOW).offered.get(SANDBOX), 0);
    assert_eq!(n.report(NOW).committed.get(SANDBOX), 1);
    // The same offer again answers the record, not a second sandbox.
    let again = n.create_with_offer(5, &redeem(&offer, NOW.plus(5_000)), NOW.plus(20));
    assert_eq!(replies(&again).len(), 1);
    assert_eq!(n.sandboxes().count(), 1);
}

#[test]
fn an_expired_or_declined_offer_frees_its_room_for_the_next_ticket() {
    let mut n = node(slow());
    for i in 0..3 {
        n.try_create(
            i,
            &try_create(&n, op(10 + i as u8), 512, NOW.plus(60_000)),
            NOW,
        );
    }
    let first = n.enqueue_ticket(ticket(&n, op(1), 512, NOW.plus(60_000)), NOW);
    let offer = offer_of(&first).unwrap();
    let second = n.enqueue_ticket(ticket(&n, op(2), 512, NOW.plus(60_000)), NOW);
    assert!(offer_of(&second).is_none(), "the last slot is offered");
    let before = n.capacity_revision();
    let declined = n.decline_offer(op(1), OfferId::parse(&offer.offer_id).unwrap(), NOW.plus(5));
    assert_eq!(n.capacity_revision(), before + 1, "its room came back");
    let next = offer_of(&declined).expect("the declined room goes to the next ticket");
    assert_eq!(next.operation_id, op(2).to_string());
    // The offer nobody redeemed ends with its ticket.
    let bounds = ActorSettings::default();
    let expiry = NOW.plus(millis(bounds.offer_ttl + bounds.offer_jitter) + 5);
    let ended = n.timer(NodeTimer::Placement, expiry);
    assert!(matches!(
        ended[..],
        [NodeOut::TicketTerminated { operation, reason: TicketTerminalReason::TicketExpired, .. }]
            if operation == op(2)
    ));
    assert_eq!(n.offers_past(expiry), 0);
    let late = n.create_with_offer(1, &redeem(&next, NOW.plus(60_000)), expiry);
    let r = match &late[..] {
        [NodeOut::Reply { reply: r, .. }, ..] => {
            reply(r, op(2), RejectionPhase::CreateWithOffer).unwrap()
        }
        other => panic!("{other:?}"),
    };
    assert!(
        matches!(r, NodeReply::Rejected(ref x) if x.code() == RejectionCode::OfferInvalidOrExpired)
    );
}

#[test]
fn a_scheduler_without_a_channel_is_offered_nothing_and_its_tickets_end() {
    let mut n = node(slow());
    let held = n.enqueue_ticket(ticket(&n, op(1), 512, NOW.plus(60_000)), NOW);
    assert!(offer_of(&held).is_some());
    n.unsubscribe(scheduler(), NOW.plus(10));
    assert_eq!(n.report(NOW).offered.get(SANDBOX), 0, "its offer went");
    let waits = n.enqueue_ticket(ticket(&n, op(2), 512, NOW.plus(60_000)), NOW.plus(20));
    assert!(offer_of(&waits).is_none());
    let life = millis(ActorSettings::default().offer_ttl);
    let ended = n.timer(NodeTimer::Placement, NOW.plus(10 + life));
    assert_eq!(ended.len(), 2, "{ended:?}");
    assert_eq!(n.report(NOW).queued_tickets, 0);
}

#[test]
fn a_ticket_ends_at_its_lateness_bound() {
    let mut n = node(slow());
    for i in 0..4 {
        n.try_create(
            i,
            &try_create(&n, op(10 + i as u8), 512, NOW.plus(60_000)),
            NOW,
        );
    }
    let out = n.enqueue_ticket(ticket(&n, op(1), 512, NOW.plus(1_000)), NOW);
    assert!(offer_of(&out).is_none());
    let ended = n.timer(NodeTimer::Placement, NOW.plus(1_000));
    assert!(matches!(ended[..], [NodeOut::TicketTerminated { .. }]));
}

#[test]
fn warm_stock_is_idle_until_taken_and_killed_only_while_idle() {
    let mut n = node(slow());
    let mut stock = try_create(&n, op(1), 512, NOW.plus(5_000));
    stock.workload = start(Some("k-1"));
    let out = n.try_create(1, &stock, NOW);
    let [NodeTimer::StartDone(id)] = timers(&out)[..] else {
        panic!()
    };
    n.timer(NodeTimer::StartDone(id), NOW.plus(200));
    assert_eq!(n.sandbox(&id).unwrap().state, SandboxState::Idle);
    assert_eq!(
        n.sandbox(&id).unwrap().expires_at,
        None,
        "idle stock has no expiry"
    );
    let report = n.report(NOW.plus(5_200));
    let count = report.warm.values().next().unwrap();
    assert_eq!((count.ready, count.oldest_ready_age_secs), (1, Some(5)));
    assert_eq!(n.idle_stock(tenant(), "k-1", NOW.plus(5_200)).len(), 1);
    let key = WarmKeyText::parse("k-1").unwrap();
    let (taken, outs) = n.take(tenant(), &key, op(2), 30_000, NOW.plus(300));
    assert_eq!(taken, Some(id));
    assert!(
        outs.iter()
            .any(|o| matches!(o, NodeOut::Taken { operation, .. } if *operation == op(2)))
    );
    assert_eq!(n.take(tenant(), &key, op(3), 30_000, NOW.plus(300)).0, None);
    // Asked again, a take answers what it took, and only that.
    assert_eq!(
        n.take(tenant(), &key, op(2), 30_000, NOW.plus(350)).0,
        Some(id)
    );
    let mut placed = try_create(&n, op(2), 512, NOW.plus(5_000));
    placed.operation_id = op(4).to_string();
    n.try_create(7, &placed, NOW.plus(360));
    assert_eq!(n.take(tenant(), &key, op(4), 30_000, NOW.plus(370)).0, None);
    assert_eq!(n.kill_idle(tenant(), &id, NOW.plus(400)).0, WarmKill::Taken);
    assert_eq!(n.kill(&id, NOW.plus(500)).len(), 1);
    assert_eq!(
        n.kill_idle(tenant(), &id, NOW.plus(600)).0,
        WarmKill::NotFound
    );
}

#[test]
fn a_crash_loses_the_ledger_and_a_boot_starts_a_new_incarnation() {
    let mut n = node(slow());
    n.try_create(1, &try_create(&n, op(1), 512, NOW.plus(5_000)), NOW);
    let lost = n.crash(NOW.plus(10));
    assert_eq!(lost.len(), 1);
    assert!(!n.runs());
    assert!(n.query(op(1)).is_none());
    let next = InstanceId::from_boot(1_767_225_700, Uuid::from_bytes([2; 16]));
    n.boot(next, NOW.plus(100));
    assert!(n.reachable());
    assert_eq!(n.key().incarnation, next);
    assert_eq!(n.restarts, 1);
    n.set_silent(true, NOW.plus(200));
    assert!(n.runs() && !n.reachable());
}

#[test]
fn faults_draw_their_failures() {
    let failing = FailureClass {
        host_fault_ppm: 1_000_000,
        ..slow()
    };
    let mut n = node(failing);
    let out = n.try_create(1, &try_create(&n, op(1), 512, NOW.plus(5_000)), NOW);
    let [NodeTimer::StartDone(id)] = timers(&out)[..] else {
        panic!()
    };
    let done = n.timer(NodeTimer::StartDone(id), NOW.plus(200));
    let failure = done
        .iter()
        .find_map(|o| match o {
            NodeOut::Settled { reply: r, .. } => {
                Some(reply(r, op(1), RejectionPhase::DirectCreate).unwrap())
            }
            _ => None,
        })
        .unwrap();
    assert!(matches!(
        failure,
        NodeReply::Failed {
            class: agentrun_scheduling::FailureClass::HostFault,
            ..
        }
    ));
    let busy = FailureClass {
        busy_ppm: 1_000_000,
        ..slow()
    };
    let mut n = node(busy);
    let out = n.try_create(1, &try_create(&n, op(1), 512, NOW.plus(5_000)), NOW);
    let NodeReply::Rejected(r) = &replies(&out)[0].1 else {
        panic!()
    };
    assert_eq!(
        (r.code(), r.retry_after_ms()),
        (RejectionCode::NodeBusy, BUSY_RETRY_AFTER_MS)
    );
}

#[test]
fn the_start_encodes_and_decodes() {
    let s = Start {
        tenant: "abc".to_owned(),
        ttl_secs: 5,
        warm_key: Some("k".to_owned()),
    };
    assert_eq!(Start::decode(&s.encode()), Some(s));
    assert_eq!(Start::decode(b"not json"), None);
}

fn keyed(n: &SimNode, operation: OperationId, key: &str) -> WaitTicket {
    let mut parts = ticket(n, operation, 512, NOW.plus(60_000)).parts().clone();
    parts.warm_key = Some(WarmKeyText::parse(key).unwrap());
    WaitTicket::new(parts).unwrap()
}

fn take_of(offer: &wire::ReadyOffer, key: &str) -> wire::TakeWarmRequest {
    wire::TakeWarmRequest {
        version: None,
        operation_id: offer.operation_id.clone(),
        node_id: offer.node_id.clone(),
        instance_uid: offer.instance_uid.clone(),
        take: start(Some(key)),
        sandbox_id: offer.warm_sandbox_id.clone(),
        budget_ms: 1_000,
    }
}

#[test]
fn stock_that_becomes_idle_is_offered_to_a_waiting_ticket_of_its_key_and_taken_once() {
    let mut n = node(slow());
    // The node is full: three sandboxes and a build of stock.
    for i in 0..3 {
        let create = try_create(&n, op(10 + i), 512, NOW.plus(60_000));
        n.try_create(u64::from(i), &create, NOW);
    }
    let mut stock = try_create(&n, op(20), 512, NOW.plus(5_000));
    stock.workload = start(Some("k-1"));
    let [NodeTimer::StartDone(id)] = timers(&n.try_create(9, &stock, NOW))[..] else {
        panic!()
    };
    for (operation, key) in [(op(1), "k-2"), (op(2), "k-1"), (op(3), "k-1")] {
        let out = n.enqueue_ticket(keyed(&n, operation, key), NOW);
        assert!(offer_of(&out).is_none());
    }
    let out = n.timer(NodeTimer::StartDone(id), NOW.plus(200));
    let offer = offer_of(&out).expect("the stock serves the earliest ticket of its key");
    assert_eq!(offer.operation_id, op(2).to_string());
    assert_eq!(offer.warm_sandbox_id, id.to_string());
    let report = n.report(NOW.plus(200));
    assert!(report.offered.is_empty(), "it holds no room");
    assert!(
        report.warm.values().all(|count| count.ready == 0),
        "what an offer holds is not there to take"
    );
    let key = WarmKeyText::parse("k-1").unwrap();
    let at = NOW.plus(210);
    assert_eq!(n.take(tenant(), &key, op(4), 30_000, at).0, None);
    assert_eq!(n.kill_idle(tenant(), &id, at).0, WarmKill::HeldForOffer);
    // A create cannot redeem it.
    let refused = n.create_with_offer(5, &redeem(&offer, NOW.plus(5_000)), at);
    let Some(NodeOut::Reply { reply: refused, .. }) = refused.first() else {
        panic!()
    };
    assert!(matches!(
        reply(refused, op(2), RejectionPhase::CreateWithOffer).unwrap(),
        NodeReply::Rejected(r) if r.code() == RejectionCode::OfferInvalidOrExpired
    ));

    let answered = |outs: &[NodeOut]| {
        outs.iter()
            .find_map(|out| match out {
                NodeOut::Reply { reply: r, .. } => {
                    Some(reply(r, op(2), RejectionPhase::CreateWithOffer).unwrap())
                }
                _ => None,
            })
            .unwrap()
    };
    let took = n.take_warm(6, &take_of(&offer, "k-1"), at);
    let NodeReply::Ready(ready) = answered(&took) else {
        panic!("{took:?}")
    };
    assert_eq!(ready.sandbox, id);
    assert_eq!(n.sandbox(&id).unwrap().state, SandboxState::Running);
    // Sent again or asked about, the operation names the same sandbox; its cancel ends nothing.
    assert_eq!(
        answered(&n.take_warm(7, &take_of(&offer, "k-1"), at)),
        NodeReply::Ready(ready)
    );
    assert!(n.query(op(2)).is_some());
    let (answer, _) = n.cancel_create(op(2), at);
    assert_eq!(answer, agentrun_cp_placement::client::CancelAnswer::Ready);
}

#[test]
fn a_take_whose_cancel_came_first_leaves_the_stock_idle() {
    let mut n = node(slow());
    let mut stock = try_create(&n, op(20), 512, NOW.plus(5_000));
    stock.workload = start(Some("k-1"));
    let [NodeTimer::StartDone(id)] = timers(&n.try_create(9, &stock, NOW))[..] else {
        panic!()
    };
    n.timer(NodeTimer::StartDone(id), NOW.plus(200));
    let offer = offer_of(&n.enqueue_ticket(keyed(&n, op(1), "k-1"), NOW.plus(200))).unwrap();
    assert_eq!(offer.warm_sandbox_id, id.to_string());
    n.cancel_create(op(1), NOW.plus(210));
    let late = n.take_warm(6, &take_of(&offer, "k-1"), NOW.plus(220));
    let Some(NodeOut::Reply { reply: late, .. }) = late.first() else {
        panic!()
    };
    assert!(matches!(
        reply(late, op(1), RejectionPhase::CreateWithOffer).unwrap(),
        NodeReply::Rejected(r) if r.code() == RejectionCode::CreateCancelled
    ));
    assert_eq!(n.sandbox(&id).unwrap().state, SandboxState::Idle);
}
