#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The placement service, served in process to the generated client: the channel's hello,
//! inventory and state, direct creates settled to the replica that sent them, queries, cancels,
//! the refusals of each phase, wait tickets and their ready offers, and takes.

mod support;

use std::time::Duration;

use agentrun_fact_wire::common::v1::ContractVersion;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::{FactConsumer, FactEvent, FactPayload, inflate};
use agentrun_identity::{NodeId, OperationId, SchedulerInstanceId, Uuid, canon};
use agentrun_internal_api::models as internal;
use agentrun_node::LaneKind;
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_placement_wire::placement::v1::node_placement_client::NodePlacementClient;
use agentrun_scheduling::NodeKey;
use serde_json::json;
use support::{CONTROL, FakeFault, TEMPLATE, TestNode, tenant};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Code, Request, Streaming};

type Client = NodePlacementClient<
    agentrun_placement_wire::placement::v1::node_placement_server::NodePlacementServer<
        agentrun_node_api::PlacementServer<support::FakeDriver>,
    >,
>;

const V1: ContractVersion = ContractVersion { major: 1, minor: 0 };

fn client(node: &TestNode) -> Client {
    NodePlacementClient::new(node.api.placement_service())
}

fn authorized<T>(message: T) -> Request<T> {
    let mut request = Request::new(message);
    request.metadata_mut().insert(
        "authorization",
        format!("Bearer {CONTROL}").parse().unwrap(),
    );
    request
}

fn scheduler() -> String {
    SchedulerInstanceId::new_v7().to_string()
}

fn hello(node: &TestNode, scheduler: &str, epoch: u64) -> wire::Hello {
    wire::Hello {
        version: Some(V1),
        scheduler_instance_id: scheduler.to_owned(),
        node_id: "node1".to_owned(),
        instance_uid: node.instance().to_string(),
        stream_epoch: epoch,
        sections: vec![
            facts::StateSection::Totals as i32,
            facts::StateSection::Tenants as i32,
            facts::StateSection::Host as i32,
        ],
    }
}

fn frame(sequence: u64, payload: wire::scheduler_frame::Payload) -> wire::SchedulerFrame {
    wire::SchedulerFrame {
        sequence,
        payload: Some(payload),
    }
}

#[derive(Debug)]
struct Channel {
    frames: mpsc::Sender<wire::SchedulerFrame>,
    replies: Streaming<wire::NodeFrame>,
    consumer: FactConsumer,
    sequence: u64,
    last: u64,
}

impl Channel {
    async fn open(node: &TestNode, hello: wire::Hello) -> Result<Channel, tonic::Status> {
        let (frames, receiver) = mpsc::channel(64);
        frames
            .send(frame(1, wire::scheduler_frame::Payload::Hello(hello)))
            .await
            .unwrap();
        let replies = client(node)
            .placement_channel(authorized(ReceiverStream::new(receiver)))
            .await?
            .into_inner();
        Ok(Channel {
            frames,
            replies,
            consumer: FactConsumer::new(
                NodeKey::new(NodeId::parse("node1").unwrap(), node.instance()),
                false,
            ),
            sequence: 1,
            last: 0,
        })
    }

    async fn send(&mut self, payload: wire::scheduler_frame::Payload) {
        self.sequence += 1;
        self.frames
            .send(frame(self.sequence, payload))
            .await
            .unwrap();
    }

    /// The next frame; facts are applied by the consumer.
    async fn next(&mut self) -> Result<wire::node_frame::Payload, tonic::Status> {
        let frame = tokio::time::timeout(Duration::from_secs(10), self.replies.message())
            .await
            .expect("a frame within 10 s")?
            .expect("the channel runs");
        assert!(frame.sequence > self.last, "a frame's sequence rises");
        self.last = frame.sequence;
        let payload = frame.payload.unwrap();
        let fact = match &payload {
            wire::node_frame::Payload::Inventory(inventory) => {
                Some(FactPayload::inventory(inventory.clone()))
            }
            wire::node_frame::Payload::State(report) => Some(FactPayload::state(report.clone())),
            wire::node_frame::Payload::CompressedFact(compressed) => {
                Some(inflate(compressed).unwrap())
            }
            _ => None,
        };
        if let Some(fact) = fact
            && let FactEvent::Gap { why, .. } = self.consumer.apply(&fact).unwrap()
        {
            panic!("a gap: {why:?}");
        }
        Ok(payload)
    }

    /// Frames until one that is not a fact.
    async fn event(&mut self) -> wire::node_frame::Payload {
        loop {
            match self.next().await.unwrap() {
                wire::node_frame::Payload::HelloAck(_)
                | wire::node_frame::Payload::Inventory(_)
                | wire::node_frame::Payload::State(_)
                | wire::node_frame::Payload::CompressedFact(_) => {}
                other => return other,
            }
        }
    }
}

fn workload() -> Vec<u8> {
    let value = json!({
        "tenant_id": tenant().as_str(),
        "start": {"kind": "boot_configured", "template_ref": TEMPLATE},
        "budget_ms": 5_000,
        "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
        "network": {
            "egress_mode": "native",
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []}
        },
        "labels": {},
        "class": "latency_sensitive",
        "limits": {"disk": null, "egress": null},
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "archive_target": "none"
    });
    canon(&value).unwrap()
}

fn resources() -> facts::ResourceVector {
    let entry = |name: &str, quantity: u64| facts::ResourceEntry {
        name: name.to_owned(),
        quantity,
    };
    facts::ResourceVector {
        entries: vec![
            entry("disk", 1_024 << 20),
            entry("memory", 512 << 20),
            entry("sandbox", 1),
            entry("vcpu", 1_000),
        ],
    }
}

/// What the standard catalog means by each of `resources`.
fn meanings(resources: &facts::ResourceVector) -> Vec<wire::ResourceMeaning> {
    let names = resources.entries.iter().map(|entry| entry.name.as_str());
    agentrun_scheduling::standard_meanings(names)
        .unwrap()
        .iter()
        .map(agentrun_placement_wire::convert::wire_meaning)
        .collect()
}

fn try_create(node: &TestNode, operation: &OperationId, scheduler: &str) -> wire::TryCreateRequest {
    wire::TryCreateRequest {
        version: Some(V1),
        operation_id: operation.to_string(),
        node_id: "node1".to_owned(),
        instance_uid: node.instance().to_string(),
        generation: 1,
        not_after_unix_ms: 0,
        domain_id: String::new(),
        resource_request: Some(resources()),
        workload: workload(),
        meanings: meanings(&resources()),
        constraints: None,
        scheduler_instance_id: scheduler.to_owned(),
        budget_ms: 5_000,
    }
}

