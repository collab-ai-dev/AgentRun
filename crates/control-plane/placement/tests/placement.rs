//! The placement worker against in-process fake nodes: the channel's opening, direct creates,
//! refusals, unknown outcomes, wait tickets and offers, cancels and membership changes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_placement::client::{CallOutcome, NodeClient};
use agentrun_cp_placement::engine::{Born, CreateKind, PlaceRequest, Reason, StockTake};
use agentrun_cp_placement::worker::{PlacementWorker, WorkerConfig, WorkerParts};
use agentrun_identity::{OperationId, SchedulerInstanceId, Uuid};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{
    DomainId, PlacementConstraints, PlacementSettings, ResourceVector, TenantTerms, UnixMs,
    Unplaced,
};

use support::{
    EndLog, FakeDialer, FakeMembership, FakeNode, NodeTokens, OnCreate, OnTicket, StrayLog, clock,
    eventually, now, tenant, token_of,
};

fn scheduler() -> SchedulerInstanceId {
    SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap()
}

fn operation(n: u8) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([n; 16]))
}

fn settings() -> PlacementSettings {
    PlacementSettings {
        round_interval_ms: 5,
        node_request_timeout_ms: 300,
        node_connect_timeout_ms: 1_000,
        ticket_reprobe_ms: 400,
        ..PlacementSettings::default()
    }
}

fn request(n: u8, memory: u64) -> PlaceRequest {
    let arrival = now();
    PlaceRequest {
        operation: operation(n),
        tenant: tenant(),
        arrival,
        not_after: arrival.plus(10_000),
        queue_until: UnixMs(u64::MAX),
        request: ResourceVector::of(&[("memory", memory), ("sandbox", 1)]).unwrap(),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        workload: br#"{"start":{}}"#.to_vec(),
        kind: CreateKind::Create { stock: None },
    }
}

/// A small create goes to the first of these: it stays below the level every node fills to before
/// any other is filled further.
const FIRST_AND_SECOND: [(&str, u64); 2] = [("node-a", 0), ("node-b", 100)];

struct Cell {
    worker: PlacementWorker<FakeDialer>,
    nodes: Vec<FakeNode>,
    membership: Arc<FakeMembership>,
    strays: Arc<StrayLog>,
    stock_ends: Arc<EndLog>,
}

async fn cell(nodes: &[(&str, u64)], settings: PlacementSettings) -> Cell {
    let dialer = FakeDialer::default();
    let membership = Arc::new(FakeMembership::default());
    let strays = Arc::new(StrayLog::default());
    let stock_ends = Arc::new(EndLog::default());
    let nodes: Vec<FakeNode> = nodes
        .iter()
        .map(|(name, committed)| FakeNode::new(name, *committed))
        .collect();
    for node in &nodes {
        dialer.add(node);
    }
    membership.set(&nodes.iter().map(FakeNode::key).collect::<Vec<_>>());
    let mut config = WorkerConfig::new(scheduler(), DomainId::default_domain());
    config.settings = settings;
    config.supervise_every = Duration::from_millis(50);
    let worker = PlacementWorker::start(
        config,
        WorkerParts {
            dialer,
            keyring: Arc::new(NodeTokens),
            membership: Arc::clone(&membership)
                as Arc<dyn agentrun_cp_placement::worker::Membership>,
            clock: clock(),
            strays: Some(Arc::clone(&strays) as Arc<dyn agentrun_cp_placement::worker::Strays>),
            stock_ends: Some(Arc::clone(&stock_ends) as Arc<_>),
        },
    )
    .unwrap();
    worker.supervise_now();
    let expected = nodes.len();
    eventually(|| worker.connected().len() == expected && worker.is_ready()).await;
    Cell {
        worker,
        nodes,
        membership,
        strays,
        stock_ends,
    }
}

#[tokio::test]
async fn a_channel_opens_with_the_hello_and_the_node_control_token() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    let node = &cell.nodes[0];
    let hello = node.seen(|seen| seen.hellos[0].clone());
    assert_eq!(hello.scheduler_instance_id, scheduler().to_string());
    assert_eq!(hello.version.unwrap().major, 1);
    assert!(hello.stream_epoch > 0);
    assert_eq!(hello.sections.len(), 9);
    assert_eq!(
        node.seen(|seen| seen.tokens[0].clone()),
        Some(format!("Bearer {}", token_of(&node.key())))
    );
}

