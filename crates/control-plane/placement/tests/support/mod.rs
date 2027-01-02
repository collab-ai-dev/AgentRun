//! In-process fake nodes: the generated placement server trait implemented over a scripted node,
//! served to the worker as an in-memory gRPC service (the generated client and server, their
//! codecs and streams, with no socket).

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_cp_placement::client::{Keyring, NodeDialer, NodeTarget};
use agentrun_cp_placement::worker::{Clock, Membership, StockEnds, Strays, SystemClock};
use agentrun_error::BoxError;
use agentrun_fact_wire::common::v1::ContractVersion;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_identity::{InstanceId, NodeId, NodeTag, OperationId, SandboxId, TenantId};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_placement_wire::placement::v1::node_placement_server::{
    NodePlacement, NodePlacementServer,
};
use agentrun_scheduling::{NodeKey, UnixMs, standard_catalog};
use parking_lot::Mutex;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status, Streaming};

pub const TOKEN: &str = "node-control-token";

pub fn incarnation(n: u8) -> InstanceId {
    InstanceId::parse(&format!("0190f5a87c3e7d4a9b2c1234567890{n:02x}")).unwrap()
}

pub fn key(node: &str) -> NodeKey {
    NodeKey::new(NodeId::parse(node).unwrap(), incarnation(1))
}

pub fn tenant() -> TenantId {
    TenantId::parse("aaaaaaaa").unwrap()
}

/// What a fake node answers to a direct create.
#[derive(Clone, Debug)]
pub enum OnCreate {
    /// Ready at once.
    Ready,
    /// `creating`, then a `create_settled` push of ready after the delay.
    CreatingThenReady(Duration),
    /// `creating`, then a `create_settled` push of a failure of the class after the delay.
    CreatingThenFail(Duration, wire::FailureClass),
    /// A typed refusal.
    Reject(wire::RejectionCode),
    /// A typed refusal of the code that names a subject, and no wait.
    RejectOver(wire::RejectionCode, wire::rejection_subject::Kind),
    /// A failure after admission.
    Fail(wire::FailureClass),
    /// No answer for the delay, then ready (a caller past its timeout never sees it).
    Slow(Duration),
}

/// The idle sandbox of the stock a fake node offers.
pub fn idle_stock() -> SandboxId {
    SandboxId::new(tenant(), 77, NodeTag::parse("node0001").unwrap())
}

/// What a fake node does with a wait ticket.
#[derive(Clone, Debug)]
pub enum OnTicket {
    /// Acknowledge it and offer room after the delay.
    Offer(Duration),
    /// Acknowledge it and offer the idle sandbox [`idle_stock`].
    OfferStock,
    /// As [`OnTicket::OfferStock`], and the take of it fails and ends it.
    OfferFailing,
    /// Refuse it.
    Reject(wire::RejectionCode),
    /// Acknowledge it and never offer.
    Hold,
    /// Answer it with the create the node committed for it, ready, after the delay.
    Commit(Duration),
}

/// What a fake node saw.
#[derive(Debug, Default)]
pub struct Seen {
    pub hellos: Vec<wire::Hello>,
    pub tokens: Vec<Option<String>>,
    pub try_creates: Vec<wire::TryCreateRequest>,
    pub redeems: Vec<wire::CreateWithOfferRequest>,
    pub takes: Vec<wire::TakeWarmRequest>,
    pub tickets: Vec<wire::WaitTicket>,
    pub cancelled_tickets: Vec<wire::CancelTicket>,
    pub declines: Vec<wire::OfferDisposition>,
    pub queries: Vec<String>,
    pub cancels: Vec<wire::CancelCreateRequest>,
    /// The bound each unary call told the node, by the call.
    pub bounds: Vec<(&'static str, Option<String>)>,
}

struct State {
    key: NodeKey,
    committed_memory: u64,
    on_create: Mutex<OnCreate>,
    on_ticket: Mutex<OnTicket>,
    seen: Mutex<Seen>,
    records: Mutex<BTreeMap<String, wire::CreateReply>>,
    channel: Mutex<Option<mpsc::Sender<Result<wire::NodeFrame, Status>>>>,
    sequence: Mutex<u64>,
    deaf: AtomicBool,
}

/// A scripted node.
#[derive(Clone)]
pub struct FakeNode {
    state: Arc<State>,
}

impl FakeNode {
    /// A node `name` at incarnation 1 with 256 units of memory, `committed` of them taken.
    pub fn new(name: &str, committed: u64) -> Self {
        FakeNode {
            state: Arc::new(State {
                key: key(name),
                committed_memory: committed,
                on_create: Mutex::new(OnCreate::Ready),
                on_ticket: Mutex::new(OnTicket::Offer(Duration::from_millis(10))),
                seen: Mutex::new(Seen::default()),
                records: Mutex::new(BTreeMap::new()),
                channel: Mutex::new(None),
                sequence: Mutex::new(0),
                deaf: AtomicBool::new(false),
            }),
        }
    }

