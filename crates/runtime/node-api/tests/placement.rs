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
            && let FactEvent::Gap(why) = self.consumer.apply(&fact).unwrap()
        {
            panic!("a gap: {why}");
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
        meanings: Vec::new(),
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
    assert_eq!(query.outcome.as_ref(), Some(&settled));
    let again = client(&node)
        .try_create(authorized(try_create(&node, &operation, &replica)))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(again, settled, "a known operation answers its record");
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
        wire::RejectionCode::NodeInfeasible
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