#[tokio::test]
async fn a_create_is_placed_directly() {
    let cell = cell(&[("node-a", 0), ("node-b", 0)], settings()).await;
    let placed = cell.worker.place(request(1, 64)).await.unwrap();
    assert_eq!(placed.operation, operation(1));
    assert_eq!(placed.generation.get(), 1);
    assert_eq!(placed.record, br#"{"state":"running"}"#.to_vec());
    let node = cell
        .nodes
        .iter()
        .find(|node| node.key() == placed.node)
        .unwrap();
    let sent = node.seen(|seen| seen.try_creates[0].clone());
    assert_eq!(sent.version.unwrap().major, 1);
    assert_eq!(sent.generation, 1);
    assert_eq!(sent.workload, br#"{"start":{}}"#.to_vec());
    assert_eq!(sent.scheduler_instance_id, scheduler().to_string());
    assert!(sent.budget_ms > 0 && sent.budget_ms <= 10_000);
    assert_eq!(
        node.seen(|seen| seen.tokens.last().cloned().flatten()),
        Some(format!("Bearer {}", token_of(&node.key())))
    );
}

#[tokio::test]
async fn a_refusal_sends_the_create_to_another_node() {
    let cell = cell(&FIRST_AND_SECOND, settings()).await;
    cell.nodes[0].on_create(OnCreate::Reject(wire::RejectionCode::CapacityUnavailable));
    for n in 1..=4 {
        let placed = cell.worker.place(request(n, 16)).await.unwrap();
        assert_eq!(placed.node, cell.nodes[1].key());
        // The first came back to the queue and was admitted again; for the others of the shape its
        // refusal is remembered.
        assert_eq!(placed.generation.get(), if n == 1 { 2 } else { 1 });
    }
    assert_eq!(cell.nodes[0].seen(|seen| seen.try_creates.len()), 1);
}

#[tokio::test]
async fn a_create_every_node_refuses_ends_unplaced() {
    let cell = cell(&[("node-a", 0), ("node-b", 0)], settings()).await;
    for node in &cell.nodes {
        node.on_create(OnCreate::Reject(wire::RejectionCode::NodeDraining));
    }
    let why = cell.worker.place(request(1, 64)).await.unwrap_err();
    assert_eq!(why.reason, Reason::Unplaced(Unplaced::NoCapacity));
    // The ledger names both nodes an attempt went to, each once.
    let mut attempts = why.attempts.clone();
    attempts.sort();
    let mut nodes: Vec<_> = cell.nodes.iter().map(|node| node.key()).collect();
    nodes.sort();
    assert_eq!(attempts, nodes);
}

#[tokio::test]
async fn a_guest_fault_fails_and_a_host_fault_is_retried() {
    let single = cell(&[("node-a", 0)], settings()).await;
    single.nodes[0].on_create(OnCreate::Fail(wire::FailureClass::GuestFault));
    let outcome = single.worker.place(request(1, 64)).await;
    let why = outcome.unwrap_err();
    assert!(matches!(why.reason, Reason::Failed { .. }));
    assert_eq!(why.attempts, vec![single.nodes[0].key()]);

    let pair = cell(&FIRST_AND_SECOND, settings()).await;
    pair.nodes[0].on_create(OnCreate::Fail(wire::FailureClass::HostFault));
    for n in 2..=4 {
        let placed = pair.worker.place(request(n, 16)).await.unwrap();
        assert_eq!(placed.node, pair.nodes[1].key());
        // A node that failed one is behind the other for those that follow.
        assert_eq!(placed.generation.get(), if n == 2 { 2 } else { 1 });
    }
    assert_eq!(pair.nodes[0].seen(|seen| seen.try_creates.len()), 1);
}

#[tokio::test]
async fn a_create_a_node_took_and_then_failed_for_its_host_goes_to_another_node() {
    let pair = cell(&[("node-a", 0), ("node-b", 0)], settings()).await;
    pair.nodes[0].on_create(OnCreate::CreatingThenFail(
        Duration::from_millis(300),
        wire::FailureClass::HostFault,
    ));
    pair.nodes[1].on_create(OnCreate::CreatingThenFail(
        Duration::from_millis(300),
        wire::FailureClass::HostFault,
    ));
    // Every node failed it after taking it: a host fault, never an internal error.
    let why = pair.worker.place(request(1, 64)).await.unwrap_err();
    assert_eq!(why.reason, Reason::Unplaced(Unplaced::HostFaults));
    let alone = cell(&[("node-a", 0)], settings()).await;
    alone.nodes[0].on_create(OnCreate::CreatingThenFail(
        Duration::from_millis(300),
        wire::FailureClass::HostFault,
    ));
    let why = alone.worker.place(request(3, 64)).await.unwrap_err();
    assert_eq!(why.reason, Reason::Unplaced(Unplaced::HostFaults));
    let single = cell(&FIRST_AND_SECOND, settings()).await;
    single.nodes[0].on_create(OnCreate::CreatingThenFail(
        Duration::from_millis(300),
        wire::FailureClass::HostFault,
    ));
    single.nodes[1].on_create(OnCreate::CreatingThenReady(Duration::from_millis(50)));
    let placed = single.worker.place(request(2, 16)).await.unwrap();
    assert_eq!(placed.node, single.nodes[1].key());
    assert_eq!(placed.generation.get(), 2);
}

#[tokio::test]
async fn a_creating_create_is_settled_by_the_node_push() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    cell.nodes[0].on_create(OnCreate::CreatingThenReady(Duration::from_millis(50)));
    let placed = cell.worker.place(request(1, 64)).await.unwrap();
    assert_eq!(placed.node, cell.nodes[0].key());
    assert!(cell.nodes[0].seen(|seen| seen.queries.is_empty()));
}

#[tokio::test]
async fn an_unanswered_create_is_found_by_a_query() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    // The call times out at 300 ms; the node holds the create and answers the query.
    cell.nodes[0].on_create(OnCreate::Slow(Duration::from_millis(1_000)));
    let placed = cell.worker.place(request(1, 64)).await.unwrap();
    assert_eq!(placed.node, cell.nodes[0].key());
    assert!(cell.nodes[0].seen(|seen| seen.queries.contains(&operation(1).to_string())));
}