    pub fn key(&self) -> NodeKey {
        self.state.key.clone()
    }

    pub fn on_create(&self, behavior: OnCreate) {
        *self.state.on_create.lock() = behavior;
    }

    pub fn on_ticket(&self, behavior: OnTicket) {
        *self.state.on_ticket.lock() = behavior;
    }

    pub fn seen<T>(&self, read: impl FnOnce(&Seen) -> T) -> T {
        read(&self.state.seen.lock())
    }

    /// Records an outcome the node answers queries with.
    pub fn record(&self, operation: OperationId, reply: wire::CreateReply) {
        self.state
            .records
            .lock()
            .insert(operation.to_string(), reply);
    }

    /// Handles no frame of the channel from now on; the channel stays open.
    pub fn stop_reading(&self) {
        self.state.deaf.store(true, Ordering::Relaxed);
    }

    /// Ends the channel from the node's side.
    pub fn end_channel(&self) {
        self.state.channel.lock().take();
    }

    /// The sandbox an attempt of `operation` names at this node.
    pub fn sandbox(&self, operation: &str) -> SandboxId {
        SandboxId::create_attempt(
            tenant(),
            OperationId::parse(operation).unwrap(),
            self.state.key.incarnation,
            NodeTag::parse("node0001").unwrap(),
        )
    }

    pub fn ready(&self, operation: &str) -> wire::CreateReply {
        accepted(operation, true, &self.sandbox(operation))
    }

    fn next(&self) -> u64 {
        let mut sequence = self.state.sequence.lock();
        *sequence += 1;
        *sequence
    }

    pub async fn push(&self, payload: wire::node_frame::Payload) {
        let sender = self.state.channel.lock().clone();
        if let Some(sender) = sender {
            let frame = wire::NodeFrame {
                sequence: self.next(),
                payload: Some(payload),
            };
            let _ = sender.send(Ok(frame)).await;
        }
    }

    fn bound<T>(&self, call: &'static str, request: &Request<T>) {
        let bound = request.metadata().get("grpc-timeout");
        let bound = bound
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        self.state.seen.lock().bounds.push((call, bound));
    }

