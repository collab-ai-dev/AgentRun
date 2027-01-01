#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The fact stream, served in process to the generated client and consumed by the fact wire's
//! consumer: the opening frames, state reports at acks and beats, roster deltas as rows change,
//! resyncs, and the refusals before any fact.

mod support;

use std::time::Duration;

use agentrun_fact_wire::common::v1::ContractVersion;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::node::v1::node_facts_client::NodeFactsClient;
use agentrun_fact_wire::{FactConsumer, FactEvent, RosterOutcome};
use agentrun_identity::{NodeId, OperationId, SemanticDigest, Uuid};
use agentrun_node::Mutation;
use agentrun_scheduling::NodeKey;
use support::{ADMIN, CONTROL, TestNode, call};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Code, Request, Streaming};

const ALL: [facts::StateSection; 4] = [
    facts::StateSection::Totals,
    facts::StateSection::Tenants,
    facts::StateSection::Host,
    facts::StateSection::Counts,
];

fn subscribe(major: u32, sections: &[facts::StateSection]) -> facts::FactRequest {
    facts::FactRequest {
        body: Some(facts::fact_request::Body::Subscribe(facts::FactSubscribe {
            version: Some(ContractVersion { major, minor: 0 }),
            consumer_id: "scheduler-1".to_owned(),
            roster_cursor: 0,
            sections: sections.iter().map(|section| *section as i32).collect(),
        })),
    }
}

#[derive(Debug)]
struct Stream {
    requests: mpsc::Sender<facts::FactRequest>,
    facts: Streaming<facts::NodeFact>,
    consumer: FactConsumer,
}

impl Stream {
    /// The next frame, applied by the consumer.
    async fn next(&mut self) -> FactEvent {
        let fact = tokio::time::timeout(Duration::from_secs(5), self.facts.message())
            .await
            .expect("a fact within 5 s")
            .unwrap()
            .expect("the stream runs");
        self.consumer.accept(&fact).unwrap()
    }

    /// Frames until a roster event.
    async fn roster(&mut self) -> RosterOutcome {
        loop {
            if let FactEvent::Roster(outcome) = self.next().await {
                return outcome;
            }
        }
    }

    /// Frames until a state report.
    async fn state(&mut self) -> agentrun_fact_wire::Changes {
        loop {
            match self.next().await {
                FactEvent::State(changes) => return changes,
                FactEvent::Gap { why, .. } => panic!("a gap: {why:?}"),
                _ => {}
            }
        }
    }

    async fn send(&self, body: facts::fact_request::Body) {
        self.requests
            .send(facts::FactRequest { body: Some(body) })
            .await
            .unwrap();
    }
}

fn key(node: &TestNode) -> NodeKey {
    NodeKey::new(NodeId::parse("node1").unwrap(), node.instance())
}

async fn open(
    node: &TestNode,
    token: &str,
    first: facts::FactRequest,
) -> Result<Stream, tonic::Status> {
    let (requests, receiver) = mpsc::channel(16);
    requests.send(first).await.unwrap();
    let mut client = NodeFactsClient::new(node.api.fact_service());
    let mut request = Request::new(ReceiverStream::new(receiver));
    request
        .metadata_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    let facts = client.subscribe(request).await?.into_inner();
    Ok(Stream {
        requests,
        facts,
        consumer: FactConsumer::new(key(node), true),
    })
}

async fn opened(node: &TestNode) -> Stream {
    let mut stream = open(node, CONTROL, subscribe(1, &ALL)).await.unwrap();
    assert!(matches!(
        stream.next().await,
        FactEvent::Inventory { opening: true, .. }
    ));
    assert!(matches!(stream.next().await, FactEvent::State(_)));
    assert!(matches!(stream.roster().await, RosterOutcome::Reset { .. }));
    assert!(stream.consumer.is_open());
    stream
}