#[tokio::test]
async fn a_fragmented_cell_waits_on_tickets_and_redeems_an_offer() {
    let cell = cell_with_room_but_fragmented().await;
    let placed = cell.worker.place(request(2, 64)).await.unwrap();
    let redeemer = cell
        .nodes
        .iter()
        .find(|node| node.key() == placed.node)
        .unwrap();
    let redeemed = redeemer.seen(|seen| seen.redeems[0].clone());
    assert_eq!(redeemed.offer.as_ref().unwrap().offer_fence, 7);
    assert_eq!(redeemed.workload, br#"{"start":{}}"#.to_vec());
    assert_eq!(redeemed.version.unwrap().major, 1);
    let tickets: usize = cell
        .nodes
        .iter()
        .map(|node| node.seen(|seen| seen.tickets.len()))
        .sum();
    assert_eq!(tickets, 3);
    let ticket = cell
        .nodes
        .iter()
        .find_map(|node| node.seen(|seen| seen.tickets.first().cloned()))
        .unwrap();
    assert_eq!(ticket.generation, 1);
    assert_eq!(ticket.tenant_id, tenant().to_string());
    assert_eq!(ticket.scheduler_instance_id, scheduler().to_string());
    // The other tickets are cancelled, or their offers declined, one-way.
    eventually(|| {
        cell.nodes
            .iter()
            .map(|node| node.seen(|seen| seen.cancelled_tickets.len() + seen.declines.len()))
            .sum::<usize>()
            >= 2
    })
    .await;
}

#[tokio::test]
async fn an_offer_of_idle_stock_is_redeemed_by_one_take_of_the_sandbox_it_names() {
    let cell = cell_with_room_but_fragmented().await;
    for node in &cell.nodes {
        node.on_ticket(OnTicket::OfferStock);
    }
    let key = agentrun_scheduling::WarmKeyText::parse("k1").unwrap();
    let mut request = request(2, 64);
    request.kind = CreateKind::Create {
        stock: Some(StockTake {
            key: key.clone(),
            take: b"take".to_vec(),
        }),
    };
    let placed = cell.worker.place(request).await.unwrap();
    assert_eq!(placed.born, Born::Stock);
    assert_eq!(placed.sandbox, support::idle_stock());
    let mut takes = Vec::new();
    for node in &cell.nodes {
        node.seen(|seen| {
            assert!(seen.redeems.is_empty() && seen.try_creates.is_empty());
            for ticket in &seen.tickets {
                assert_eq!(ticket.warm_key, key.as_str());
            }
            takes.extend(seen.takes.iter().map(|take| (node.key(), take.clone())));
        });
    }
    let [(node, take)] = takes.as_slice() else {
        panic!("not one take: {takes:?}");
    };
    assert_eq!(*node, placed.node);
    assert_eq!(take.operation_id, operation(2).to_string());
    assert_eq!(take.sandbox_id, placed.sandbox.to_string());
    assert_eq!(take.node_id, node.node_id.to_string());
    assert_eq!(take.instance_uid, node.incarnation.to_string());
    assert_eq!(take.take, b"take");
    assert!(take.budget_ms > 0);
}

/// A node whose take of its own offer fails says which sandbox ended with it: whoever charged the
/// tenant for it hears so, and the create goes on.
#[tokio::test]
async fn the_stock_that_ends_with_a_failed_take_is_told_of_and_the_create_goes_on() {
    let cell = cell_with_room_but_fragmented().await;
    for node in &cell.nodes {
        node.on_ticket(OnTicket::OfferFailing);
    }
    let mut request = request(2, 64);
    request.kind = CreateKind::Create {
        stock: Some(StockTake {
            key: agentrun_scheduling::WarmKeyText::parse("k1").unwrap(),
            take: b"take".to_vec(),
        }),
    };
    let served = async {
        eventually(|| !cell.stock_ends.0.lock().is_empty()).await;
        for node in &cell.nodes {
            node.on_ticket(OnTicket::OfferStock);
        }
    };
    let (placed, ()) = tokio::join!(cell.worker.place(request), served);
    assert_eq!(placed.unwrap().born, Born::Stock);
    let ends = cell.stock_ends.0.lock();
    assert!(ends.iter().all(|ended| *ended == support::idle_stock()));
}

async fn cell_with_room_but_fragmented() -> Cell {
    // 200 of 256 committed: 56 free each, 224 in all; a 64 request fits no node now.
    cell(
        &[
            ("node-a", 200),
            ("node-b", 200),
            ("node-c", 200),
            ("node-d", 200),
        ],
        settings(),
    )
    .await
}

#[tokio::test]
async fn tickets_that_bring_no_offer_are_tried_again_until_the_deadline() {
    let cell = cell_with_room_but_fragmented().await;
    for node in &cell.nodes {
        node.on_ticket(OnTicket::Hold);
    }
    let mut short = request(1, 64);
    short.not_after = short.arrival.plus(1_000);
    let outcome = cell.worker.place(short).await;
    assert_eq!(outcome.unwrap_err().reason, Reason::DeadlineExceeded);
    let tickets: usize = cell
        .nodes
        .iter()
        .map(|node| node.seen(|seen| seen.tickets.len()))
        .sum();
    // Three at once, and three again at each re-probe.
    assert!(tickets >= 6, "{tickets} tickets");
}

#[tokio::test]
async fn refused_tickets_return_the_create_at_once() {
    let cell = cell_with_room_but_fragmented().await;
    for node in &cell.nodes {
        node.on_ticket(OnTicket::Reject(wire::RejectionCode::NodeBusy));
    }
    let mut short = request(1, 64);
    short.not_after = short.arrival.plus(500);
    let outcome = cell.worker.place(short).await;
    assert_eq!(outcome.unwrap_err().reason, Reason::DeadlineExceeded);
    // A create that waited for its re-probe asks twice in that time, and one that asks the same
    // three in every round never comes to the fourth. Each is left alone for the shortest wait.
    for node in &cell.nodes {
        let tickets = node.seen(|seen| seen.tickets.len());
        assert!((3..=6).contains(&tickets), "{tickets} at {}", node.key());
    }
}

#[tokio::test]
async fn a_caller_that_leaves_cancels_and_a_late_sandbox_is_a_stray() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    cell.nodes[0].on_create(OnCreate::Slow(Duration::from_millis(150)));
    let placing = cell.worker.place(request(1, 64));
    let outcome = tokio::time::timeout(Duration::from_millis(50), placing).await;
    assert!(
        outcome.is_err(),
        "the create finished before the caller left"
    );
    // The node answers ready after the caller left: a stray, and a cancel at the node.
    eventually(|| !cell.strays.strays.lock().is_empty()).await;
    eventually(|| cell.nodes[0].seen(|seen| !seen.cancels.is_empty())).await;
    let (node, op, _) = cell.strays.strays.lock()[0].clone();
    assert_eq!(node, cell.nodes[0].key());
    assert_eq!(op, operation(1));
}