    fn token<T>(&self, request: &Request<T>) -> Option<String> {
        request
            .metadata()
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    }
}

pub fn accepted(operation: &str, ready: bool, sandbox: &SandboxId) -> wire::CreateReply {
    accepted_at(operation, ready, sandbox, 2)
}

/// An acceptance at capacity revision `revision`: one the node's state report (revision 1)
/// already reaches when `revision` is 1.
pub fn accepted_at(
    operation: &str,
    ready: bool,
    sandbox: &SandboxId,
    revision: u64,
) -> wire::CreateReply {
    let accepted = wire::CreateAccepted {
        node_operation_id: format!("node-{operation}"),
        capacity_revision: revision,
        served_from: wire::ServedFrom::Template as i32,
        sandbox_id: sandbox.to_string(),
        record: br#"{"state":"running"}"#.to_vec(),
    };
    wire::CreateReply {
        operation_id: operation.to_owned(),
        outcome: Some(if ready {
            wire::create_reply::Outcome::Ready(accepted)
        } else {
            wire::create_reply::Outcome::Creating(accepted)
        }),
    }
}

fn rejection(
    operation: &str,
    code: wire::RejectionCode,
    phase: wire::RejectionPhase,
) -> wire::Rejection {
    wire::Rejection {
        operation_id: operation.to_owned(),
        code: code as i32,
        phase: phase as i32,
        detail: "scripted".to_owned(),
        subject: None,
        holdings_revision: 0,
        retry_after_ms: 0,
        ticket_id: String::new(),
    }
}

pub fn inventory(key: &NodeKey) -> facts::NodeInventory {
    let descriptors = standard_catalog()
        .unwrap()
        .into_iter()
        .map(|descriptor| facts::ResourceDescriptor {
            name: descriptor.name.as_str().to_owned(),
            unit: match descriptor.unit {
                agentrun_scheduling::ResourceUnit::Millicores => facts::ResourceUnit::Millicores,
                agentrun_scheduling::ResourceUnit::Bytes => facts::ResourceUnit::Bytes,
                agentrun_scheduling::ResourceUnit::Count => facts::ResourceUnit::Count,
            } as i32,
            quantum: descriptor.quantum,
            capacity_family: descriptor.capacity_family,
            allocation: match descriptor.allocation {
                agentrun_scheduling::AllocationModel::DivisibleScalar => {
                    facts::AllocationModel::DivisibleScalar
                }
                agentrun_scheduling::AllocationModel::IntegralScalar => {
                    facts::AllocationModel::IntegralScalar
                }
            } as i32,
            accounting: match descriptor.accounting {
                agentrun_scheduling::AccountingPolicy::ReserveRequest => {
                    facts::AccountingPolicy::ReserveRequest
                }
                agentrun_scheduling::AccountingPolicy::ReserveLimit => {
                    facts::AccountingPolicy::ReserveLimit
                }
                agentrun_scheduling::AccountingPolicy::ReserveMax => {
                    facts::AccountingPolicy::ReserveMax
                }
            } as i32,
        })
        .collect();
    facts::NodeInventory {
        version: Some(ContractVersion { major: 1, minor: 0 }),
        node_id: key.node_id.to_string(),
        instance_uid: key.incarnation.to_string(),
        node_tag: "node0001".to_owned(),
        domain_id: String::new(),
        inventory_revision: 1,
        catalog: Some(facts::ResourceCatalog {
            revision: 2,
            descriptors,
        }),
        allocatable: Some(facts::ResourceVector {
            entries: vec![
                facts::ResourceEntry {
                    name: "memory".to_owned(),
                    quantity: 256,
                },
                facts::ResourceEntry {
                    name: "sandbox".to_owned(),
                    quantity: 100,
                },
            ],
        }),
        capabilities: vec!["virt.hardware".to_owned()],
        cpu: Some(facts::NodeCpu {
            current_template: "t2".to_owned(),
            qualified_templates: Vec::new(),
        }),
        beat_interval_secs: 5,
        ..facts::NodeInventory::default()
    }
}

/// A full report committing `committed` memory (ordinal 2), all of it held by the tenant.
pub fn full_report(committed: u64) -> facts::StateReport {
    let held = (committed > 0).then(|| facts::TenantOccupancy {
        tenant_ordinal: 0,
        held: Some(facts::OccupancyVector {
            entries: vec![facts::OccupancyEntry {
                catalog_ordinal: 2,
                quantity: committed,
            }],
        }),
    });
    let digest = if committed > 0 {
        agentrun_fact_wire::digest::tenant_entry_hash(tenant().as_str(), [("memory", committed)])
    } else {
        0
    };
    facts::StateReport {
        tenants: Some(facts::TenantSection {
            upserts: held.into_iter().collect(),
            removed: Vec::new(),
            digest,
        }),
        tenant_dict: vec![facts::TenantDictEntry {
            ordinal: 0,
            tenant_id: tenant().to_string(),
        }],
        state_seq: 1,
        base_seq: 0,
        beat_seq: 1,
        totals: Some(facts::StateTotals {
            capacity_revision: 1,
            queue_revision: 1,
            committed: Some(facts::OccupancyVector {
                entries: vec![facts::OccupancyEntry {
                    catalog_ordinal: 2,
                    quantity: committed,
                }],
            }),
            offered: None,
            queued_tickets: 0,
            live_offers: 0,
        }),
        host: Some(facts::HostState {
            pressure: facts::Pressure::Normal as i32,
            host_memory: None,
            host_cpu: None,
            start_stocks: None,
            traffic_degraded: false,
            draining: false,
            drain_progress: facts::DrainProgress::Open as i32,
        }),
        ..facts::StateReport::default()
    }
}

#[tonic::async_trait]
impl NodePlacement for FakeNode {
    type PlacementChannelStream = ReceiverStream<Result<wire::NodeFrame, Status>>;