fn rejection(reply: &wire::CreateReply) -> (wire::RejectionCode, wire::RejectionPhase) {
    let Some(wire::create_reply::Outcome::Rejected(rejection)) = &reply.outcome else {
        panic!("a rejection, not {reply:?}");
    };
    (
        wire::RejectionCode::try_from(rejection.code).unwrap(),
        wire::RejectionPhase::try_from(rejection.phase).unwrap(),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hello_is_answered_with_its_identity_the_inventory_and_a_full_report() {
    let node = TestNode::new();
    node.create();
    let replica = scheduler();
    let asked = hello(&node, &replica, 3);
    let mut channel = Channel::open(&node, asked.clone()).await.unwrap();
    let wire::node_frame::Payload::HelloAck(ack) = channel.next().await.unwrap() else {
        panic!("the first frame is the hello's answer");
    };
    assert_eq!(ack, asked);
    channel.next().await.unwrap();
    assert!(channel.consumer.inventory().is_some());
    channel.next().await.unwrap();
    let state = channel.consumer.state();
    assert!(state.is_initialized());
    assert_eq!(state.tenant(&tenant()).unwrap().get("sandbox"), 1);
    assert!(
        state.counts().is_none(),
        "a section the replica does not read is not sent"
    );
    channel
        .send(wire::scheduler_frame::Payload::Resync(
            facts::StateResync {},
        ))
        .await;
    loop {
        if full_report(&channel.next().await.unwrap()) {
            break;
        }
    }
}

/// Whether a frame is a full state report.
fn full_report(payload: &wire::node_frame::Payload) -> bool {
    match payload {
        wire::node_frame::Payload::State(report) => report.base_seq == 0,
        wire::node_frame::Payload::CompressedFact(compressed) => {
            matches!(inflate(compressed).unwrap(), FactPayload::State(report) if report.base_seq == 0)
        }
        _ => false,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_create_is_settled_to_the_replica_that_sent_it_and_kept_for_queries() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let reply = client(&node)
        .try_create(authorized(try_create(&node, &operation, &replica)))
        .await
        .unwrap()
        .into_inner();
    let Some(wire::create_reply::Outcome::Creating(creating)) = reply.outcome else {
        panic!("a create is answered creating: {reply:?}");
    };
    assert_eq!(creating.node_operation_id, operation.to_string());
    assert_eq!(creating.served_from, wire::ServedFrom::Template as i32);
    let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
        panic!("the create settles on the channel");
    };
    assert_eq!(settled.operation_id, operation.to_string());
    let Some(wire::create_reply::Outcome::Ready(ready)) = &settled.outcome else {
        panic!("the create is ready: {settled:?}");
    };
    assert_eq!(ready.sandbox_id, creating.sandbox_id);
    let record: internal::NodeSandboxRecord =
        agentrun_internal_api::boundary::from_slice(&ready.record).unwrap();
    assert_eq!(record.state, internal::NodeSandboxLifecycle::Running);
    assert_eq!(record.resources.mem_mib, 512);
    assert!(
        matches!(
            record.application_start,
            Some(internal::ApplicationStart::Started | internal::ApplicationStart::None)
        ),
        "a boot answers what became of its application: {:?}",
        record.application_start
    );

    let query = client(&node)
        .query_operation(authorized(wire::QueryOperationRequest {
            version: Some(V1),
            operation_id: operation.to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    let same = |reply: &wire::CreateReply| {
        let Some(wire::create_reply::Outcome::Ready(known)) = &reply.outcome else {
            panic!("ready: {reply:?}");
        };
        // Its row tells it: the revision is the node's last, which holds the create.
        assert!(known.capacity_revision >= ready.capacity_revision);
        let told: internal::NodeSandboxRecord =
            agentrun_internal_api::boundary::from_slice(&known.record).unwrap();
        assert_eq!(told, record);
        assert_eq!(
            (&known.sandbox_id, known.served_from),
            (&ready.sandbox_id, ready.served_from)
        );
    };
    same(query.outcome.as_ref().unwrap());
    let again = client(&node)
        .try_create(authorized(try_create(&node, &operation, &replica)))
        .await
        .unwrap()
        .into_inner();
    same(&again);
    let unknown = client(&node)
        .query_operation(authorized(wire::QueryOperationRequest {
            version: Some(V1),
            operation_id: OperationId::from_uuid(Uuid::now_v7()).to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(unknown.outcome.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_s_durable_row_answers_a_query_after_its_record_is_gone() {
    let node = TestNode::new();
    let replica = scheduler();
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let reply = client(&node)
        .try_create(authorized(try_create(&node, &operation, &replica)))
        .await
        .unwrap()
        .into_inner();
    let Some(wire::create_reply::Outcome::Creating(creating)) = reply.outcome else {
        panic!("creating");
    };
    // No channel is attached: the scheduler asks.
    let mut answer = None;
    for _ in 0..200 {
        let query = client(&node)
            .query_operation(authorized(wire::QueryOperationRequest {
                version: Some(V1),
                operation_id: operation.to_string(),
            }))
            .await
            .unwrap()
            .into_inner();
        if let Some(wire::CreateReply {
            outcome: Some(wire::create_reply::Outcome::Ready(ready)),
            ..
        }) = query.outcome
        {
            answer = Some(ready);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(answer.unwrap().sandbox_id, creating.sandbox_id);
    let sandbox = agentrun_identity::SandboxId::parse(&creating.sandbox_id).unwrap();
    let row = node.engine().get(sandbox).unwrap();
    assert_eq!(row.entry().placement_operation_id, Some(operation));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_create_is_refused_by_phase_before_it_is_queued() {
    let node = TestNode::new();
    let replica = scheduler();
    let operation = || OperationId::from_uuid(Uuid::now_v7());
    let call = |request: wire::TryCreateRequest| {
        let mut client = client(&node);
        async move {
            client
                .try_create(authorized(request))
                .await
                .unwrap()
                .into_inner()
        }
    };

    let mut stale = try_create(&node, &operation(), &replica);
    stale.instance_uid = agentrun_identity::InstanceId::from_uuid(Uuid::now_v7()).to_string();
    assert_eq!(
        rejection(&call(stale).await),
        (
            wire::RejectionCode::NodeIncarnationMismatch,
            wire::RejectionPhase::DirectCreate
        )
    );
    let mut late = try_create(&node, &operation(), &replica);
    late.not_after_unix_ms = 1;
    assert_eq!(
        rejection(&call(late).await).0,
        wire::RejectionCode::RequestDeadlineExceeded
    );
    let mut domain = try_create(&node, &operation(), &replica);
    domain.domain_id = "other".to_owned();
    assert_eq!(
        rejection(&call(domain).await).0,
        wire::RejectionCode::SenderMismatch
    );
    let mut garbage = try_create(&node, &operation(), &replica);
    garbage.workload = b"{}".to_vec();
    assert_eq!(
        rejection(&call(garbage).await).0,
        wire::RejectionCode::InvalidRequest
    );
    let mut shape = try_create(&node, &operation(), &replica);
    shape.resource_request = Some(facts::ResourceVector {
        entries: vec![facts::ResourceEntry {
            name: "vcpu".to_owned(),
            quantity: 1_500,
        }],
    });
    assert_eq!(
        rejection(&call(shape).await).0,
        wire::RejectionCode::InvalidRequest
    );
    let mut absent = try_create(&node, &operation(), &replica);
    let mut workload: serde_json::Value = serde_json::from_slice(&absent.workload).unwrap();
    workload["start"]["template_ref"] = json!("t0a1b2c3/absent:1");
    absent.workload = canon(&workload).unwrap();
    // A template the node does not hold is refused after admission's queue, by the engine.
    let accepted = call(absent.clone()).await;
    assert!(matches!(
        accepted.outcome,
        Some(wire::create_reply::Outcome::Creating(_))
    ));
    let mut settled = None;
    for _ in 0..200 {
        let query = client(&node)
            .query_operation(authorized(wire::QueryOperationRequest {
                version: Some(V1),
                operation_id: absent.operation_id.clone(),
            }))
            .await
            .unwrap()
            .into_inner();
        if let Some(reply) = query.outcome
            && !matches!(
                reply.outcome,
                Some(wire::create_reply::Outcome::Creating(_))
            )
        {
            settled = Some(reply);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let settled = settled.expect("the refusal is kept");
    assert_eq!(rejection(&settled).0, wire::RejectionCode::NodeInfeasible);

    node.engine().hold_drain("operator").unwrap();
    assert_eq!(
        rejection(&call(try_create(&node, &operation(), &replica)).await).0,
        wire::RejectionCode::NodeDraining
    );
    let mut other_major = try_create(&node, &operation(), &replica);
    other_major.version = Some(ContractVersion { major: 2, minor: 0 });
    let status = client(&node)
        .try_create(authorized(other_major))
        .await
        .unwrap_err();
    assert_eq!(status.code(), Code::FailedPrecondition);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_past_the_held_creates_is_busy_and_a_silent_guest_spends_the_budget() {
    let node = TestNode::build(
        |_, api| {
            api.placement.workers = 1;
            api.placement.worker_queue_capacity = 0;
        },
        true,
    );
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    node.host.inject(FakeFault::GuestSilent);
    let first = OperationId::from_uuid(Uuid::now_v7());
    let mut request = try_create(&node, &first, &replica);
    request.budget_ms = 400;
    let reply = client(&node)
        .try_create(authorized(request))
        .await
        .unwrap()
        .into_inner();
    assert!(matches!(
        reply.outcome,
        Some(wire::create_reply::Outcome::Creating(_))
    ));
    let second = OperationId::from_uuid(Uuid::now_v7());
    let busy = client(&node)
        .try_create(authorized(try_create(&node, &second, &replica)))
        .await
        .unwrap()
        .into_inner();
    let Some(wire::create_reply::Outcome::Rejected(rejected)) = &busy.outcome else {
        panic!("busy: {busy:?}");
    };
    assert_eq!(rejected.code, wire::RejectionCode::NodeBusy as i32);
    assert_eq!(rejected.retry_after_ms, 1_000);
    let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
        panic!("the silent guest's create settles");
    };
    let Some(wire::create_reply::Outcome::Failed(failed)) = settled.outcome else {
        panic!("a failure: {settled:?}");
    };
    // The guest never answered within the create's budget: a host fault with a known outcome,
    // which the scheduler retries elsewhere.
    assert_eq!(
        failed.class,
        wire::FailureClass::HostFault as i32,
        "{failed:?}"
    );
    assert_eq!(
        failed.code,
        wire::NodeErrorCode::BudgetExhausted as i32,
        "{failed:?}"
    );
    // Its place came back.
    let third = OperationId::from_uuid(Uuid::now_v7());
    let reply = client(&node)
        .try_create(authorized(try_create(&node, &third, &replica)))
        .await
        .unwrap()
        .into_inner();
    assert!(matches!(
        reply.outcome,
        Some(wire::create_reply::Outcome::Creating(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_before_the_create_ends_it_and_the_create_is_refused_cancelled() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let cancel = client(&node)
        .cancel_create(authorized(wire::CancelCreateRequest {
            version: Some(V1),
            operation_id: operation.to_string(),
            node_id: "node1".to_owned(),
            instance_uid: node.instance().to_string(),
            tenant_id: tenant().to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(cancel.outcome, wire::CancelOutcome::Ended as i32);
    client(&node)
        .try_create(authorized(try_create(&node, &operation, &replica)))
        .await
        .unwrap();
    let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
        panic!("settled");
    };
    assert_eq!(rejection(&settled).0, wire::RejectionCode::CreateCancelled);

    let ready = OperationId::from_uuid(Uuid::now_v7());
    client(&node)
        .try_create(authorized(try_create(&node, &ready, &replica)))
        .await
        .unwrap();
    channel.event().await;
    let too_late = client(&node)
        .cancel_create(authorized(wire::CancelCreateRequest {
            version: Some(V1),
            operation_id: ready.to_string(),
            node_id: "node1".to_owned(),
            instance_uid: node.instance().to_string(),
            tenant_id: tenant().to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(too_late.outcome, wire::CancelOutcome::Ready as i32);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_is_offered_and_its_create_redeems_the_offer() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let ticket = |scheduler: &str, operation: OperationId| wire::WaitTicket {
        ticket_id: Uuid::now_v7().to_string(),
        operation_id: operation.to_string(),
        node_id: "node1".to_owned(),
        instance_uid: node.instance().to_string(),
        scheduler_instance_id: scheduler.to_owned(),
        resource_request: Some(resources()),
        meanings: meanings(&resources()),
        generation: 1,
        tenant_id: tenant().to_string(),
        ..wire::WaitTicket::default()
    };
    // A ticket of another sender is refused.
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(ticket(
            &scheduler(),
            OperationId::from_uuid(Uuid::now_v7()),
        )))
        .await;
    let wire::node_frame::Payload::TicketRejected(rejected) = channel.event().await else {
        panic!("a ticket of another sender is refused");
    };
    assert_eq!(rejected.code, wire::RejectionCode::SenderMismatch as i32);
    assert_eq!(rejected.phase, wire::RejectionPhase::TicketAdmission as i32);

    // A ticket is acknowledged, then promoted to a ready offer.
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(ticket(
            &replica, operation,
        )))
        .await;
    let wire::node_frame::Payload::TicketAck(ack) = channel.event().await else {
        panic!("a ticket is acknowledged");
    };
    assert_eq!(ack.operation_id, operation.to_string());
    let wire::node_frame::Payload::ReadyOffer(offer) = channel.event().await else {
        panic!("a ticket that fits is offered");
    };
    assert_eq!(offer.operation_id, operation.to_string());
    assert_eq!(offer.resource_digest.len(), 32);
    assert!(offer.remaining_ttl_ms >= 1_800 && offer.remaining_ttl_ms <= 2_200);

    // An offer the node never made is refused.
    let bogus = client(&node)
        .create_with_offer(authorized(wire::CreateWithOfferRequest {
            version: Some(V1),
            offer: Some(wire::ReadyOffer {
                offer_id: Uuid::now_v7().to_string(),
                ..offer.clone()
            }),
            resource_request: Some(resources()),
            meanings: meanings(&resources()),
            workload: workload(),
            scheduler_instance_id: replica.clone(),
            budget_ms: 5_000,
            ..wire::CreateWithOfferRequest::default()
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        rejection(&bogus),
        (
            wire::RejectionCode::OfferInvalidOrExpired,
            wire::RejectionPhase::CreateWithOffer
        )
    );

    // The create that redeems the live offer is accepted and settled ready.
    let accepted = client(&node)
        .create_with_offer(authorized(wire::CreateWithOfferRequest {
            version: Some(V1),
            offer: Some(offer.clone()),
            resource_request: Some(resources()),
            meanings: meanings(&resources()),
            workload: workload(),
            scheduler_instance_id: replica.clone(),
            budget_ms: 5_000,
            ..wire::CreateWithOfferRequest::default()
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(
        matches!(
            accepted.outcome,
            Some(wire::create_reply::Outcome::Creating(_))
        ),
        "{accepted:?}"
    );
    let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
        panic!("the create is settled to its replica");
    };
    assert!(
        matches!(settled.outcome, Some(wire::create_reply::Outcome::Ready(_))),
        "{settled:?}"
    );
    assert_eq!(node.api.placement_actor().held(), (0, 0));
    let view = node.api.engine().ledger_view();
    assert!(view.offered.is_zero(), "the offer's room became the charge");

    // A take of a key no stock serves answers no_warm and costs nothing.
    let take_operation = OperationId::from_uuid(Uuid::now_v7());
    let take = json!({
        "request_id": Uuid::now_v7().to_string(),
        "expected_instance": {"node_id": "node1", "instance_uid": node.instance().to_string()},
        "operation_id": take_operation.to_string(),
        "tenant_id": tenant().as_str(),
        "key": "boot:none",
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1_024},
        "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
        "network": {
            "egress_mode": "native",
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []}
        },
        "labels": {}
    });
    let take = client(&node)
        .take_warm(authorized(wire::TakeWarmRequest {
            version: Some(V1),
            operation_id: take_operation.to_string(),
            node_id: "node1".to_owned(),
            instance_uid: node.instance().to_string(),
            take: canon(&take).unwrap(),
            sandbox_id: String::new(),
            budget_ms: 0,
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        take.outcome,
        Some(wire::create_reply::Outcome::NoWarm(wire::TakeNoWarm {
            stock_held: false
        })),
        "{take:?}"
    );
}

/// A networked create's ticket reserves the room its create will be charged, network slot
/// included, so the create that redeems the ticket's offer is not refused as invalid.
#[tokio::test(flavor = "multi_thread")]
async fn a_networked_create_redeems_the_offer_its_ticket_held_and_is_not_refused_as_invalid() {
    a_networked_create_redeems_its_offer(true).await;
}

/// A node with no native network gives the create's row no network: its offer holds no network
/// slot either, whatever the ticket asks.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_with_no_native_network_offers_a_networked_ticket_no_network_slot() {
    a_networked_create_redeems_its_offer(false).await;
}

async fn a_networked_create_redeems_its_offer(native_network: bool) {
    let node = TestNode::build(
        |settings, api| {
            settings.ceiling =
                agentrun_launch::Charge::new(64, 1_000_000, 10_000_000, 100_000_000, 8);
            settings.max_network_slots = 8;
            api.native_network = native_network;
        },
        true,
    );
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let operation = OperationId::from_uuid(Uuid::now_v7());
    // A networked create asks for a network slot, which its row will hold.
    let mut networked = resources();
    networked.entries.insert(
        2,
        facts::ResourceEntry {
            name: "native_network_slots".to_owned(),
            quantity: 1,
        },
    );
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(
            wire::WaitTicket {
                ticket_id: Uuid::now_v7().to_string(),
                operation_id: operation.to_string(),
                node_id: "node1".to_owned(),
                instance_uid: node.instance().to_string(),
                scheduler_instance_id: replica.clone(),
                resource_request: Some(networked.clone()),
                meanings: meanings(&networked),
                generation: 1,
                tenant_id: tenant().to_string(),
                ..wire::WaitTicket::default()
            },
        ))
        .await;
    let wire::node_frame::Payload::TicketAck(_) = channel.event().await else {
        panic!("a ticket is acknowledged");
    };
    let wire::node_frame::Payload::ReadyOffer(offer) = channel.event().await else {
        panic!("a ticket that fits is offered");
    };
    let accepted = client(&node)
        .create_with_offer(authorized(wire::CreateWithOfferRequest {
            version: Some(V1),
            offer: Some(offer),
            meanings: meanings(&networked),
            resource_request: Some(networked),
            workload: workload(),
            scheduler_instance_id: replica.clone(),
            budget_ms: 5_000,
            ..wire::CreateWithOfferRequest::default()
        }))
        .await
        .unwrap()
        .into_inner();
    assert!(
        matches!(
            accepted.outcome,
            Some(wire::create_reply::Outcome::Creating(_))
        ),
        "{accepted:?}"
    );
    let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
        panic!("the create is settled to its replica");
    };
    // The offer's room is the create's charge, network slot included: the redemption takes it.
    assert!(
        matches!(settled.outcome, Some(wire::create_reply::Outcome::Ready(_))),
        "{settled:?}"
    );
    let view = node.api.engine().ledger_view();
    assert!(view.offered.is_zero(), "the offer's room became the charge");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_ticket_ends_and_its_offer_s_room_goes_back() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let ticket_id = Uuid::now_v7().to_string();
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(
            wire::WaitTicket {
                ticket_id: ticket_id.clone(),
                operation_id: operation.to_string(),
                node_id: "node1".to_owned(),
                instance_uid: node.instance().to_string(),
                scheduler_instance_id: replica.clone(),
                resource_request: Some(resources()),
                meanings: meanings(&resources()),
                generation: 1,
                tenant_id: tenant().to_string(),
                ..wire::WaitTicket::default()
            },
        ))
        .await;
    let wire::node_frame::Payload::TicketAck(_) = channel.event().await else {
        panic!("a ticket is acknowledged");
    };
    let wire::node_frame::Payload::ReadyOffer(_) = channel.event().await else {
        panic!("a ticket that fits is offered");
    };
    assert!(!node.api.engine().ledger_view().offered.is_zero());
    channel
        .send(wire::scheduler_frame::Payload::CancelTicket(
            wire::CancelTicket {
                operation_id: operation.to_string(),
                ticket_id,
            },
        ))
        .await;
    let wire::node_frame::Payload::TicketTerminated(ended) = channel.event().await else {
        panic!("a cancelled ticket ends");
    };
    assert_eq!(ended.reason, wire::TicketTerminalReason::Cancelled as i32);
    assert!(node.api.engine().ledger_view().offered.is_zero());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_hello_is_refused_and_a_second_hello_or_a_stale_sequence_ends_the_channel() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut other = hello(&node, &replica, 1);
    other.instance_uid = agentrun_identity::InstanceId::from_uuid(Uuid::now_v7()).to_string();
    assert_eq!(
        Channel::open(&node, other).await.unwrap_err().code(),
        Code::FailedPrecondition
    );
    let zero = hello(&node, &replica, 0);
    assert_eq!(
        Channel::open(&node, zero).await.unwrap_err().code(),
        Code::InvalidArgument
    );
    let mut no_section = hello(&node, &replica, 1);
    no_section.sections.clear();
    assert_eq!(
        Channel::open(&node, no_section).await.unwrap_err().code(),
        Code::InvalidArgument
    );
    let mut major = hello(&node, &replica, 1);
    major.version = Some(ContractVersion { major: 2, minor: 0 });
    assert_eq!(
        Channel::open(&node, major).await.unwrap_err().code(),
        Code::FailedPrecondition
    );

    let mut channel = Channel::open(&node, hello(&node, &replica, 2))
        .await
        .unwrap();
    let older = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap_err();
    assert_eq!(
        older.code(),
        Code::FailedPrecondition,
        "an older epoch is refused"
    );
    channel
        .send(wire::scheduler_frame::Payload::Hello(hello(
            &node, &replica, 2,
        )))
        .await;
    let ended = loop {
        match tokio::time::timeout(Duration::from_secs(5), channel.replies.message())
            .await
            .unwrap()
        {
            Ok(Some(_)) => {}
            Ok(None) => break true,
            Err(_) => break true,
        }
    };
    assert!(ended, "a second hello ends the channel");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_epoch_replaces_the_channel_and_settles_go_to_it() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut old = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    old.next().await.unwrap();
    let mut new = Channel::open(&node, hello(&node, &replica, 2))
        .await
        .unwrap();
    let ended = loop {
        match tokio::time::timeout(Duration::from_secs(5), old.replies.message())
            .await
            .unwrap()
        {
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break true,
        }
    };
    assert!(ended, "the older channel ends");
    let operation = OperationId::from_uuid(Uuid::now_v7());
    client(&node)
        .try_create(authorized(try_create(&node, &operation, &replica)))
        .await
        .unwrap();
    let wire::node_frame::Payload::CreateSettled(settled) = new.event().await else {
        panic!("settled on the newer channel");
    };
    assert_eq!(settled.operation_id, operation.to_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_control_token_admits_the_service() {
    let node = TestNode::new();
    let status = client(&node)
        .query_operation(Request::new(wire::QueryOperationRequest {
            version: Some(V1),
            operation_id: OperationId::from_uuid(Uuid::now_v7()).to_string(),
        }))
        .await
        .unwrap_err();
    assert_eq!(status.code(), Code::Unauthenticated);
}

fn vector(cpus: u64, memory_mib: u64) -> facts::ResourceVector {
    let mut resources = resources();
    for entry in &mut resources.entries {
        match entry.name.as_str() {
            "vcpu" => entry.quantity = cpus * 1_000,
            "memory" => entry.quantity = memory_mib << 20,
            _ => {}
        }
    }
    resources
}

fn operation() -> OperationId {
    OperationId::from_uuid(Uuid::now_v7())
}

async fn create(node: &TestNode, request: wire::TryCreateRequest) -> wire::CreateReply {
    client(node)
        .try_create(authorized(request))
        .await
        .unwrap()
        .into_inner()
}

async fn query(node: &TestNode, operation: &OperationId) -> Option<wire::CreateReply> {
    client(node)
        .query_operation(authorized(wire::QueryOperationRequest {
            version: Some(V1),
            operation_id: operation.to_string(),
        }))
        .await
        .unwrap()
        .into_inner()
        .outcome
}

fn accepted(reply: &wire::CreateReply) -> wire::CreateAccepted {
    match &reply.outcome {
        Some(wire::create_reply::Outcome::Creating(accepted)) => accepted.clone(),
        other => panic!("creating, not {other:?}"),
    }
}

/// A node of ten CPUs.
fn small(tune: impl FnOnce(&mut agentrun_node_api::NodeApiSettings)) -> TestNode {
    TestNode::build(
        |settings, api| {
            settings.ceiling = agentrun_launch::Charge::new(64, 10_000, 1_000_000, 10_000_000, 0);
            tune(api);
        },
        true,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_with_no_room_is_refused_in_the_reply_and_an_accepted_one_holds_its_room() {
    let node = small(|_| {});
    let replica = scheduler();
    let mut seven = try_create(&node, &operation(), &replica);
    seven.resource_request = Some(vector(7, 512));
    accepted(&create(&node, seven).await);
    let mut five = try_create(&node, &operation(), &replica);
    five.resource_request = Some(vector(5, 512));
    assert_eq!(
        rejection(&create(&node, five.clone()).await),
        (
            wire::RejectionCode::CapacityUnavailable,
            wire::RejectionPhase::DirectCreate
        )
    );
    // No record is kept of it: it is judged again.
    assert!(
        query(&node, &OperationId::parse(&five.operation_id).unwrap())
            .await
            .is_none()
    );
    let mut eleven = try_create(&node, &operation(), &replica);
    eleven.resource_request = Some(vector(11, 512));
    assert_eq!(
        rejection(&create(&node, eleven).await).0,
        wire::RejectionCode::StaticInfeasible
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_node_is_not_refuses_a_create_and_a_ticket_with_its_subject() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let constraints = wire::PlacementConstraints {
        cpu_template: "another".to_owned(),
        ..wire::PlacementConstraints::default()
    };
    let subject = |rejection: &wire::Rejection| {
        assert_eq!(rejection.code, wire::RejectionCode::NodeInfeasible as i32);
        rejection.subject.clone().unwrap().kind.unwrap()
    };
    let named = wire::rejection_subject::Kind::CpuTemplate("another".to_owned());
    let mut request = try_create(&node, &operation(), &replica);
    request.constraints = Some(constraints.clone());
    let reply = create(&node, request).await;
    let Some(wire::create_reply::Outcome::Rejected(refused)) = &reply.outcome else {
        panic!("a refusal: {reply:?}");
    };
    assert_eq!(subject(refused), named);
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(
            wire::WaitTicket {
                constraints: Some(constraints),
                ..ticket(&node, &replica, &operation())
            },
        ))
        .await;
    let wire::node_frame::Payload::TicketRejected(refused) = channel.event().await else {
        panic!("a ticket the node cannot hold is refused");
    };
    assert_eq!(subject(&refused), named);
    assert_eq!(refused.phase, wire::RejectionPhase::TicketAdmission as i32);
    assert!(!node.host.calls().contains(&"create"), "no start was tried");
    assert_eq!(node.api.placement_actor().held(), (0, 0));

    // A replica that reads a resource differently.
    let mut foreign = try_create(&node, &operation(), &replica);
    for meaning in &mut foreign.meanings {
        if meaning.name == "vcpu" {
            meaning.descriptor_digest = vec![7; 32];
        }
    }
    // One that says nothing of a resource it asks for, and one that means a resource it does not
    // ask for.
    let mut silent = try_create(&node, &operation(), &replica);
    silent.meanings.retain(|meaning| meaning.name != "memory");
    let mut wider = try_create(&node, &operation(), &replica);
    wider.meanings = meanings(&facts::ResourceVector {
        entries: resources()
            .entries
            .into_iter()
            .chain([facts::ResourceEntry {
                name: "native_network_slots".to_owned(),
                quantity: 1,
            }])
            .collect(),
    });
    for (request, resource) in [
        (foreign, "vcpu"),
        (silent, "memory"),
        (wider, "native_network_slots"),
    ] {
        let reply = create(&node, request).await;
        assert_eq!(
            rejection(&reply).0,
            wire::RejectionCode::CatalogIncompatible
        );
        assert!(format!("{reply:?}").contains(resource), "{reply:?}");
    }
    assert!(node.engine().ledger_view().used().unwrap().is_zero());
}

/// A ticket is judged as a create is, whole, before it holds a place in the queue: each that no
/// create with its offer could keep is refused with its code.
#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_that_contradicts_the_node_is_refused_and_holds_nothing() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let good = || ticket(&node, &replica, &operation());
    let unread = wire::PlacementConstraints {
        origin: "elsewhere".to_owned(),
        ..wire::PlacementConstraints::default()
    };
    let mut unit = good();
    for meaning in &mut unit.meanings {
        if meaning.name == "memory" {
            meaning.descriptor_digest = vec![7; 32];
        }
    }
    use wire::RejectionCode as Code;
    let cases = [
        (
            "no generation",
            wire::WaitTicket {
                generation: 0,
                ..good()
            },
            Code::InvalidRequest,
        ),
        (
            "another domain",
            wire::WaitTicket {
                domain_id: "elsewhere".to_owned(),
                ..good()
            },
            Code::SenderMismatch,
        ),
        (
            "an origin the node does not read",
            wire::WaitTicket {
                constraints: Some(unread),
                ..good()
            },
            Code::NodeInfeasible,
        ),
        ("another unit of memory", unit, Code::CatalogIncompatible),
        (
            "no resources",
            wire::WaitTicket {
                resource_request: None,
                ..good()
            },
            Code::InvalidRequest,
        ),
    ];
    for (what, ticket, code) in cases {
        let id = ticket.ticket_id.clone();
        channel
            .send(wire::scheduler_frame::Payload::EnqueueTicket(ticket))
            .await;
        let wire::node_frame::Payload::TicketRejected(refused) = channel.event().await else {
            panic!("{what} is refused");
        };
        assert_eq!(refused.code(), code, "{what}: {}", refused.detail);
        assert_eq!(refused.ticket_id, id);
        assert_eq!(node.api.placement_actor().held(), (0, 0), "{what}");
    }
    // The same ticket without a fault waits and is offered.
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(good()))
        .await;
    let next = channel.event().await;
    assert!(matches!(next, wire::node_frame::Payload::TicketAck(_)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_later_delivery_must_ask_the_same_and_a_ready_record_ends_with_its_sandbox() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let first = operation();
    let mut request = try_create(&node, &first, &replica);
    request.generation = 2;
    accepted(&create(&node, request.clone()).await);
    channel.event().await;
    let mut pinned = request.clone();
    pinned.constraints = Some(wire::PlacementConstraints {
        pinned_node_id: "node1".to_owned(),
        ..wire::PlacementConstraints::default()
    });
    pinned.generation = 3;
    assert_eq!(
        rejection(&create(&node, pinned).await).0,
        wire::RejectionCode::DuplicateConflict
    );
    let mut older = request.clone();
    older.generation = 1;
    assert_eq!(
        rejection(&create(&node, older).await).0,
        wire::RejectionCode::StaleGeneration
    );
    let reply = create(&node, request.clone()).await;
    let Some(wire::create_reply::Outcome::Ready(ready)) = reply.outcome else {
        panic!("a later delivery is told how it ended: {reply:?}");
    };
    assert_eq!(
        node.host
            .calls()
            .iter()
            .filter(|call| **call == "create")
            .count(),
        1
    );
    let sandbox = agentrun_identity::SandboxId::parse(&ready.sandbox_id).unwrap();
    let kill = OperationId::from_uuid(Uuid::now_v7());
    node.engine()
        .kill(
            sandbox,
            agentrun_node::Mutation {
                operation_id: kill,
                digest: agentrun_identity::SemanticDigest::of_bytes(kill.to_string().as_bytes()),
                run: None,
            },
        )
        .unwrap();
    for reply in [
        create(&node, request).await,
        query(&node, &first).await.unwrap(),
    ] {
        assert!(
            !matches!(
                reply.outcome,
                Some(
                    wire::create_reply::Outcome::Ready(_)
                        | wire::create_reply::Outcome::Creating(_)
                )
            ),
            "its sandbox ended: {reply:?}"
        );
    }
}

/// The first report at or past the revision a create was accepted at holds the create, and no
/// earlier one says it does.
#[tokio::test(flavor = "multi_thread")]
async fn the_revision_an_accepted_create_names_is_the_first_whose_reports_hold_it() {
    let node = TestNode::build(|_, api| api.beat_interval = Duration::from_secs(60), true);
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    while !channel.consumer.state().is_initialized() {
        channel.next().await.unwrap();
    }
    for held in 1..=5u64 {
        let reply = create(&node, try_create(&node, &operation(), &replica)).await;
        let named = accepted(&reply).capacity_revision;
        let mut settled = false;
        loop {
            let totals = channel.consumer.state().totals().unwrap();
            let shown = totals.committed.get("sandbox");
            if totals.capacity_revision >= named {
                assert_eq!(shown, held);
                break;
            }
            assert!(shown < held, "shown at {}", totals.capacity_revision);
            settled |= matches!(
                channel.next().await.unwrap(),
                wire::node_frame::Payload::CreateSettled(_)
            );
        }
        if !settled {
            channel.event().await;
        }
    }
}

fn ticket(node: &TestNode, scheduler: &str, operation: &OperationId) -> wire::WaitTicket {
    wire::WaitTicket {
        ticket_id: Uuid::now_v7().to_string(),
        operation_id: operation.to_string(),
        node_id: "node1".to_owned(),
        instance_uid: node.instance().to_string(),
        scheduler_instance_id: scheduler.to_owned(),
        resource_request: Some(resources()),
        meanings: meanings(&resources()),
        generation: 1,
        tenant_id: tenant().to_string(),
        ..wire::WaitTicket::default()
    }
}

/// The offer of a new ticket of `replica`.
async fn offered(
    node: &TestNode,
    channel: &mut Channel,
    replica: &str,
    operation: &OperationId,
) -> wire::ReadyOffer {
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(ticket(
            node, replica, operation,
        )))
        .await;
    loop {
        if let wire::node_frame::Payload::ReadyOffer(offer) = channel.event().await {
            return offer;
        }
    }
}

fn redeeming(offer: &wire::ReadyOffer, replica: &str) -> wire::CreateWithOfferRequest {
    wire::CreateWithOfferRequest {
        version: Some(V1),
        offer: Some(offer.clone()),
        resource_request: Some(resources()),
        meanings: meanings(&resources()),
        workload: workload(),
        scheduler_instance_id: replica.to_owned(),
        budget_ms: 5_000,
        ..wire::CreateWithOfferRequest::default()
    }
}

/// The cell's side of a node's policy reads: every read waits to be let go, then ends as told.
#[derive(Debug)]
struct Source {
    end: tokio::sync::watch::Sender<Option<Result<(), agentrun_node_api::PolicyMiss>>>,
    reads: std::sync::atomic::AtomicUsize,
}

impl Source {
    fn blocked() -> std::sync::Arc<Source> {
        std::sync::Arc::new(Source {
            end: tokio::sync::watch::channel(None).0,
            reads: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    fn read(&self) -> agentrun_node_api::PolicyRead<'_> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async {
            let mut end = self.end.subscribe();
            let ended = end.wait_for(Option::is_some).await.unwrap();
            ended.clone().unwrap()
        })
    }
}

impl agentrun_node_api::PolicySync for Source {
    fn sync<'a>(
        &'a self,
        _place: &'a agentrun_node::policies::SyncPlace,
        _tenant: agentrun_identity::TenantId,
        _required: Vec<internal::NetworkPolicyReference>,
        _deadline: tokio::time::Instant,
    ) -> agentrun_node_api::PolicyRead<'a> {
        self.read()
    }

    fn content<'a>(
        &'a self,
        _tenant: agentrun_identity::TenantId,
        _digest: &'a str,
        _deadline: tokio::time::Instant,
    ) -> agentrun_node_api::PolicyRead<'a> {
        self.read()
    }
}

/// A node of one placement worker that reads policies of `source`.
fn node_of(source: &std::sync::Arc<Source>) -> TestNode {
    let source = std::sync::Arc::clone(source);
    TestNode::build(
        |engine, api| {
            engine.max_network_slots = 64;
            engine.ceiling = agentrun_launch::Charge::new(64, 64_000, 1_000_000, 10_000_000, 64);
            api.native_network = true;
            api.policies = Some(agentrun_node::policies::PolicyCatalog::in_memory());
            api.policy_sync = Some(source);
            api.placement.workers = 1;
            api.placement.worker_queue_capacity = 63;
        },
        true,
    )
}

/// `workload` under an inline policy the node does not hold.
fn unread(workload: &[u8]) -> Vec<u8> {
    let mut workload: serde_json::Value = serde_json::from_slice(workload).unwrap();
    workload["network"]["policy"]["inline_digest"] = json!(format!("sha256:{}", "ab".repeat(32)));
    canon(&workload).unwrap()
}

async fn settled(channel: &mut Channel) -> wire::CreateReply {
    match channel.event().await {
        wire::node_frame::Payload::CreateSettled(settled) => settled,
        other => panic!("settled, not {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_whose_policies_the_node_must_read_is_answered_at_once_and_holds_no_worker() {
    let source = Source::blocked();
    let node = node_of(&source);
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    // A create with an offer, and a direct one: each is under way before anything was read.
    let redeemed = operation();
    let offer = offered(&node, &mut channel, &replica, &redeemed).await;
    let mut with_offer = redeeming(&offer, &replica);
    with_offer.workload = unread(&with_offer.workload);
    let reply = client(&node)
        .create_with_offer(authorized(with_offer))
        .await
        .unwrap()
        .into_inner();
    accepted(&reply);
    let direct = operation();
    let mut request = try_create(&node, &direct, &replica);
    request.workload = unread(&request.workload);
    accepted(&create(&node, request).await);
    assert_eq!(node.api.placement_actor().held(), (0, 0));

    // The one worker serves a start that lacks nothing meanwhile.
    let held = operation();
    accepted(&create(&node, try_create(&node, &held, &replica)).await);
    let first = settled(&mut channel).await;
    assert_eq!(first.operation_id, held.to_string());
    assert!(matches!(
        first.outcome,
        Some(wire::create_reply::Outcome::Ready(_))
    ));

    // A source that does not answer is a fault of the tenant's policies, not of the node's.
    let fault = agentrun_node_api::PolicyMiss::Unanswered("the cell is away".to_owned());
    source.end.send_replace(Some(Err(fault)));
    for _ in 0..2 {
        let end = settled(&mut channel).await;
        assert!(
            [redeemed, direct]
                .map(|o| o.to_string())
                .contains(&end.operation_id)
        );
        let Some(wire::create_reply::Outcome::Rejected(refused)) = &end.outcome else {
            panic!("refused, not {end:?}");
        };
        assert_eq!(refused.code, wire::RejectionCode::NodeFault as i32);
        assert_eq!(
            refused
                .subject
                .as_ref()
                .and_then(|subject| subject.kind.clone()),
            Some(wire::rejection_subject::Kind::NetworkPolicy(
                tenant().to_string()
            ))
        );
    }
    let view = node.engine().ledger_view();
    assert_eq!((view.accepts, view.committed.sandboxes()), (0, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_that_waits_for_its_policies_ends_with_its_budget_or_its_cancel() {
    let source = Source::blocked();
    let node = node_of(&source);
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let mut request = try_create(&node, &operation(), &replica);
    request.workload = unread(&request.workload);
    request.budget_ms = 200;
    accepted(&create(&node, request).await);
    let end = settled(&mut channel).await;
    assert_eq!(rejection(&end).0, wire::RejectionCode::NodeFault, "{end:?}");

    let cancelled = operation();
    let mut request = try_create(&node, &cancelled, &replica);
    request.workload = unread(&request.workload);
    accepted(&create(&node, request).await);
    let cancel = wire::CancelCreateRequest {
        version: Some(V1),
        operation_id: cancelled.to_string(),
        node_id: "node1".to_owned(),
        instance_uid: node.instance().to_string(),
        tenant_id: tenant().to_string(),
    };
    let answer = client(&node).cancel_create(authorized(cancel)).await;
    let outcome = answer.unwrap().into_inner().outcome;
    assert_eq!(outcome, wire::CancelOutcome::Ended as i32);
    let end = settled(&mut channel).await;
    assert_eq!(rejection(&end).0, wire::RejectionCode::CreateCancelled);
    // A policy no cell keeps is refused: another node may not have it either, and none is sick.
    let absent = agentrun_node_api::PolicyMiss::Absent("the cell keeps none".to_owned());
    source.end.send_replace(Some(Err(absent)));
    let mut request = try_create(&node, &operation(), &replica);
    request.workload = unread(&request.workload);
    accepted(&create(&node, request).await);
    let end = settled(&mut channel).await;
    let Some(wire::create_reply::Outcome::Failed(failed)) = &end.outcome else {
        panic!("failed, not {end:?}");
    };
    assert_eq!(failed.class, wire::FailureClass::Refused as i32);
    let view = node.engine().ledger_view();
    assert_eq!((view.accepts, view.committed.sandboxes()), (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_whose_caller_left_after_it_was_accepted_runs_to_its_end() {
    let node = TestNode::new();
    let replica = scheduler();
    let first = operation();
    accepted(&create(&node, try_create(&node, &first, &replica)).await);
    // No channel ever opens and nobody waits: the create ends, and its room is its row's.
    let mut told = None;
    for _ in 0..500 {
        told = query(&node, &first).await;
        if matches!(
            told,
            Some(wire::CreateReply {
                outcome: Some(wire::create_reply::Outcome::Ready(_)),
                ..
            })
        ) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        matches!(
            told,
            Some(wire::CreateReply {
                outcome: Some(wire::create_reply::Outcome::Ready(_)),
                ..
            })
        ),
        "{told:?}"
    );
    let view = node.engine().ledger_view();
    assert_eq!(view.accepts, 0);
    assert!(view.accepted.is_zero());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_of_an_operation_the_node_holds_is_answered_with_it() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let held = operation();
    accepted(&create(&node, try_create(&node, &held, &replica)).await);
    channel.event().await;
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(ticket(
            &node, &replica, &held,
        )))
        .await;
    let wire::node_frame::Payload::TicketCommitted(reply) = channel.event().await else {
        panic!("a committed operation takes no ticket");
    };
    assert!(matches!(
        reply.outcome,
        Some(wire::create_reply::Outcome::Ready(_))
    ));
    assert_eq!(node.api.placement_actor().held(), (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_of_another_incarnation_s_create_is_answered_ended() {
    let node = TestNode::new();
    let cancel = |node_id: &str, instance: String| wire::CancelCreateRequest {
        version: Some(V1),
        operation_id: operation().to_string(),
        node_id: node_id.to_owned(),
        instance_uid: instance,
        tenant_id: tenant().to_string(),
    };
    let other = agentrun_identity::InstanceId::from_uuid(Uuid::now_v7()).to_string();
    let reply = client(&node)
        .cancel_create(authorized(cancel("node1", other)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(reply.outcome, wire::CancelOutcome::Ended as i32);
    let status = client(&node)
        .cancel_create(authorized(cancel("node2", node.instance().to_string())))
        .await
        .unwrap_err();
    assert_eq!(status.code(), Code::InvalidArgument);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replica_s_frames_go_to_its_own_channel() {
    let node = TestNode::new();
    let (one, two) = (scheduler(), scheduler());
    let mut first = Channel::open(&node, hello(&node, &one, 1)).await.unwrap();
    let mut second = Channel::open(&node, hello(&node, &two, 1)).await.unwrap();
    let mine = operation();
    accepted(&create(&node, try_create(&node, &mine, &one)).await);
    let theirs = operation();
    accepted(&create(&node, try_create(&node, &theirs, &two)).await);
    for (channel, operation) in [(&mut first, &mine), (&mut second, &theirs)] {
        let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
            panic!("settled");
        };
        assert_eq!(settled.operation_id, operation.to_string());
    }
}

/// The budget of a create runs while it waits for a worker.
#[tokio::test(flavor = "multi_thread")]
async fn a_create_that_waited_its_budget_for_a_worker_starts_nothing() {
    let node = TestNode::build(|_, api| api.placement.workers = 1, true);
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    node.host.inject(FakeFault::GuestSilent);
    let slow = operation();
    let mut request = try_create(&node, &slow, &replica);
    request.budget_ms = 400;
    accepted(&create(&node, request).await);
    // An accepted create takes its worker after its answer.
    while !node.host.calls().contains(&"create") {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    let late = operation();
    let mut request = try_create(&node, &late, &replica);
    request.budget_ms = 50;
    accepted(&create(&node, request).await);
    // The slow one gives its worker back before it is settled: either may be told first.
    let mut unsettled = vec![slow.to_string(), late.to_string()];
    while !unsettled.is_empty() {
        let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
            panic!("settled");
        };
        let of = unsettled.iter().position(|id| *id == settled.operation_id);
        let settled_id = unsettled.remove(of.expect("each is settled once"));
        if settled_id == late.to_string() {
            // It never had a worker: its deadline passed, and the node is not at fault.
            let expired = wire::RejectionCode::RequestDeadlineExceeded;
            assert_eq!(rejection(&settled).0, expired);
            continue;
        }
        let Some(wire::create_reply::Outcome::Failed(failed)) = settled.outcome else {
            panic!("a failure: {settled:?}");
        };
        assert_eq!(failed.code, wire::NodeErrorCode::BudgetExhausted as i32);
    }
    let started = node.host.calls();
    assert_eq!(started.iter().filter(|call| **call == "create").count(), 1);
    assert!(node.engine().ledger_view().accepted.is_zero());
}

/// An origin that stalls: each read of a registered template's documents, or of a published
/// checkpoint, waits to be let go, then fails.
#[derive(Debug, Default)]
struct Stalled {
    reads: std::sync::atomic::AtomicUsize,
    going: parking_lot::Mutex<bool>,
    woken: parking_lot::Condvar,
}

impl Stalled {
    fn read(&self) -> agentrun_error::BoxError {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut going = self.going.lock();
        self.woken.wait_while(&mut going, |going| !*going);
        agentrun_error::BoxError::new(agentrun_node::EngineError::RemoteRefused {
            what: "a root's read".to_owned(),
            reason: "the origin holds no root".to_owned(),
            retryable: false,
            location: snafu::location!(),
        })
    }

    fn reads(&self) -> usize {
        self.reads.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn go(&self) {
        *self.going.lock() = true;
        self.woken.notify_all();
    }
}

impl agentrun_node_api::ArtifactResolver for Stalled {
    fn checkpoint(
        &self,
        _descriptor: &internal::AuthorizedArtifactDescriptor,
        _sandbox: agentrun_identity::SandboxId,
        _mode: internal::ResumeMode,
        _deadline_unix_ms: u64,
    ) -> Result<
        (
            agentrun_node::RemoteCheckpoint,
            Vec<agentrun_node::RemoteDisk>,
        ),
        agentrun_error::BoxError,
    > {
        Err(self.read())
    }

    fn template(
        &self,
        _registered: &internal::RegisteredTemplateRef,
        _reference: &str,
        _deadline_unix_ms: u64,
    ) -> Result<agentrun_node::RegisteredRoot, agentrun_error::BoxError> {
        Err(self.read())
    }
}

/// A create of a registered template no node holds.
fn registered(node: &TestNode, operation: &OperationId, scheduler: &str) -> wire::TryCreateRequest {
    let mut request = try_create(node, operation, scheduler);
    let mut workload: serde_json::Value = serde_json::from_slice(&request.workload).unwrap();
    workload["rootfs"] = json!(["served", "assembled"]);
    workload["start"] = json!({
        "kind": "boot_registered",
        "registered": {
            "artifact_id": "art1-t0a1b2c3-0123456789abcdef0123456789abcdef",
            "manifest_digest": format!("sha256:{}", "f".repeat(64)),
            "origin": "slow",
            "backend": "simulated",
            "startups": [],
            "level": "disk",
            "flat_disk": false,
            "flat_memory": false,
        },
    });
    request.workload = canon(&workload).unwrap();
    request
}

#[tokio::test(flavor = "multi_thread")]
async fn starts_that_wait_for_a_stalled_origin_hold_no_worker_and_share_its_one_pull() {
    let origin = std::sync::Arc::new(Stalled::default());
    let resolver = std::sync::Arc::clone(&origin);
    let node = TestNode::build(
        move |_, api| {
            api.placement.workers = 1;
            api.placement.worker_queue_capacity = 63;
            api.resolver = Some(resolver);
        },
        true,
    );
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let mut waiting = Vec::new();
    for _ in 0..8 {
        let waits = operation();
        accepted(&create(&node, registered(&node, &waits, &replica)).await);
        waiting.push(waits.to_string());
    }
    let mut short = registered(&node, &operation(), &replica);
    short.budget_ms = 200;
    accepted(&create(&node, short.clone()).await);
    let cancelled = operation();
    accepted(&create(&node, registered(&node, &cancelled, &replica)).await);

    // The one worker serves a start of a held template meanwhile.
    let held = operation();
    accepted(&create(&node, try_create(&node, &held, &replica)).await);
    let settled = |payload| match payload {
        wire::node_frame::Payload::CreateSettled(settled) => settled,
        other => panic!("settled, not {other:?}"),
    };
    let first = settled(channel.event().await);
    assert_eq!(first.operation_id, held.to_string());
    assert!(matches!(
        first.outcome,
        Some(wire::create_reply::Outcome::Ready(_))
    ));

    // One leaves at its cancel, another at its deadline, and neither ends the pull.
    let answer = client(&node)
        .cancel_create(authorized(wire::CancelCreateRequest {
            version: Some(V1),
            operation_id: cancelled.to_string(),
            node_id: "node1".to_owned(),
            instance_uid: node.instance().to_string(),
            tenant_id: tenant().to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(answer.outcome, wire::CancelOutcome::Ended as i32);
    for _ in 0..2 {
        let end = settled(channel.event().await);
        if end.operation_id == cancelled.to_string() {
            assert_eq!(rejection(&end).0, wire::RejectionCode::CreateCancelled);
        } else {
            assert_eq!(end.operation_id, short.operation_id);
            let expired = wire::RejectionCode::RequestDeadlineExceeded;
            assert_eq!(rejection(&end).0, expired);
        }
    }

    // What the pull ends as is told to each that waited.
    origin.go();
    for _ in 0..waiting.len() {
        let end = settled(channel.event().await);
        assert!(waiting.contains(&end.operation_id), "{end:?}");
        assert!(
            !matches!(end.outcome, Some(wire::create_reply::Outcome::Ready(_))),
            "{end:?}"
        );
    }
    assert_eq!(origin.reads(), 1);
    // The room of all of them is back.
    let view = node.engine().ledger_view();
    assert_eq!((view.accepts, view.committed.sandboxes()), (0, 1));
}

/// The create `request` made a restore of a published checkpoint no node holds.
fn restored(mut request: wire::TryCreateRequest) -> wire::TryCreateRequest {
    let mut workload: serde_json::Value = serde_json::from_slice(&request.workload).unwrap();
    workload["start"] = json!({
        "kind": "restore_snapshot_registered",
        "registered": workload["start"]["registered"].clone(),
        "source": {
            "kind": "ready",
            "ready": {
                "artifact_id": "art1-t0a1b2c3-fedcba9876543210fedcba9876543210",
                "kind": "snapshot",
                "manifest_digest": format!("sha256:{}", "a".repeat(64)),
                "tenant_id": tenant().as_str(),
                "compatibility_fingerprint": "f",
                "cpu_template": "t2",
                "restore_format": {"family": "firecracker", "revision": 1},
                "agent_wire": "1.0",
                "boot_fingerprint": format!("sha256:{}", "b".repeat(64)),
                "ready_revision": 1,
                "object_url": "origin://slow/roots/sha256:00.01",
                "object_access_expires_at": 0,
            },
        },
    });
    request.workload = canon(&workload).unwrap();
    request
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restore_that_waits_for_its_checkpoint_s_origin_holds_no_worker() {
    let origin = std::sync::Arc::new(Stalled::default());
    let resolver = std::sync::Arc::clone(&origin);
    let node = TestNode::build(
        move |_, api| {
            api.placement.workers = 1;
            api.placement.worker_queue_capacity = 7;
            api.resolver = Some(resolver);
        },
        true,
    );
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let waits = operation();
    accepted(&create(&node, restored(registered(&node, &waits, &replica))).await);
    let held = operation();
    accepted(&create(&node, try_create(&node, &held, &replica)).await);
    for (operation, ready) in [(&held, true), (&waits, false)] {
        let wire::node_frame::Payload::CreateSettled(end) = channel.event().await else {
            panic!("settled");
        };
        assert_eq!(end.operation_id, operation.to_string());
        let started = matches!(end.outcome, Some(wire::create_reply::Outcome::Ready(_)));
        assert_eq!(started, ready, "{end:?}");
        origin.go();
    }
    assert_eq!(origin.reads(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_template_of_another_origin_is_refused_with_nothing_read() {
    let origin = std::sync::Arc::new(Stalled::default());
    let resolver = std::sync::Arc::clone(&origin);
    let node = TestNode::build(
        move |engine, api| {
            engine.durable_origin = Some("home".to_owned());
            api.resolver = Some(resolver);
        },
        true,
    );
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let boots = registered(&node, &operation(), &replica);
    let restores = restored(registered(&node, &operation(), &replica));
    for request in [boots, restores] {
        accepted(&create(&node, request).await);
        let wire::node_frame::Payload::CreateSettled(end) = channel.event().await else {
            panic!("settled");
        };
        assert_eq!(rejection(&end).0, wire::RejectionCode::NodeInfeasible);
    }
    assert_eq!(origin.reads(), 0);
}

const STOCK_KEY: &str = "boot:k";

/// Builds one idle sandbox of [`STOCK_KEY`] by a direct create.
async fn stocked(node: &TestNode, channel: &mut Channel, replica: &str) -> String {
    let mut start: serde_json::Value = serde_json::from_slice(&workload()).unwrap();
    start["start"]["warm"] = json!({"key": STOCK_KEY, "network_open": true});
    let build = OperationId::from_uuid(Uuid::now_v7());
    client(node)
        .try_create(authorized(wire::TryCreateRequest {
            workload: canon(&start).unwrap(),
            ..try_create(node, &build, replica)
        }))
        .await
        .unwrap();
    let wire::node_frame::Payload::CreateSettled(built) = channel.event().await else {
        panic!("the build settles on the channel");
    };
    let Some(wire::create_reply::Outcome::Ready(built)) = built.outcome else {
        panic!("the stock is ready: {built:?}");
    };
    built.sandbox_id
}

/// The take that redeems `offer`, as a create carries it: it names no node and no budget.
fn taking(node: &TestNode, offer: &wire::ReadyOffer) -> wire::TakeWarmRequest {
    let mut take: serde_json::Value = serde_json::from_slice(&workload()).unwrap();
    let take = json!({
        "request_id": Uuid::now_v7().to_string(),
        "operation_id": offer.operation_id,
        "tenant_id": tenant().as_str(),
        "key": STOCK_KEY,
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1_024},
        "effective_lifecycle": take["effective_lifecycle"].take(),
        "network": take["network"].take(),
        "labels": {"app": "x"}
    });
    wire::TakeWarmRequest {
        version: Some(V1),
        operation_id: offer.operation_id.clone(),
        node_id: "node1".to_owned(),
        instance_uid: node.instance().to_string(),
        take: canon(&take).unwrap(),
        sandbox_id: offer.warm_sandbox_id.clone(),
        budget_ms: 5_000,
    }
}

/// A node with room for one sandbox, which its idle stock holds.
fn node_of_one() -> TestNode {
    TestNode::build(
        |settings, _| {
            settings.ceiling =
                agentrun_launch::Charge::new(1, 1_000_000, 10_000_000, 100_000_000, 8);
            settings.warm_max_fraction = 1.0;
        },
        true,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_node_offers_its_idle_stock_to_a_ticket_of_its_key_and_a_take_redeems_it() {
    let node = node_of_one();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let stock = stocked(&node, &mut channel, &replica).await;
    let operation = OperationId::from_uuid(Uuid::now_v7());
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(
            wire::WaitTicket {
                warm_key: STOCK_KEY.to_owned(),
                ..ticket(&node, &replica, &operation)
            },
        ))
        .await;
    let offer = loop {
        if let wire::node_frame::Payload::ReadyOffer(offer) = channel.event().await {
            break offer;
        }
    };
    assert_eq!(offer.warm_sandbox_id, stock, "the offer names the sandbox");
    assert!(
        node.api.engine().ledger_view().offered.is_zero(),
        "and holds no room"
    );
    let unknown = client(&node)
        .query_operation(authorized(wire::QueryOperationRequest {
            version: Some(V1),
            operation_id: operation.to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(unknown.outcome, None);

    let took = client(&node)
        .take_warm(authorized(taking(&node, &offer)))
        .await
        .unwrap()
        .into_inner();
    let Some(wire::create_reply::Outcome::Ready(ready)) = &took.outcome else {
        panic!("the take redeems the offer: {took:?}");
    };
    assert_eq!(ready.sandbox_id, stock);
    assert_eq!(ready.served_from, wire::ServedFrom::Warm as i32);
    let record: internal::NodeSandboxRecord =
        agentrun_internal_api::boundary::from_slice(&ready.record).unwrap();
    assert_eq!(record.state, internal::NodeSandboxLifecycle::Running);
    assert_eq!(record.labels.get("app").map(String::as_str), Some("x"));
    assert_eq!(node.api.placement_actor().held(), (0, 0));

    // A replica that heard no answer asks, sends the take again, or cancels: each time the
    // sandbox is the one the take took.
    let known = client(&node)
        .query_operation(authorized(wire::QueryOperationRequest {
            version: Some(V1),
            operation_id: operation.to_string(),
        }))
        .await
        .unwrap()
        .into_inner()
        .outcome
        .expect("the node knows the take");
    let again = client(&node)
        .take_warm(authorized(taking(&node, &offer)))
        .await
        .unwrap()
        .into_inner();
    // A create of the operation starts no second sandbox beside it.
    let create = client(&node)
        .try_create(authorized(try_create(&node, &operation, &replica)))
        .await
        .unwrap()
        .into_inner();
    for reply in [known, again, create] {
        let Some(wire::create_reply::Outcome::Ready(same)) = &reply.outcome else {
            panic!("ready: {reply:?}");
        };
        assert_eq!(
            (&same.sandbox_id, same.served_from),
            (&stock, wire::ServedFrom::Warm as i32)
        );
    }
    let cancelled = client(&node)
        .cancel_create(authorized(wire::CancelCreateRequest {
            version: Some(V1),
            operation_id: operation.to_string(),
            node_id: "node1".to_owned(),
            instance_uid: node.instance().to_string(),
            tenant_id: tenant().to_string(),
        }))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(cancelled.outcome, wire::CancelOutcome::Ready as i32);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_of_a_key_with_no_idle_stock_is_offered_room() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let operation = OperationId::from_uuid(Uuid::now_v7());
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(
            wire::WaitTicket {
                warm_key: STOCK_KEY.to_owned(),
                ..ticket(&node, &replica, &operation)
            },
        ))
        .await;
    let offer = loop {
        if let wire::node_frame::Payload::ReadyOffer(offer) = channel.event().await {
            break offer;
        }
    };
    assert_eq!(offer.warm_sandbox_id, "");
    assert!(!node.api.engine().ledger_view().offered.is_zero());
    // Its create redeems it as any other.
    let reply = client(&node)
        .create_with_offer(authorized(redeeming(&offer, &replica)))
        .await
        .unwrap()
        .into_inner();
    assert!(
        matches!(
            reply.outcome,
            Some(wire::create_reply::Outcome::Creating(_))
        ),
        "{reply:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_take_of_an_offered_sandbox_that_is_gone_answers_no_warm() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let stock = stocked(&node, &mut channel, &replica).await;
    let first = wire::ReadyOffer {
        operation_id: OperationId::from_uuid(Uuid::now_v7()).to_string(),
        warm_sandbox_id: stock,
        ..wire::ReadyOffer::default()
    };
    let took = client(&node)
        .take_warm(authorized(taking(&node, &first)))
        .await
        .unwrap()
        .into_inner();
    assert!(
        matches!(took.outcome, Some(wire::create_reply::Outcome::Ready(_))),
        "{took:?}"
    );
    let second = wire::ReadyOffer {
        operation_id: OperationId::from_uuid(Uuid::now_v7()).to_string(),
        ..first
    };
    let late = client(&node)
        .take_warm(authorized(taking(&node, &second)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(
        late.outcome,
        Some(wire::create_reply::Outcome::NoWarm(wire::TakeNoWarm {
            stock_held: false
        }))
    );
}

/// The take of an offer that fails after it picked its sandbox names it, and says whether it
/// ended for certain; so does its repeat.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_take_of_an_offer_names_the_stock_it_lost() {
    for ended in [true, false] {
        let node = TestNode::new();
        let replica = scheduler();
        let mut channel = Channel::open(&node, hello(&node, &replica, 1))
            .await
            .unwrap();
        let stock = stocked(&node, &mut channel, &replica).await;
        let own = agentrun_identity::SandboxId::parse(&stock).unwrap();
        node.guest.script.lock().no_environment.push(own);
        if !ended {
            node.host.inject(FakeFault::KillSurvives);
        }
        let mut request = taking(
            &node,
            &wire::ReadyOffer {
                operation_id: OperationId::from_uuid(Uuid::now_v7()).to_string(),
                warm_sandbox_id: stock.clone(),
                ..wire::ReadyOffer::default()
            },
        );
        let mut take: serde_json::Value = serde_json::from_slice(&request.take).unwrap();
        take["env"] = json!({"A": "1"});
        request.take = canon(&take).unwrap();
        let failed = client(&node)
            .take_warm(authorized(request.clone()))
            .await
            .unwrap()
            .into_inner();
        let Some(wire::create_reply::Outcome::Failed(failure)) = &failed.outcome else {
            panic!("the take fails: {failed:?}");
        };
        assert_eq!(failure.class, wire::FailureClass::GuestFault as i32);
        assert_eq!(
            failure.lost_stock,
            Some(wire::LostStock {
                sandbox_id: stock,
                ended,
            })
        );
        let again = client(&node)
            .take_warm(authorized(request))
            .await
            .unwrap()
            .into_inner();
        let Some(wire::create_reply::Outcome::Failed(repeated)) = &again.outcome else {
            panic!("the repeat fails too: {again:?}");
        };
        // The words may say more; what a program reads is the same.
        assert_eq!(
            (repeated.class, repeated.code, &repeated.lost_stock),
            (failure.class, failure.code, &failure.lost_stock)
        );
    }
}

/// A scheduler that reads slowly while the node has much to tell it: the state is told in between,
/// at most a bounded number of frames late, and no frame is lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_report_waits_for_a_bounded_number_of_frames() {
    let node = TestNode::build(|_, api| api.beat_interval = Duration::from_secs(60), true);
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    // Nothing is read yet. Each ticket no node of this size holds is answered by one frame.
    let mut last = None;
    for _ in 0..400 {
        let mut never = ticket(&node, &replica, &operation());
        never.resource_request = Some(vector(10_000, 512));
        channel
            .send(wire::scheduler_frame::Payload::EnqueueTicket(never))
            .await;
    }
    // The last one is queued: every frame before it is in line.
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(ticket(
            &node,
            &replica,
            &operation(),
        )))
        .await;
    while node.api.placement_actor().held().0 == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    node.engine().hold_drain("maintenance").unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    let (mut refused, mut told_after) = (0, None);
    while refused < 400 {
        let sequence = channel.last;
        let payload = channel.next().await.unwrap();
        assert_eq!(channel.last, sequence + 1, "no frame is missing");
        if matches!(payload, wire::node_frame::Payload::TicketRejected(_)) {
            refused += 1;
        }
        let state = channel.consumer.state();
        if told_after.is_none() && state.host().is_some_and(|host| host.draining) {
            told_after = Some(refused);
        }
        last = Some(payload);
    }
    assert!(last.is_some());
    let told_after = told_after.expect("the drain is told among the refusals");
    // What was on its way when the drain began, and the frames a report lets pass.
    assert!(told_after <= 64 + 64 + 4, "told after {told_after} frames");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_s_end_is_told_once_and_every_later_question_is_answered_the_same() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    let mine = operation();
    let request = try_create(&node, &mine, &replica);
    accepted(&create(&node, request.clone()).await);
    let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
        panic!("settled");
    };
    let Some(wire::create_reply::Outcome::Ready(ready)) = &settled.outcome else {
        panic!("{settled:?}");
    };
    // Delivered again, and asked about: the reply says it, and no frame does.
    for reply in [
        create(&node, request).await,
        query(&node, &mine).await.unwrap(),
    ] {
        let Some(wire::create_reply::Outcome::Ready(again)) = reply.outcome else {
            panic!("{reply:?}");
        };
        assert_eq!(again.sandbox_id, ready.sandbox_id);
        assert_eq!(again.served_from, ready.served_from);
    }
    let mut never = ticket(&node, &replica, &operation());
    never.resource_request = Some(vector(10_000, 512));
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(never))
        .await;
    let next = channel.event().await;
    assert!(
        matches!(next, wire::node_frame::Payload::TicketRejected(_)),
        "a second settlement: {next:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fault_is_kept_for_a_later_delivery_and_a_busy_refusal_is_not() {
    let node = TestNode::build(
        |_, api| {
            api.placement.workers = 1;
            api.placement.worker_queue_capacity = 0;
        },
        true,
    );
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    node.host.inject(FakeFault::GuestSilent);
    let first = operation();
    let mut request = try_create(&node, &first, &replica);
    request.budget_ms = 400;
    accepted(&create(&node, request.clone()).await);
    // The one worker is taken: another create is busy, each time it is asked.
    let second = try_create(&node, &operation(), &replica);
    for _ in 0..2 {
        assert_eq!(
            rejection(&create(&node, second.clone()).await).0,
            wire::RejectionCode::NodeBusy
        );
    }
    let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
        panic!("settled");
    };
    assert!(matches!(
        settled.outcome,
        Some(wire::create_reply::Outcome::Failed(_))
    ));
    // The fault's guest would answer now, but the create ended: it is not started again.
    assert_eq!(create(&node, request).await, settled);
    assert_eq!(query(&node, &first).await.unwrap(), settled);
    // The busy one left no word of itself and is judged anew.
    accepted(&create(&node, second).await);
}

/// The node knows its creates by heart: one it answered for is answered again, and one that runs is
/// told of, while every place for reads of its rows is taken.
#[tokio::test(flavor = "multi_thread")]
async fn a_create_the_node_knows_is_answered_without_a_read_of_its_rows() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    node.host.inject(FakeFault::GuestSilent);
    let ended = operation();
    let mut request = try_create(&node, &ended, &replica);
    request.budget_ms = 200;
    accepted(&create(&node, request.clone()).await);
    let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await else {
        panic!("settled");
    };
    node.host.inject(FakeFault::GuestSilent);
    let runs = operation();
    let running = try_create(&node, &runs, &replica);
    let answer = create(&node, running.clone()).await;
    accepted(&answer);

    let reads = node.engine().lanes().lane(LaneKind::Reads);
    let over = std::sync::Arc::new(std::sync::Barrier::new(reads.bound() + 1));
    let busy: Vec<_> = (0..reads.bound())
        .map(|_| {
            let (engine, over) = (node.engine().clone(), std::sync::Arc::clone(&over));
            tokio::spawn(async move {
                let read = engine.lanes().run(LaneKind::Reads, move || over.wait());
                read.await.unwrap();
            })
        })
        .collect();
    while reads.available() > 0 {
        tokio::task::yield_now().await;
    }
    let known = async {
        assert_eq!(create(&node, request).await, settled);
        assert_eq!(query(&node, &ended).await.unwrap(), settled);
        assert_eq!(create(&node, running).await, answer);
        assert_eq!(query(&node, &runs).await.unwrap(), answer);
    };
    let known = tokio::time::timeout(Duration::from_secs(5), known).await;
    tokio::task::block_in_place(|| over.wait());
    for read in busy {
        read.await.unwrap();
    }
    assert!(known.is_ok(), "it waited for a place to read its rows");
    let cancel = wire::CancelCreateRequest {
        version: Some(V1),
        operation_id: runs.to_string(),
        node_id: "node1".to_owned(),
        instance_uid: node.instance().to_string(),
        tenant_id: tenant().to_string(),
    };
    client(&node)
        .cancel_create(authorized(cancel))
        .await
        .unwrap();
}

/// A create whose guest is slow holds nobody: its node answers a query of it, a ticket and another
/// create meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_start_holds_no_other_question_of_the_channel() {
    let node = TestNode::new();
    let replica = scheduler();
    let mut channel = Channel::open(&node, hello(&node, &replica, 1))
        .await
        .unwrap();
    node.host.inject(FakeFault::GuestSilent);
    let slow = operation();
    let mut request = try_create(&node, &slow, &replica);
    // Its guest is silent until this test lets it speak, however long the rest takes.
    request.budget_ms = 60_000;
    accepted(&create(&node, request).await);
    let guest = loop {
        if let [guest] = node.host.live()[..] {
            break guest;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    };
    let is_creating = async || {
        let reply = query(&node, &slow).await.unwrap();
        let outcome = reply.outcome;
        matches!(outcome, Some(wire::create_reply::Outcome::Creating(_)))
    };
    assert!(is_creating().await);
    let waiting = operation();
    channel
        .send(wire::scheduler_frame::Payload::EnqueueTicket(ticket(
            &node, &replica, &waiting,
        )))
        .await;
    assert!(matches!(
        channel.event().await,
        wire::node_frame::Payload::TicketAck(_)
    ));
    let other = operation();
    accepted(&create(&node, try_create(&node, &other, &replica)).await);
    loop {
        if let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await {
            assert_eq!(settled.operation_id, other.to_string());
            break;
        }
    }
    assert!(is_creating().await);
    node.host.set_silent(guest, false);
    loop {
        if let wire::node_frame::Payload::CreateSettled(settled) = channel.event().await {
            assert_eq!(settled.operation_id, slow.to_string());
            break;
        }
    }
}

/// How long the answers to 1,000 creates at once take, with few sandboxes on the node and with
/// 4,096: a create is looked up in memory, whatever the node holds.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement: run it alone, with --release --ignored --nocapture"]
async fn the_answer_to_a_burst_of_creates_beside_4096_sandboxes() {
    const BURST: usize = 1_000;
    let node = TestNode::build(
        |settings, api| {
            settings.ceiling =
                agentrun_launch::Charge::new(20_000, 20_000_000, 20_000_000, 40_000_000, 0);
            api.placement.worker_queue_capacity = 2 * BURST;
        },
        true,
    );
    let replica = scheduler();
    let ask = || {
        let mut request = try_create(&node, &operation(), &replica);
        request.resource_request = Some(vector(1, 512));
        request
    };
    let mut held = 0;
    // The first burst warms the node up.
    for rows in [0, 0, 4_096] {
        while held < rows {
            node.create();
            held += 1;
        }
        let mut waits = Vec::with_capacity(BURST);
        let mut burst = tokio::task::JoinSet::new();
        for request in (0..BURST).map(|_| ask()) {
            let mut client = client(&node);
            burst.spawn(async move {
                let sent = std::time::Instant::now();
                let reply = client.try_create(authorized(request)).await.unwrap();
                (sent.elapsed(), reply.into_inner())
            });
        }
        while let Some(answer) = burst.join_next().await {
            let (took, reply) = answer.unwrap();
            accepted(&reply);
            waits.push(took);
        }
        waits.sort_unstable();
        println!(
            "beside {held} sandboxes: p50 {:?}, p99 {:?}, all {:?}",
            waits[BURST / 2],
            waits[BURST * 99 / 100],
            waits[BURST - 1]
        );
        // The burst runs to its end before the next one.
        loop {
            let room = node.engine().node_standing(false).1;
            if room.view.accepts == 0 && room.rows.moving == 0 {
                held = room.rows.running;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