#[tokio::test]
async fn a_placed_sandbox_its_caller_does_not_accept_is_a_stray_and_an_accepted_one_is_none() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    cell.worker.place(request(1, 16)).await.unwrap().accept();
    let unused = cell.worker.place(request(2, 16)).await.unwrap();
    assert!(cell.strays.strays.lock().is_empty());
    let expected = (unused.node.clone(), operation(2), unused.sandbox);
    drop(unused);
    assert_eq!(*cell.strays.strays.lock(), [expected]);
}

#[tokio::test]
async fn callers_that_leave_at_any_moment_leave_no_sandbox_nobody_ends() {
    let mut settings = settings();
    settings.round_interval_ms = 1;
    let cell = Arc::new(cell(&[("node-a", 0)], settings).await);
    cell.nodes[0].on_create(OnCreate::Slow(Duration::from_millis(4)));
    let mut callers = Vec::new();
    for n in 1..=200u8 {
        let cell = Arc::clone(&cell);
        // The node answers at about the time the caller leaves.
        let stays = Duration::from_micros(u64::from(n) * 60);
        callers.push(async move {
            let place = cell.worker.place(request(n, 1));
            let placed = tokio::time::timeout(stays, place).await;
            placed.is_ok_and(|placed| {
                let placed = placed.unwrap();
                placed.accept();
                true
            })
        });
    }
    let mut accepted = std::collections::BTreeSet::new();
    for (n, caller) in callers.into_iter().enumerate() {
        if caller.await {
            accepted.insert(operation(u8::try_from(n + 1).unwrap()));
        }
    }
    assert!(accepted.len() < 200, "nobody left");
    // Each sandbox the node was asked for is a caller's, or a stray, or was cancelled there.
    eventually(|| {
        let strays = cell.strays.strays.lock();
        let cancels = cell.nodes[0].seen(|seen| {
            let cancels = seen.cancels.iter().map(|cancel| &cancel.operation_id);
            cancels.cloned().collect::<std::collections::BTreeSet<_>>()
        });
        let asked = cell.nodes[0].seen(|seen| {
            let asked = seen.try_creates.iter().map(|create| &create.operation_id);
            asked.cloned().collect::<Vec<_>>()
        });
        asked.iter().all(|op| {
            accepted.iter().any(|taken| taken.to_string() == *op)
                || cancels.contains(op)
                || strays.iter().any(|(_, stray, _)| stray.to_string() == *op)
        })
    })
    .await;
    {
        let strays = cell.strays.strays.lock();
        assert!(strays.iter().all(|(_, op, _)| !accepted.contains(op)));
    }
    // Whoever holds something for a create is told that nothing of it is in doubt any more.
    for n in 1..=200 {
        let end = cell.worker.ended(operation(n));
        let end = tokio::time::timeout(Duration::from_secs(10), end).await;
        assert_eq!(end, Ok(true));
    }
}