    async fn placement_channel(
        &self,
        request: Request<Streaming<wire::SchedulerFrame>>,
    ) -> Result<Response<Self::PlacementChannelStream>, Status> {
        let token = self.token(&request);
        self.state.seen.lock().tokens.push(token);
        let mut inbound = request.into_inner();
        let first = inbound
            .message()
            .await?
            .ok_or_else(|| Status::invalid_argument("no hello"))?;
        let Some(wire::scheduler_frame::Payload::Hello(hello)) = first.payload else {
            return Err(Status::invalid_argument("the first frame is not a hello"));
        };
        if hello.node_id != self.state.key.node_id.as_str()
            || hello.instance_uid != self.state.key.incarnation.to_string()
            || hello.stream_epoch == 0
            || hello.sections.is_empty()
        {
            return Err(Status::failed_precondition(
                "another node, incarnation or epoch",
            ));
        }
        self.state.seen.lock().hellos.push(hello.clone());
        let (sender, receiver) = mpsc::channel(1_024);
        *self.state.channel.lock() = Some(sender);
        *self.state.sequence.lock() = 0;
        self.push(wire::node_frame::Payload::HelloAck(hello)).await;
        self.push(wire::node_frame::Payload::Inventory(inventory(
            &self.state.key,
        )))
        .await;
        self.push(wire::node_frame::Payload::State(full_report(
            self.state.committed_memory,
        )))
        .await;
        let node = self.clone();
        tokio::spawn(async move {
            while let Ok(Some(frame)) = inbound.message().await {
                if node.state.deaf.load(Ordering::Relaxed) {
                    std::future::pending::<()>().await;
                }
                match frame.payload {
                    Some(wire::scheduler_frame::Payload::EnqueueTicket(ticket)) => {
                        node.state.seen.lock().tickets.push(ticket.clone());
                        let behavior = node.state.on_ticket.lock().clone();
                        match behavior {
                            OnTicket::Reject(code) => {
                                node.push(wire::node_frame::Payload::TicketRejected(
                                    wire::Rejection {
                                        ticket_id: ticket.ticket_id.clone(),
                                        ..rejection(
                                            &ticket.operation_id,
                                            code,
                                            wire::RejectionPhase::TicketAdmission,
                                        )
                                    },
                                ))
                                .await;
                            }
                            OnTicket::Offer(_) | OnTicket::OfferStock | OnTicket::OfferFailing => {
                                let (delay, stock) = match behavior {
                                    OnTicket::Offer(delay) => (delay, String::new()),
                                    _ => (Duration::ZERO, idle_stock().to_string()),
                                };
                                node.push(wire::node_frame::Payload::TicketAck(wire::TicketAck {
                                    operation_id: ticket.operation_id.clone(),
                                    ticket_id: ticket.ticket_id.clone(),
                                    queue_revision: 1,
                                    arrival_unix_ms: ticket.arrival_unix_ms,
                                    effective_deadline_unix_ms: ticket.not_after_unix_ms,
                                }))
                                .await;
                                tokio::time::sleep(delay).await;
                                node.push(wire::node_frame::Payload::ReadyOffer(
                                    wire::ReadyOffer {
                                        offer_id: "0190f1e2d3c47a5b8c6d7e8f90a1b2c9".to_owned(),
                                        offer_fence: 7,
                                        operation_id: ticket.operation_id.clone(),
                                        node_id: ticket.node_id.clone(),
                                        instance_uid: ticket.instance_uid.clone(),
                                        resource_digest: vec![0; 32],
                                        generation: ticket.generation,
                                        remaining_ttl_ms: 5_000,
                                        warm_sandbox_id: stock,
                                    },
                                ))
                                .await;
                            }
                            OnTicket::Commit(delay) => {
                                tokio::time::sleep(delay).await;
                                let reply = node.ready(&ticket.operation_id);
                                node.push(wire::node_frame::Payload::TicketCommitted(reply))
                                    .await;
                            }
                            OnTicket::Hold => {
                                node.push(wire::node_frame::Payload::TicketAck(wire::TicketAck {
                                    operation_id: ticket.operation_id.clone(),
                                    ticket_id: ticket.ticket_id.clone(),
                                    queue_revision: 1,
                                    arrival_unix_ms: ticket.arrival_unix_ms,
                                    effective_deadline_unix_ms: ticket.not_after_unix_ms,
                                }))
                                .await;
                            }
                        }
                    }
                    Some(wire::scheduler_frame::Payload::CancelTicket(cancel)) => {
                        node.state.seen.lock().cancelled_tickets.push(cancel);
                    }
                    Some(wire::scheduler_frame::Payload::DeclineOffer(decline)) => {
                        node.state.seen.lock().declines.push(decline);
                    }
                    Some(wire::scheduler_frame::Payload::Resync(_)) => {
                        node.push(wire::node_frame::Payload::State(full_report(
                            node.state.committed_memory,
                        )))
                        .await;
                    }
                    _ => {}
                }
            }
        });
        Ok(Response::new(ReceiverStream::new(receiver)))
    }