fn mutation() -> Mutation {
    let operation = OperationId::from_uuid(Uuid::now_v7());
    Mutation {
        operation_id: operation,
        digest: SemanticDigest::of_bytes(operation.to_string().as_bytes()),
        run: None,
    }
}

fn kill(node: &TestNode, sandbox: agentrun_identity::SandboxId) {
    node.engine().kill(sandbox, mutation()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_opens_with_the_inventory_a_full_report_and_a_roster_reset() {
    let node = TestNode::new();
    let running = node.create();
    let mut stream = open(&node, CONTROL, subscribe(1, &ALL)).await.unwrap();
    let FactEvent::Inventory { inventory, opening } = stream.next().await else {
        panic!("the first fact is the inventory");
    };
    assert!(opening);
    assert_eq!(inventory.key, key(&node));
    assert_eq!(inventory.tag, node.tag());
    assert!(
        inventory
            .traits
            .capabilities
            .contains(&"backend.simulated".to_owned())
    );
    assert!(
        inventory
            .traits
            .capabilities
            .contains(&"virt.hardware".to_owned())
    );
    // The simulated backend cuts a disk; this node has nothing to boot a registered template from.
    let stated = &inventory.traits.capabilities;
    assert!(stated.contains(&"capture.disk".to_owned()), "{stated:?}");
    assert!(stated.contains(&"disk.versions".to_owned()), "{stated:?}");
    assert!(!stated.iter().any(|name| name.starts_with("guest.")));
    assert_eq!(inventory.traits.root_realizations, ["assembled"]);
    let FactEvent::State(changes) = stream.next().await else {
        panic!("then a full report");
    };
    assert!(changes.full);
    let state = stream.consumer.state();
    assert_eq!(state.counts().unwrap().running, 1);
    assert!(!state.host().unwrap().draining);
    let held = state
        .tenant(&support::tenant())
        .expect("the tenant holds its sandbox");
    assert_eq!(held.get("sandbox"), 1);
    assert_eq!(
        state.check(&inventory.allocatable),
        None,
        "the tenants hold what the totals commit"
    );
    let RosterOutcome::Reset { upserted, removed } = stream.roster().await else {
        panic!("then a roster reset");
    };
    assert!(removed.is_empty());
    assert_eq!(upserted.len(), 1);
    assert_eq!(upserted[0].sandbox(), running);
    let roster = stream.consumer.roster().unwrap();
    let entry = roster.entries().next().unwrap();
    assert_eq!(entry.canonical.state, 3);
    assert!(entry.own_tag);
    assert_eq!(roster.digest(), node.api.roster().digest().1);
}

#[tokio::test(flavor = "multi_thread")]
async fn rows_that_change_reach_the_roster_and_an_ack_answers_a_report() {
    let node = TestNode::new();
    let mut stream = opened(&node).await;
    let sandbox = node.create();
    // The store's cursor passes other commits too, which a delta states with no entry.
    loop {
        let RosterOutcome::Applied { upserted, removed } = stream.roster().await else {
            panic!("an incremental delta");
        };
        assert!(removed.is_empty());
        if upserted.iter().any(|entry| entry.sandbox() == sandbox) {
            break;
        }
    }
    stream
        .send(facts::fact_request::Body::Ack(facts::FactAck {
            acked_sequence: 4,
        }))
        .await;
    // A report of a moment before may be on its way still.
    loop {
        assert!(!stream.state().await.full);
        if stream.consumer.state().counts().unwrap().running == 1 {
            break;
        }
    }
    assert_eq!(
        stream
            .consumer
            .state()
            .tenant(&support::tenant())
            .unwrap()
            .get("sandbox"),
        1
    );

    kill(&node, sandbox);
    loop {
        match stream.roster().await {
            RosterOutcome::Applied { removed, .. }
                if removed.iter().any(|entry| entry.sandbox() == sandbox) =>
            {
                break;
            }
            RosterOutcome::Applied { .. } => {}
            other => panic!("an unexpected roster outcome {other:?}"),
        }
    }
    assert!(stream.consumer.roster().unwrap().is_empty());
    assert_eq!(
        stream.consumer.roster().unwrap().digest(),
        node.api.roster().digest().1
    );
    // The next report drops the tenant whose rows ended.
    stream
        .send(facts::fact_request::Body::Ack(facts::FactAck {
            acked_sequence: 9,
        }))
        .await;
    loop {
        stream.state().await;
        if stream.consumer.state().tenant(&support::tenant()).is_none() {
            break;
        }
    }
    assert_eq!(stream.consumer.state().counts().unwrap().running, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn beats_carry_reports_and_a_resync_answers_a_full_one() {
    let node = TestNode::new();
    let mut stream = opened(&node).await;
    let beat = stream.state().await;
    assert!(!beat.full, "a beat is a change report");
    stream
        .send(facts::fact_request::Body::Resync(facts::StateResync {}))
        .await;
    loop {
        if stream.state().await.full {
            break;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drain_reaches_the_host_section() {
    let node = TestNode::new();
    let mut stream = opened(&node).await;
    node.engine().hold_drain("operator").unwrap();
    loop {
        stream.state().await;
        if stream.consumer.state().host().unwrap().draining {
            break;
        }
    }
    assert_eq!(
        stream.consumer.state().host().unwrap().drain_progress,
        agentrun_fact_wire::DrainProgress::Empty
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drain_held_or_ended_is_reported_at_once_not_at_the_next_beat() {
    let (node, mut stream) = quiet().await;
    let router = node.router();
    for hold in [true, false] {
        let method = if hold { "POST" } else { "DELETE" };
        let answer = call(&router, method, "/v1/drain", Some(ADMIN), &[], None).await;
        assert_eq!(answer.status, http::StatusCode::OK);
        tokio::time::timeout(Duration::from_millis(1_500), async {
            loop {
                stream.state().await;
                if stream.consumer.state().host().unwrap().draining == hold {
                    break;
                }
            }
        })
        .await
        .expect("the drain's change is reported within 1.5 s");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn many_tenants_and_sandboxes_keep_digests_that_match() {
    let node = TestNode::new();
    let tenants: Vec<_> = (0..5u64)
        .map(|n| agentrun_identity::TenantId::from_value(100 + n).unwrap())
        .collect();
    let mut created = Vec::new();
    for tenant in &tenants {
        created.push(node.create_for(*tenant));
    }
    let mut stream = opened(&node).await;
    assert_eq!(stream.consumer.roster().unwrap().len(), 5);
    for sandbox in created.iter().take(2) {
        kill(&node, *sandbox);
    }
    let extra = node.create_for(tenants[0]);
    // The stream follows the store: once the last change reached it, its view is the store's.
    node.api
        .roster()
        .advance(node.engine().store().roster_cursor().0);
    let target = node.api.roster().digest().1;
    loop {
        if stream.consumer.roster().unwrap().digest() == target {
            break;
        }
        stream.roster().await;
    }
    let roster = stream.consumer.roster().unwrap();
    assert_eq!(roster.len(), 4);
    let entry = roster
        .entries()
        .find(|entry| entry.canonical.sandbox_key == extra.id())
        .unwrap();
    assert_eq!(entry.canonical.state, 3, "the newest sandbox runs");
    stream
        .send(facts::fact_request::Body::Ack(facts::FactAck {
            acked_sequence: 1,
        }))
        .await;
    loop {
        stream.state().await;
        if stream.consumer.state().tenants().count() == 4 {
            break;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subscription_is_refused_before_any_fact() {
    let node = TestNode::new();
    let other_major = open(&node, CONTROL, subscribe(2, &ALL)).await.unwrap_err();
    assert_eq!(other_major.code(), Code::FailedPrecondition);
    assert_eq!(other_major.metadata().get("retry-after").unwrap(), "5");
    let no_section = open(&node, CONTROL, subscribe(1, &[])).await.unwrap_err();
    assert_eq!(no_section.code(), Code::InvalidArgument);
    let mut unknown = subscribe(1, &ALL);
    if let Some(facts::fact_request::Body::Subscribe(subscription)) = &mut unknown.body {
        subscription.sections.push(99);
    }
    let unknown = open(&node, CONTROL, unknown).await.unwrap_err();
    assert_eq!(unknown.code(), Code::InvalidArgument);
    let ack_first = facts::FactRequest {
        body: Some(facts::fact_request::Body::Ack(facts::FactAck {
            acked_sequence: 1,
        })),
    };
    let not_subscribe = open(&node, CONTROL, ack_first).await.unwrap_err();
    assert_eq!(not_subscribe.code(), Code::InvalidArgument);
    let token = open(&node, "wrong", subscribe(1, &ALL)).await.unwrap_err();
    assert_eq!(token.code(), Code::Unauthenticated);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_past_the_limit_is_refused_and_its_place_returns() {
    let node = TestNode::build(|_, api| api.fact_streams = 1, true);
    let first = opened(&node).await;
    let refused = open(&node, CONTROL, subscribe(1, &ALL)).await.unwrap_err();
    assert_eq!(refused.code(), Code::ResourceExhausted);
    assert_eq!(refused.metadata().get("retry-after").unwrap(), "5");
    drop(first);
    let mut reopened = None;
    for _ in 0..50 {
        if let Ok(stream) = open(&node, CONTROL, subscribe(1, &ALL)).await {
            reopened = Some(stream);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(reopened.is_some(), "a closed stream gives its place back");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_subscription_ends_the_stream() {
    let node = TestNode::new();
    let mut stream = opened(&node).await;
    stream.requests.send(subscribe(1, &ALL)).await.unwrap();
    loop {
        match tokio::time::timeout(Duration::from_secs(5), stream.facts.message())
            .await
            .unwrap()
        {
            Ok(Some(_)) => {}
            Ok(None) => panic!("the stream ends with a status"),
            Err(status) => {
                assert_eq!(status.code(), Code::InvalidArgument);
                break;
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_taking_inventory_serves_no_stream() {
    let node = TestNode::build(|_, _| {}, false);
    let refused = open(&node, CONTROL, subscribe(1, &ALL)).await.unwrap_err();
    assert_eq!(refused.code(), Code::Unavailable);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fact_listener_routes_both_services_over_grpc() {
    use tower::ServiceExt;
    let node = TestNode::new();
    for path in [
        "/agentrun.node.v1.NodeFacts/Subscribe",
        "/agentrun.placement.v1.NodePlacement/QueryOperation",
    ] {
        let request = http::Request::builder()
            .method("POST")
            .uri(path)
            .header("content-type", "application/grpc")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = node.api.fact_router().oneshot(request).await.unwrap();
        assert_eq!(response.status(), http::StatusCode::OK, "{path}");
        let grpc = response
            .headers()
            .get("grpc-status")
            .map(|value| value.to_str().unwrap().to_owned());
        // The gRPC service answered: a stream with no credential is unauthenticated, a unary
        // call with no message does not decode.
        assert!(
            grpc.is_some_and(|code| code == "16" || code == "13"),
            "{path}"
        );
    }
    let unknown = http::Request::builder()
        .method("POST")
        .uri("/agentrun.other.v1.Nothing/Call")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = node.api.fact_router().oneshot(unknown).await.unwrap();
    assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_inventory_names_the_origin_the_restore_format_and_the_peer_key_and_reports_holdings() {
    let templates = tempfile::tempdir().unwrap();
    let record = agentrun_node::subsystems::TemplateRecord {
        reference: "t0a1b2c3/base@1".to_owned(),
        identity: Some(serde_json::json!({"root": "sha256:test"})),
        spec: agentrun_vmm_ir::test_support::linux_spec("/tmp/facts").unwrap(),
        disk_mib: 1_024,
        disk_base: None,
        kernel: None,
        boot_args: String::new(),
        before_checkpoint: false,
        after_restore: false,
        agent_wire: 1,
        network_adapter_profile_version: 1,
        chains: None,
    };
    std::fs::write(
        templates.path().join("base.json"),
        serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
    let held = templates.path().to_path_buf();
    let node = TestNode::build(
        move |_, api| {
            api.origins = vec!["origin-a".to_owned(), String::new(), "origin-a".to_owned()];
            api.templates = Some(std::sync::Arc::new(
                agentrun_node_api::TemplateHoldings::new(held),
            ));
            api.peer_key = agentrun_node_api::PeerKey::new(|| Some([7; 32]));
        },
        true,
    );
    let tag = node.api.engine().identity().node_tag();
    let mut stream = open(
        &node,
        CONTROL,
        subscribe(
            1,
            &[
                facts::StateSection::Totals,
                facts::StateSection::Holdings,
                facts::StateSection::Warm,
                facts::StateSection::Images,
            ],
        ),
    )
    .await
    .unwrap();
    let FactEvent::Inventory {
        inventory: decoded, ..
    } = stream.next().await
    else {
        panic!("the first fact is the inventory");
    };
    assert_eq!(decoded.tag, tag);
    assert_eq!(
        decoded.traits.origins,
        ["origin-a"],
        "the configured origin, once"
    );
    assert_eq!(
        decoded.traits.restore_formats.len(),
        1,
        "the driver's restore format"
    );
    assert!(
        !decoded.traits.cpu_templates.is_empty(),
        "the driver's CPU templates"
    );
    let FactEvent::State(changes) = stream.next().await else {
        panic!("then a full report");
    };
    assert!(changes.full);
    let state = stream.consumer.state();
    let holdings = state
        .holdings()
        .expect("a node with a holdings source states them");
    assert!(holdings.templates.contains_key("t0a1b2c3/base@1"));
    assert_eq!(state.images().map(|images| images.len()), Some(0));
    assert_eq!(state.warm().len(), 0);
}

/// The path from the store to a stream: a touch writes the sandbox's row, and the roster shows
/// none of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_touch_moves_the_row_and_not_the_roster() {
    let (node, mut stream) = quiet().await;
    // Its run has no deadline, so no touch of it can cross a bucket.
    let sandbox = node.create();
    let shown = |stream: &Stream| {
        let mut entries = stream.consumer.roster().unwrap().entries();
        entries
            .any(|entry| entry.canonical.sandbox_key == sandbox.id() && entry.canonical.state == 3)
    };
    while !shown(&stream) {
        stream.roster().await;
    }
    let published = node.api.roster().digest();
    let seq = |node: &TestNode| node.engine().store().roster_cursor().0;
    let before = seq(&node);
    for _ in 0..20 {
        node.engine().touch(sandbox, mutation()).unwrap();
    }
    assert!(seq(&node) > before, "each touch is a write of the row");
    node.api.roster().advance(seq(&node));
    assert_eq!(node.api.roster().digest(), published);
}

/// A stream of a node whose beat is a minute away: what it says before is said of a change.
async fn quiet() -> (TestNode, Stream) {
    let node = TestNode::build(|_, api| api.beat_interval = Duration::from_secs(60), true);
    let stream = opened(&node).await;
    (node, stream)
}

fn totals(stream: &Stream) -> (u64, u64) {
    let totals = stream.consumer.state().totals().unwrap();
    (totals.capacity_revision, totals.committed.get("sandbox"))
}

#[tokio::test(flavor = "multi_thread")]
async fn room_that_is_taken_or_freed_is_reported_when_it_moves() {
    let (node, mut stream) = quiet().await;
    let (first, held) = totals(&stream);
    assert_eq!(held, 0);
    let asked = tokio::time::Instant::now();
    let sandbox = node.create();
    while totals(&stream).1 != 1 {
        stream.state().await;
    }
    let (taken, _) = totals(&stream);
    assert!(taken > first, "the room moved with its revision");
    // Nothing asks for a report: the sandbox ends, and its room is told.
    kill(&node, sandbox);
    while totals(&stream).1 != 0 {
        stream.state().await;
    }
    assert!(totals(&stream).0 > taken);
    assert!(
        asked.elapsed() < Duration::from_secs(3),
        "well before the beat"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn every_stream_of_a_node_reads_the_same_states() {
    let (node, mut one) = quiet().await;
    let mut other = opened(&node).await;
    for _ in 0..3 {
        node.create();
    }
    while totals(&one).1 != 3 {
        one.state().await;
    }
    while totals(&other).1 != 3 {
        other.state().await;
    }
    assert_eq!(totals(&one), totals(&other));
}

/// A higher revision knows more: a scheduler ends what it holds against a node by it. Sandboxes that
/// start and stay are only ever added to what a stream has read, and each revision says the same to
/// all of them, however many streams read while the rows move.
#[tokio::test(flavor = "multi_thread")]
async fn a_state_never_goes_back_on_any_of_many_streams() {
    const STARTS: u64 = 24;
    let node = std::sync::Arc::new(TestNode::new());
    let mut readers = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let mut stream = opened(&node).await;
        readers.spawn(async move {
            let mut read = vec![totals(&stream)];
            while read.last().is_none_or(|(_, held)| *held < STARTS) {
                stream.state().await;
                read.push(totals(&stream));
            }
            read
        });
    }
    let writers = (0..4).map(|_| {
        let node = std::sync::Arc::clone(&node);
        tokio::task::spawn_blocking(move || {
            for _ in 0..STARTS / 4 {
                node.create();
            }
        })
    });
    for writer in writers.collect::<Vec<_>>() {
        writer.await.unwrap();
    }
    let mut known = std::collections::BTreeMap::new();
    while let Some(read) = readers.join_next().await {
        let read = read.unwrap();
        assert!(
            read.windows(2)
                .all(|pair| pair[0].0 <= pair[1].0 && pair[0].1 <= pair[1].1),
            "{read:?}"
        );
        for (revision, held) in read {
            assert_eq!(*known.entry(revision).or_insert(held), held, "{revision}");
        }
    }
    assert!(known.len() > 2, "{known:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_two_states_of_one_revision_differ_and_none_passes_the_ceiling() {
    use std::collections::HashMap;
    let node = TestNode::build(
        |settings, _| settings.ceiling = agentrun_launch::Charge::new(6, 6_000, 6_000, 60_000, 0),
        true,
    );
    let mut stream = opened(&node).await;
    let ceiling = agentrun_launch::Charge::new(6, 6_000, 6_000, 60_000, 0)
        .to_resource_vector()
        .unwrap();
    let mut seen: HashMap<u64, String> = HashMap::new();
    let mut reads = 0;
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..3u64)
            .map(|n| {
                let node = &node;
                scope.spawn(move || {
                    let tenant = agentrun_identity::TenantId::from_value(200 + n).unwrap();
                    for _ in 0..25 {
                        let sandbox =
                            agentrun_identity::SandboxId::standalone_create(tenant, node.tag());
                        // A full node refuses: either way the room moves only as rows do.
                        if node.engine().create(node.boot_request(sandbox)).is_ok() {
                            kill(node, sandbox);
                        }
                    }
                })
            })
            .collect();
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async {
                while !workers.iter().all(|worker| worker.is_finished()) || reads < 20 {
                    stream.state().await;
                    reads += 1;
                    let state = stream.consumer.state();
                    // The totals fit the ceiling and are the sum of what the tenants hold.
                    assert_eq!(state.check(&ceiling), None);
                    let totals = state.totals().unwrap();
                    let said = format!("{:?} {:?}", totals.committed, totals.offered);
                    let before = seen
                        .entry(totals.capacity_revision)
                        .or_insert_with(|| said.clone());
                    assert_eq!(*before, said, "revision {}", totals.capacity_revision);
                }
            });
        });
    });
    assert!(seen.len() > 1);
}

/// The host's memory decides what the node offers: a reading that changes it is a new revision,
/// one that says the same is none.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_the_host_s_memory_is_told_under_a_revision_of_its_own() {
    use agentrun_launch::MemoryReading;
    let (node, mut stream) = quiet().await;
    let (first, _) = totals(&stream);
    let tight = MemoryReading {
        total_bytes: 65_536 << 20,
        available_bytes: 2_048 << 20,
        ..MemoryReading::default()
    };
    node.engine().record_memory(&tight);
    while stream
        .consumer
        .state()
        .host()
        .is_none_or(|host| host.host_memory.is_none())
        || totals(&stream).0 == first
    {
        stream.state().await;
    }
    let (told, _) = totals(&stream);
    assert!(told > first);
    // The same again changes nothing, and nothing is told of it: the next word is the drain's.
    node.engine().record_memory(&tight);
    tokio::time::sleep(Duration::from_millis(100)).await;
    node.engine().hold_drain("maintenance").unwrap();
    stream.state().await;
    let host = stream.consumer.state().host().unwrap();
    assert!(host.draining);
}

/// The share of the busy CPUs moves all the time. It is told with a beat; alone it makes no report,
/// and it is no change of the room, whose revision a scheduler forgets its refusals by.
#[tokio::test(flavor = "multi_thread")]
async fn a_cpu_reading_moves_no_capacity_revision() {
    let reading = |busy_ppm| agentrun_node::HostCpu {
        cpus: 240,
        busy_ppm,
        threads_per_core: 2,
    };
    let (node, mut stream) = quiet().await;
    let revision = || node.engine().node_standing(false).1.revision;
    let stood = revision();
    node.engine().record_cpu(reading(350_000));
    assert_eq!(revision(), stood);
    tokio::time::sleep(Duration::from_millis(100)).await;
    // The next word is the drain's, and it says nothing of the CPUs before the beat.
    node.engine().hold_drain("maintenance").unwrap();
    stream.state().await;
    let host = *stream.consumer.state().host().unwrap();
    assert!(host.draining);
    assert_eq!(host.host_cpu, None);

    let beating = TestNode::build(|_, _| {}, true);
    let mut stream = opened(&beating).await;
    beating.engine().record_cpu(reading(350_000));
    while stream.consumer.state().host().unwrap().host_cpu.is_none() {
        stream.state().await;
    }
    let told = stream.consumer.state().host().unwrap().host_cpu.unwrap();
    // 22.4 of 64, rounded down.
    assert_eq!((told.busy_64ths, told.threads_per_core), (22, 2));
    assert!(told.is_past_limit());
}

/// A scheduler sees the stocks of a node that joined fill, and a node that keeps them full says
/// nothing of each start that takes from them.
#[tokio::test(flavor = "multi_thread")]
async fn the_depth_of_the_start_stocks_is_told_in_quarters() {
    let (node, stream) = quiet().await;
    let told = |stream: &Stream| stream.consumer.state().host().unwrap().start_stocks;
    assert_eq!(told(&stream), None, "a node that keeps no stock");

    let beating = TestNode::build(|_, _| {}, true);
    beating.host.stock_processes(0, 64);
    let mut stream = opened(&beating).await;
    let quarters = |processes| {
        Some(agentrun_scheduling::StartStocks {
            processes_4ths: Some(processes),
            slots_4ths: None,
        })
    };
    for (ready, expected) in [(0, 0), (1, 1), (17, 2), (64, 4)] {
        beating.host.stock_processes(ready, 64);
        while told(&stream) != quarters(expected) {
            stream.state().await;
        }
    }
    // A start takes one and the stock fills again: nothing that is told moves.
    beating.host.stock_processes(63, 64);
    let seen = stream.consumer.state().host().copied();
    for _ in 0..3 {
        stream.state().await;
        assert_eq!(stream.consumer.state().host().copied(), seen);
    }
    drop(node);
}