#[tokio::test]
async fn a_node_that_leaves_the_membership_is_detached() {
    let cell = cell(&[("node-a", 0), ("node-b", 0)], settings()).await;
    cell.membership.set(&[cell.nodes[1].key()]);
    cell.worker.supervise_now();
    eventually(|| cell.worker.connected() == vec![cell.nodes[1].key()]).await;
    let placed = cell.worker.place(request(1, 64)).await.unwrap();
    assert_eq!(placed.node, cell.nodes[1].key());
}

#[tokio::test]
async fn a_node_that_is_reached_elsewhere_now_is_dialled_there() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    let node = &cell.nodes[0];
    let hellos = || node.seen(|seen| seen.hellos.len());
    // The same address again changes nothing.
    cell.membership.set(&[node.key()]);
    cell.worker.supervise_now();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(hellos(), 1);
    let elsewhere = "elsewhere:7443".to_owned();
    cell.membership.set_addressed(&[(node.key(), elsewhere)]);
    cell.worker.supervise_now();
    eventually(|| hellos() == 2 && cell.worker.is_ready()).await;
    assert!(cell.worker.place(request(1, 64)).await.is_ok());
}

#[tokio::test]
async fn a_replica_that_starts_dials_a_bounded_number_at_once_and_the_unreachable_seldom() {
    let dialer = FakeDialer::default();
    let membership = Arc::new(FakeMembership::default());
    let nodes: Vec<FakeNode> = (0..200)
        .map(|n| FakeNode::new(&format!("node-{n}"), 0))
        .collect();
    // Half of them are there.
    let (there, away) = nodes.split_at(100);
    for node in there {
        dialer.add(node);
    }
    membership.set(&nodes.iter().map(FakeNode::key).collect::<Vec<_>>());
    let mut config = WorkerConfig::new(scheduler(), DomainId::default_domain());
    config.supervise_every = Duration::from_millis(20);
    let (dials, most_open) = (Arc::clone(&dialer.dials), Arc::clone(&dialer.most_open));
    let worker = PlacementWorker::start(
        config,
        WorkerParts {
            dialer,
            keyring: Arc::new(NodeTokens),
            membership,
            clock: clock(),
            strays: None,
            stock_ends: None,
        },
    )
    .unwrap();
    eventually(|| worker.connected().len() == there.len()).await;
    // The supervisor looks 25 times more; the pause of a node that is away doubles at each dial.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let dials = dials.lock();
    let of = |node: &FakeNode| dials.iter().filter(|key| **key == node.key()).count();
    assert!(there.iter().all(|node| of(node) == 1));
    assert!(away.iter().all(|node| (1..=8).contains(&of(node))));
    let most = most_open.load(std::sync::atomic::Ordering::Relaxed);
    assert!((2..=64).contains(&most), "{most} dials at once");
}

#[tokio::test]
async fn a_node_that_leaves_hears_that_the_create_it_took_goes_on_elsewhere() {
    let cell = Arc::new(cell(&[("node-a", 0)], settings()).await);
    cell.nodes[0].on_create(OnCreate::CreatingThenReady(Duration::from_secs(60)));
    let placing = Arc::clone(&cell);
    let placed = tokio::spawn(async move { placing.worker.place(request(1, 64)).await });
    eventually(|| cell.nodes[0].seen(|seen| !seen.try_creates.is_empty())).await;
    cell.membership.set(&[]);
    cell.worker.supervise_now();
    // Its channel is closed by the time the engine gives the attempt up.
    eventually(|| cell.worker.connected().is_empty()).await;
    eventually(|| cell.nodes[0].seen(|seen| !seen.cancels.is_empty())).await;
    placed.abort();
}