    async fn try_create(
        &self,
        request: Request<wire::TryCreateRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        self.bound("try_create", &request);
        let token = self.token(&request);
        let request = request.into_inner();
        {
            let mut seen = self.state.seen.lock();
            seen.tokens.push(token);
            seen.try_creates.push(request.clone());
        }
        let operation = request.operation_id.clone();
        let behavior = self.state.on_create.lock().clone();
        let reply = match behavior {
            OnCreate::Ready => self.ready(&operation),
            OnCreate::CreatingThenReady(delay) => {
                let node = self.clone();
                let settled = operation.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(delay).await;
                    let reply = node.ready(&settled);
                    node.record(OperationId::parse(&settled).unwrap(), reply.clone());
                    node.push(wire::node_frame::Payload::CreateSettled(reply))
                        .await;
                });
                accepted(&operation, false, &self.sandbox(&operation))
            }
            OnCreate::CreatingThenFail(delay, class) => {
                let node = self.clone();
                let settled = operation.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(delay).await;
                    let reply = wire::CreateReply {
                        operation_id: settled.clone(),
                        outcome: Some(wire::create_reply::Outcome::Failed(wire::CreateFailed {
                            class: class as i32,
                            code: wire::NodeErrorCode::BudgetExhausted as i32,
                            phase: wire::RejectionPhase::DirectCreate as i32,
                            detail: "scripted".to_owned(),
                            lost_stock: None,
                            public_detail: String::new(),
                        })),
                    };
                    node.record(OperationId::parse(&settled).unwrap(), reply.clone());
                    node.push(wire::node_frame::Payload::CreateSettled(reply))
                        .await;
                });
                // The node's report already shows the create when it fails.
                accepted_at(&operation, false, &self.sandbox(&operation), 1)
            }
            OnCreate::Reject(code) => wire::CreateReply {
                operation_id: operation.clone(),
                outcome: Some(wire::create_reply::Outcome::Rejected(rejection(
                    &operation,
                    code,
                    wire::RejectionPhase::DirectCreate,
                ))),
            },
            OnCreate::RejectOver(code, kind) => wire::CreateReply {
                operation_id: operation.clone(),
                outcome: Some(wire::create_reply::Outcome::Rejected(wire::Rejection {
                    subject: Some(wire::RejectionSubject { kind: Some(kind) }),
                    ..rejection(&operation, code, wire::RejectionPhase::DirectCreate)
                })),
            },
            OnCreate::Fail(class) => wire::CreateReply {
                operation_id: operation.clone(),
                outcome: Some(wire::create_reply::Outcome::Failed(wire::CreateFailed {
                    class: class as i32,
                    code: wire::NodeErrorCode::VmmFailed as i32,
                    phase: wire::RejectionPhase::DirectCreate as i32,
                    detail: "scripted".to_owned(),
                    lost_stock: None,
                    public_detail: String::new(),
                })),
            },
            OnCreate::Slow(delay) => {
                let reply = self.ready(&operation);
                self.record(OperationId::parse(&operation).unwrap(), reply.clone());
                tokio::time::sleep(delay).await;
                reply
            }
        };
        Ok(Response::new(reply))
    }

    async fn create_with_offer(
        &self,
        request: Request<wire::CreateWithOfferRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        self.bound("create_with_offer", &request);
        let request = request.into_inner();
        self.state.seen.lock().redeems.push(request.clone());
        let Some(offer) = request.offer else {
            return Err(Status::invalid_argument("no offer"));
        };
        let reply = if offer.offer_fence == 7
            && offer.instance_uid == self.state.key.incarnation.to_string()
        {
            self.ready(&offer.operation_id)
        } else {
            wire::CreateReply {
                operation_id: offer.operation_id.clone(),
                outcome: Some(wire::create_reply::Outcome::Rejected(rejection(
                    &offer.operation_id,
                    wire::RejectionCode::OfferInvalidOrExpired,
                    wire::RejectionPhase::CreateWithOffer,
                ))),
            }
        };
        Ok(Response::new(reply))
    }

    async fn take_warm(
        &self,
        request: Request<wire::TakeWarmRequest>,
    ) -> Result<Response<wire::CreateReply>, Status> {
        self.bound("take_warm", &request);
        let request = request.into_inner();
        self.state.seen.lock().takes.push(request.clone());
        if matches!(*self.state.on_ticket.lock(), OnTicket::OfferFailing) {
            return Ok(Response::new(wire::CreateReply {
                operation_id: request.operation_id,
                outcome: Some(wire::create_reply::Outcome::Failed(wire::CreateFailed {
                    class: wire::FailureClass::GuestFault as i32,
                    code: wire::NodeErrorCode::GuestNotReady as i32,
                    lost_stock: Some(wire::LostStock {
                        sandbox_id: request.sandbox_id,
                        ended: true,
                    }),
                    ..wire::CreateFailed::default()
                })),
            }));
        }
        if request.sandbox_id == idle_stock().to_string() {
            let mut reply = self.ready(&request.operation_id);
            if let Some(wire::create_reply::Outcome::Ready(ready)) = &mut reply.outcome {
                ready.sandbox_id = request.sandbox_id;
            }
            return Ok(Response::new(reply));
        }
        Ok(Response::new(wire::CreateReply {
            operation_id: request.operation_id,
            outcome: Some(wire::create_reply::Outcome::NoWarm(wire::TakeNoWarm {
                stock_held: false,
            })),
        }))
    }

    async fn query_operation(
        &self,
        request: Request<wire::QueryOperationRequest>,
    ) -> Result<Response<wire::QueryOperationReply>, Status> {
        self.bound("query_operation", &request);
        let request = request.into_inner();
        self.state
            .seen
            .lock()
            .queries
            .push(request.operation_id.clone());
        let outcome = self
            .state
            .records
            .lock()
            .get(&request.operation_id)
            .cloned();
        Ok(Response::new(wire::QueryOperationReply {
            operation_id: request.operation_id,
            outcome,
        }))
    }

    async fn cancel_create(
        &self,
        request: Request<wire::CancelCreateRequest>,
    ) -> Result<Response<wire::CancelCreateReply>, Status> {
        self.bound("cancel_create", &request);
        let request = request.into_inner();
        self.state.seen.lock().cancels.push(request.clone());
        let ready = self
            .state
            .records
            .lock()
            .contains_key(&request.operation_id);
        Ok(Response::new(wire::CancelCreateReply {
            operation_id: request.operation_id,
            outcome: if ready {
                wire::CancelOutcome::Ready
            } else {
                wire::CancelOutcome::Ended
            } as i32,
        }))
    }
}

