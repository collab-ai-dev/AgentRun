//! What the counters of the scheduler say of a cell whose nodes are scripted. The counters are of
//! the process, so this is one test in a process of its own.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_placement::engine::{CreateKind, PlaceRequest};
use agentrun_cp_placement::metrics::{
    AttemptLabels, AttemptResult, Charge, Evidence, Mechanism, OperationsIn, PLACEMENT_METRICS,
    PassedOver, Requeue, StrayReason, WaitEnd,
};
use agentrun_cp_placement::worker::{
    Membership, PlacementWorker, Strays, WorkerConfig, WorkerParts,
};
use agentrun_identity::{OperationId, SchedulerInstanceId, Uuid};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_scheduling::{
    DomainId, PlacementConstraints, PlacementSettings, ResourceVector, UnixMs,
};

use support::{
    FakeDialer, FakeMembership, FakeNode, NodeTokens, OnCreate, StrayLog, clock, eventually, now,
    tenant,
};

struct Cell {
    worker: PlacementWorker<FakeDialer>,
    nodes: Vec<FakeNode>,
    membership: Arc<FakeMembership>,
}

/// A cell of nodes with 256 of memory, of which each has `committed`.
async fn cell(names: &[&str], committed: u64) -> Cell {
    let dialer = FakeDialer::default();
    let membership = Arc::new(FakeMembership::default());
    let nodes: Vec<FakeNode> = names
        .iter()
        .map(|name| FakeNode::new(name, committed))
        .collect();
    for node in &nodes {
        dialer.add(node);
    }
    membership.set(&nodes.iter().map(FakeNode::key).collect::<Vec<_>>());
    let instance = SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let mut config = WorkerConfig::new(instance, DomainId::default_domain());
    config.settings = PlacementSettings {
        round_interval_ms: 5,
        node_request_timeout_ms: 2_000,
        ..PlacementSettings::default()
    };
    config.supervise_every = Duration::from_millis(50);
    let worker = PlacementWorker::start(
        config,
        WorkerParts {
            dialer,
            keyring: Arc::new(NodeTokens),
            membership: Arc::clone(&membership) as Arc<dyn Membership>,
            clock: clock(),
            strays: Some(Arc::new(StrayLog::default()) as Arc<dyn Strays>),
        },
    )
    .unwrap();
    worker.supervise_now();
    eventually(|| worker.connected().len() == nodes.len() && worker.is_ready()).await;
    Cell {
        worker,
        nodes,
        membership,
    }
}

fn request(n: u8) -> PlaceRequest {
    let arrival = now();
    PlaceRequest {
        operation: OperationId::from_uuid(Uuid::from_bytes([n; 16])),
        tenant: tenant(),
        arrival,
        not_after: arrival.plus(10_000),
        queue_until: UnixMs(u64::MAX),
        request: ResourceVector::of(&[("memory", 64), ("sandbox", 1)]).unwrap(),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        workload: br#"{"start":{}}"#.to_vec(),
        kind: CreateKind::Create { stock: None },
    }
}

fn attempts(mechanism: Mechanism, result: AttemptResult) -> u64 {
    let of = AttemptLabels { mechanism, result };
    PLACEMENT_METRICS.attempts_total.get(of)
}

fn evidence(says: Evidence) -> u64 {
    PLACEMENT_METRICS.node_evidence_total.get(says)
}

#[tokio::test]
async fn what_becomes_of_creates_is_counted() {
    let m = &PLACEMENT_METRICS;

    // One create, sent once and accepted.
    let plain = cell(&["node-a"], 0).await;
    plain.worker.place(request(1)).await.unwrap().accept();
    assert_eq!(m.grants_total.get(()), 1);
    assert_eq!(attempts(Mechanism::Direct, AttemptResult::Accepted), 1);
    assert_eq!(evidence(Evidence::Success), 1);
    // It is over, and no report of its node shows it yet.
    eventually(|| {
        m.operations.get(OperationsIn::Sent) == 0 && m.charges.get(Charge::Creating) == 1
    })
    .await;

    // A create its caller leaves while the node starts it: its sandbox is nobody's.
    plain.nodes[0].on_create(OnCreate::CreatingThenReady(Duration::from_millis(400)));
    let left = tokio::time::timeout(Duration::from_millis(100), plain.worker.place(request(2)));
    assert!(left.await.is_err());
    let strays = |why| m.strays_total.get(why);
    eventually(|| {
        strays(StrayReason::StillCreating)
            + strays(StrayReason::LateReady)
            + strays(StrayReason::CancelledReady)
            > 0
    })
    .await;
    assert_eq!(attempts(Mechanism::Direct, AttemptResult::Accepted), 2);
    drop(plain);

    // Both nodes fail their host: the create is tried again once, and each says so of its node.
    let failing = cell(&["node-a", "node-b"], 0).await;
    for node in &failing.nodes {
        node.on_create(OnCreate::Fail(wire::FailureClass::HostFault));
    }
    assert!(failing.worker.place(request(3)).await.is_err());
    assert_eq!(attempts(Mechanism::Direct, AttemptResult::Fault), 2);
    assert_eq!(m.requeues_total.get(Requeue::HostFault), 1);
    assert_eq!(evidence(Evidence::Fault), 2);
    drop(failing);

    // No node has room now: the create waits at three, and one offer is redeemed.
    let full = cell(&["node-a", "node-b", "node-c", "node-d"], 200).await;
    full.worker.place(request(4)).await.unwrap().accept();
    assert_eq!(attempts(Mechanism::Offer, AttemptResult::Accepted), 1);
    assert_eq!(m.tickets_total.get(WaitEnd::Redeemed), 1);
    assert_eq!(m.offers_total.get(WaitEnd::Redeemed), 1);
    let ended = [
        WaitEnd::Redeemed,
        WaitEnd::Declined,
        WaitEnd::Expired,
        WaitEnd::Cancelled,
        WaitEnd::Terminated,
        WaitEnd::NodeLost,
    ];
    eventually(|| {
        ended
            .map(|end| m.tickets_total.get(end))
            .iter()
            .sum::<u64>()
            == 3
    })
    .await;
    drop(full);

    // The node that took a create leaves the cell.
    let leaving = Arc::new(cell(&["node-a"], 0).await);
    leaving.nodes[0].on_create(OnCreate::CreatingThenReady(Duration::from_secs(60)));
    let placing = Arc::clone(&leaving);
    let placed = tokio::spawn(async move { placing.worker.place(request(5)).await });
    eventually(|| leaving.nodes[0].seen(|seen| !seen.try_creates.is_empty())).await;
    assert_eq!(m.attempts_passed_over_total.get(PassedOver::NodeLeft), 0);
    leaving.membership.set(&[]);
    leaving.worker.supervise_now();
    eventually(|| m.attempts_passed_over_total.get(PassedOver::NodeLeft) == 1).await;
    placed.abort();
}