#[tokio::test]
async fn a_channel_the_node_ends_is_dialled_again_with_a_rising_epoch() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    // How long ago it was heard is known while it has a channel and after that ended; of a node
    // that never had one, nothing is.
    let silent = |node: &FakeNode| cell.worker.silent_for(&node.key());
    assert!(silent(&cell.nodes[0]).unwrap() < Duration::from_secs(60));
    assert_eq!(silent(&FakeNode::new("node-z", 0)), None);
    let first = cell.nodes[0].seen(|seen| seen.hellos[0].stream_epoch);
    cell.nodes[0].end_channel();
    eventually(|| cell.nodes[0].seen(|seen| seen.hellos.len() >= 2)).await;
    let second = cell.nodes[0].seen(|seen| seen.hellos[1].stream_epoch);
    assert!(second > first);
    eventually(|| cell.worker.is_ready()).await;
    assert!(cell.worker.place(request(1, 64)).await.is_ok());
}

#[tokio::test]
async fn a_request_no_node_holds_is_unsupported_and_one_past_its_time_is_not_sent() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    let why = cell.worker.place(request(1, 1_000)).await.unwrap_err();
    assert_eq!(why.reason, Reason::Unsupported);
    assert!(why.attempts.is_empty());
    let mut late = request(2, 64);
    late.not_after = UnixMs(1);
    let why = cell.worker.place(late).await.unwrap_err();
    let refused = matches!(why.reason, Reason::Rejected { by_node: false, .. });
    assert!(refused, "{:?}", why.reason);
    assert!(cell.nodes[0].seen(|seen| seen.try_creates.is_empty()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_creates_from_many_callers_are_each_placed_once() {
    let cell = cell(
        &[("node-a", 0), ("node-b", 0), ("node-c", 0), ("node-d", 0)],
        settings(),
    )
    .await;
    let worker = Arc::new(cell.worker);
    let callers: Vec<_> = (1..=40u8)
        .map(|n| {
            let worker = Arc::clone(&worker);
            tokio::spawn(async move { worker.place(request(n, 16)).await })
        })
        .collect();
    let mut placed = Vec::new();
    for caller in callers {
        placed.push(caller.await.unwrap().unwrap());
    }
    let operations: std::collections::BTreeSet<OperationId> =
        placed.iter().map(|placed| placed.operation).collect();
    assert_eq!(operations.len(), 40);
    // Each create reached exactly one node once.
    let sent: usize = cell
        .nodes
        .iter()
        .map(|node| node.seen(|seen| seen.try_creates.len() + seen.redeems.len()))
        .sum();
    assert_eq!(sent, 40);
}

#[tokio::test]
async fn a_create_whose_time_ends_names_the_attempt_it_may_have_left() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    cell.nodes[0].on_create(OnCreate::Slow(Duration::from_secs(5)));
    let wait = Duration::from_millis(100);
    let why = cell
        .worker
        .place_within(request(1, 64), wait)
        .await
        .unwrap_err();
    assert_eq!(why.reason, Reason::Unplaced(Unplaced::OutcomeAmbiguous));
    assert_eq!(why.attempts, vec![cell.nodes[0].key()]);
    // It is ended at its node, and the sandbox it made is a stray to kill.
    let node = &cell.nodes[0];
    eventually(|| node.seen(|seen| !seen.cancels.is_empty())).await;
    eventually(|| cell.strays.strays.lock().len() == 1).await;
}

#[tokio::test]
async fn a_create_whose_time_ends_with_nothing_sent_is_refused_for_good() {
    let cell = cell_with_room_but_fragmented().await;
    for node in &cell.nodes {
        node.on_ticket(OnTicket::Hold);
    }
    let wait = Duration::from_millis(100);
    let why = cell
        .worker
        .place_within(request(1, 64), wait)
        .await
        .unwrap_err();
    assert_eq!(why.reason, Reason::DeadlineExceeded);
    assert!(why.attempts.is_empty());
    let tickets = |cancelled: bool| -> usize {
        cell.nodes
            .iter()
            .map(|node| {
                node.seen(|seen| {
                    if cancelled {
                        seen.cancelled_tickets.len()
                    } else {
                        seen.tickets.len()
                    }
                })
            })
            .sum()
    };
    eventually(|| tickets(true) > 0 && tickets(true) == tickets(false)).await;
}

#[tokio::test]
async fn a_second_submission_of_an_operation_leaves_the_first_its_answer() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    cell.nodes[0].on_create(OnCreate::CreatingThenReady(Duration::from_millis(100)));
    let first = cell.worker.place(request(1, 64));
    let second = async {
        tokio::time::sleep(Duration::from_millis(30)).await;
        cell.worker.place(request(1, 64)).await
    };
    let (first, second) = tokio::join!(first, second);
    assert_eq!(second.unwrap_err().reason, Reason::Duplicate);
    assert_eq!(first.unwrap().node, cell.nodes[0].key());
}