/// Dials fake nodes in process.
#[derive(Clone, Default)]
pub struct FakeDialer {
    nodes: Arc<Mutex<BTreeMap<NodeKey, FakeNode>>>,
    open: Arc<AtomicUsize>,
    /// The most dials that were open at once.
    pub most_open: Arc<AtomicUsize>,
    /// Every dial.
    pub dials: Arc<Mutex<Vec<NodeKey>>>,
}

impl FakeDialer {
    pub fn add(&self, node: &FakeNode) {
        self.nodes.lock().insert(node.key(), node.clone());
    }
}

impl NodeDialer for FakeDialer {
    type Service = NodePlacementServer<FakeNode>;

    fn dial(
        &self,
        target: &NodeTarget,
    ) -> impl std::future::Future<Output = Result<Self::Service, BoxError>> + Send {
        let node = self.nodes.lock().get(&target.key).cloned();
        self.dials.lock().push(target.key.clone());
        let open = Arc::clone(&self.open);
        self.most_open
            .fetch_max(open.fetch_add(1, Ordering::Relaxed) + 1, Ordering::Relaxed);
        async move {
            tokio::time::sleep(Duration::from_millis(1)).await;
            open.fetch_sub(1, Ordering::Relaxed);
            match node {
                Some(node) => Ok(NodePlacementServer::new(node)),
                // Any typed error stands for a node that cannot be reached.
                None => Err(BoxError::new(NodeId::parse("").unwrap_err())),
            }
        }
    }
}