#[tokio::test]
async fn a_call_waits_no_longer_than_the_create_has_left() {
    let mut slow = settings();
    slow.node_request_timeout_ms = 30_000;
    let cell = cell(&[("node-a", 0)], slow).await;
    let node = &cell.nodes[0];
    node.on_create(OnCreate::Slow(Duration::from_secs(20)));
    let mut short = request(1, 64);
    short.not_after = short.arrival.plus(200);
    let begun = std::time::Instant::now();
    let placed = cell.worker.place(short).await;
    assert!(placed.is_ok(), "the question found it: {placed:?}");
    assert!(begun.elapsed() < Duration::from_secs(5));
    let asked = node.seen(|seen| (seen.try_creates[0].budget_ms, seen.queries.len()));
    assert!(asked.0 <= 200 && asked.1 >= 1, "{asked:?}");
}

#[tokio::test]
async fn a_node_that_never_answers_delays_no_create_of_another() {
    let mut patient = settings();
    patient.node_request_timeout_ms = 30_000;
    let cell = cell(&[("node-a", 0), ("node-b", 0)], patient).await;
    for node in &cell.nodes {
        node.on_create(OnCreate::Slow(Duration::from_secs(20)));
    }
    let asked = |node: &FakeNode| node.seen(|seen| !seen.try_creates.is_empty());
    let other = async {
        eventually(|| cell.nodes.iter().any(asked)).await;
        let hung = cell.nodes.iter().position(asked).unwrap();
        let free = &cell.nodes[1 - hung];
        free.on_create(OnCreate::Ready);
        // Only the other node has this much left.
        let place = cell.worker.place(request(2, 224));
        let placed = tokio::time::timeout(Duration::from_secs(5), place).await;
        assert_eq!(placed.unwrap().unwrap().node, free.key());
    };
    tokio::select! {
        ended = cell.worker.place(request(1, 64)) => panic!("nothing answered it: {ended:?}"),
        () = other => {}
    }
}

#[tokio::test]
async fn a_wait_whose_channels_ended_does_not_wait_for_its_re_probe() {
    let mut patient = settings();
    patient.ticket_reprobe_ms = 60_000;
    let names = [("node-a", 200), ("node-b", 200)];
    let cell = cell(&names, patient).await;
    for node in &cell.nodes {
        node.on_ticket(OnTicket::Hold);
    }
    let all = |cell: &Cell| -> usize {
        cell.nodes
            .iter()
            .map(|node| node.seen(|seen| seen.tickets.len()))
            .sum()
    };
    let place = cell.worker.place(request(1, 64));
    let ends = async {
        eventually(|| all(&cell) >= 1).await;
        for node in &cell.nodes {
            node.on_ticket(OnTicket::Offer(Duration::from_millis(5)));
            node.end_channel();
        }
    };
    let (placed, ()) = tokio::join!(tokio::time::timeout(Duration::from_secs(8), place), ends);
    assert!(placed.unwrap().is_ok());
}

#[tokio::test]
async fn every_unary_call_tells_the_node_its_bound_and_a_create_with_none_left_is_not_sent() {
    let cell = cell(&[("node-a", 0)], settings()).await;
    let node = &cell.nodes[0];
    let service =
        agentrun_placement_wire::placement::v1::node_placement_server::NodePlacementServer::new(
            node.clone(),
        );
    let client = NodeClient::new(node.key(), service, None, Duration::from_secs(5)).unwrap();
    let create = |budget_ms| wire::TryCreateRequest {
        operation_id: operation(7).to_string(),
        budget_ms,
        ..wire::TryCreateRequest::default()
    };
    let none = client.try_create(create(0)).await;
    assert!(matches!(none, CallOutcome::NotSent), "{none:?}");
    let redeemed = client
        .create_with_offer(wire::CreateWithOfferRequest::default())
        .await;
    assert!(matches!(redeemed, CallOutcome::NotSent), "{redeemed:?}");
    assert!(node.seen(|seen| seen.bounds.is_empty()));

    let _ = client.try_create(create(1_000)).await;
    let _ = client.try_create(create(60_000)).await;
    let take = |budget_ms| wire::TakeWarmRequest {
        budget_ms,
        ..wire::TakeWarmRequest::default()
    };
    let none = client.take_warm(take(0)).await;
    assert!(matches!(none, CallOutcome::NotSent), "{none:?}");
    let _ = client.take_warm(take(60_000)).await;
    let _ = client.query_operation(operation(7)).await;
    let _ = client
        .cancel_create(operation(7), request(7, 64).tenant)
        .await;
    let told = node.seen(|seen| seen.bounds.clone());
    let ms = |text: &Option<String>| -> u64 {
        let text = text.as_deref().unwrap();
        let (count, unit) = text.split_at(text.len() - 1);
        let count: u64 = count.parse().unwrap();
        match unit {
            "n" => count / 1_000_000,
            "u" => count / 1_000,
            "m" => count,
            "S" => count * 1_000,
            other => panic!("the unit {other}"),
        }
    };
    let told: Vec<_> = told
        .iter()
        .map(|(call, bound)| (*call, ms(bound)))
        .collect();
    assert_eq!(
        told,
        [
            ("try_create", 1_000),
            ("try_create", 5_000),
            ("take_warm", 5_000),
            ("query_operation", 5_000),
            ("cancel_create", 5_000),
        ]
    );
}

#[tokio::test]
async fn an_offer_for_one_create_is_taken_while_another_waits_without_one() {
    let cell = cell_with_room_but_fragmented().await;
    for node in &cell.nodes {
        node.on_ticket(OnTicket::Hold);
    }
    let cell = Arc::new(cell);
    let waiting = {
        let cell = Arc::clone(&cell);
        tokio::spawn(async move { cell.worker.place(request(1, 64)).await })
    };
    eventually(|| tickets(&cell) == 3).await;
    // The first holds its tickets; only the second is offered room.
    for node in &cell.nodes {
        node.on_ticket(OnTicket::Offer(Duration::ZERO));
    }
    let second = tokio::time::timeout(Duration::from_secs(2), cell.worker.place(request(2, 64)));
    let placed = second.await.expect("it waited for the first").unwrap();
    assert_eq!(placed.operation, operation(2));
    assert!(!waiting.is_finished(), "the first still waits");
    waiting.abort();
}

/// How many tickets the nodes of `cell` got.
fn tickets(cell: &Cell) -> usize {
    cell.nodes
        .iter()
        .map(|node| node.seen(|seen| seen.tickets.len()))
        .sum()
}

#[tokio::test]
async fn a_wait_for_an_offer_ends_with_the_create_s_time_and_leaves_nothing() {
    let cell = cell_with_room_but_fragmented().await;
    for node in &cell.nodes {
        node.on_ticket(OnTicket::Hold);
    }
    let mut short = request(1, 64);
    short.not_after = short.arrival.plus(700);
    let outcome = cell.worker.place(short).await;
    assert_eq!(outcome.unwrap_err().reason, Reason::DeadlineExceeded);
    // Its tickets are withdrawn, and the next create of its size finds the room it waited for.
    eventually(|| {
        let ended: usize = cell
            .nodes
            .iter()
            .map(|node| node.seen(|seen| seen.cancelled_tickets.len()))
            .sum();
        ended >= 3
    })
    .await;
    for node in &cell.nodes {
        node.on_ticket(OnTicket::Offer(Duration::ZERO));
    }
    cell.worker.place(request(2, 64)).await.unwrap();
}

#[tokio::test]
async fn a_caller_that_leaves_a_wait_waits_for_no_node() {
    let cell = Arc::new(cell_with_room_but_fragmented().await);
    // One create at a time: the next is sent once the first is over.
    let one = TenantTerms {
        max_admitted_operations: 1,
        ..TenantTerms::default()
    };
    cell.worker.set_terms(tenant(), one).unwrap();
    for node in &cell.nodes {
        node.on_ticket(OnTicket::Hold);
    }
    let waiting = {
        let cell = Arc::clone(&cell);
        tokio::spawn(async move { cell.worker.place(request(1, 64)).await })
    };
    eventually(|| tickets(&cell) == 3).await;
    // Every node's channel reads nothing more: a ticket's cancel is never answered.
    for node in &cell.nodes {
        node.stop_reading();
    }
    waiting.abort();
    assert!(waiting.await.unwrap_err().is_cancelled());
    let next = cell.worker.place(request(2, 32));
    tokio::time::timeout(Duration::from_millis(500), next)
        .await
        .expect("the first still holds its place")
        .unwrap();
}

/// A node that finds a ticket's create already under way answers with it: the create is ready
/// there, and the room another node offers it goes back at once.
#[tokio::test]
async fn a_create_a_node_had_committed_declines_what_another_offers() {
    let cell = cell(&[("node-a", 200), ("node-b", 200)], settings()).await;
    cell.nodes[0].on_ticket(OnTicket::Commit(Duration::from_millis(5)));
    cell.nodes[1].on_ticket(OnTicket::Offer(Duration::from_millis(100)));
    let placed = cell.worker.place(request(1, 64)).await.unwrap();
    assert_eq!(placed.node, cell.nodes[0].key());
    let other = &cell.nodes[1];
    eventually(|| other.seen(|seen| seen.declines.len() == 1)).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    other.seen(|seen| {
        assert_eq!(seen.declines.len(), 1);
        assert_eq!(seen.declines[0].operation_id, operation(1).to_string());
        assert!(seen.redeems.is_empty() && seen.try_creates.is_empty());
    });
}