/// The admitted nodes, as a test sets them.
#[derive(Default)]
pub struct FakeMembership {
    targets: Mutex<Vec<NodeTarget>>,
}

impl FakeMembership {
    pub fn set(&self, keys: &[NodeKey]) {
        *self.targets.lock() = keys
            .iter()
            .map(|key| NodeTarget {
                key: key.clone(),
                address: format!("{}:7443", key.node_id),
            })
            .collect();
    }
}

impl FakeMembership {
    pub fn set_addressed(&self, targets: &[(NodeKey, String)]) {
        *self.targets.lock() = targets
            .iter()
            .map(|(key, address)| NodeTarget {
                key: key.clone(),
                address: address.clone(),
            })
            .collect();
    }
}

impl Membership for FakeMembership {
    fn admitted(&self) -> Vec<NodeTarget> {
        self.targets.lock().clone()
    }
}

/// The control token of `node`: each node has its own.
pub fn token_of(node: &NodeKey) -> String {
    format!("{TOKEN}-{}", node.node_id)
}

/// Each node's own control token ([`token_of`]).
pub struct NodeTokens;

impl Keyring for NodeTokens {
    fn control_token(&self, node: &NodeKey) -> Option<String> {
        Some(token_of(node))
    }
}

/// Strays a test reads.
#[derive(Default)]
pub struct StrayLog {
    pub strays: Mutex<Vec<(NodeKey, OperationId, SandboxId)>>,
}

impl Strays for StrayLog {
    fn stray(&self, node: &NodeKey, operation: OperationId, sandbox: SandboxId) {
        self.strays.lock().push((node.clone(), operation, sandbox));
    }
}

/// The stock that ended with its take, as a test reads it.
#[derive(Default)]
pub struct EndLog(pub Mutex<Vec<SandboxId>>);

impl StockEnds for EndLog {
    fn stock_ended(&self, sandbox: SandboxId) {
        self.0.lock().push(sandbox);
    }
}

pub fn clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock)
}

pub fn now() -> UnixMs {
    SystemClock.now()
}

/// Waits until `check` holds, for ten seconds or a little more.
pub async fn eventually(mut check: impl FnMut() -> bool) {
    for _ in 0..1_000 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the condition never held");
}
