use agentrun_identity::NodeId;

use super::*;
use crate::nodes::NodeAdmissions;
use crate::testkit::Scripted;

fn key(node: &str, instance: u128) -> NodeKey {
    NodeKey::new(
        NodeId::parse(node).unwrap(),
        InstanceId::from_uuid(agentrun_identity::Uuid::from_bytes(instance.to_be_bytes())),
    )
}

#[test]
fn each_node_s_channel_carries_its_own_admitted_token() {
    let mut admissions = NodeAdmissions::new();
    admissions.admit(
        NodeId::parse("nodea").unwrap(),
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        Arc::from("control-token-a-0123456789"),
    );
    admissions.admit(
        NodeId::parse("nodeb").unwrap(),
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(2)),
        Arc::from("control-token-b-0123456789"),
    );
    let client = Arc::new(NodeClient::new(
        Arc::new(Scripted::default()),
        Arc::new(admissions),
    ));
    let tokens = AdmittedTokens::new(Arc::clone(&client));
    assert_eq!(
        tokens.control_token(&key("nodea", 1)).as_deref(),
        Some("control-token-a-0123456789")
    );
    assert_eq!(
        tokens.control_token(&key("nodeb", 2)).as_deref(),
        Some("control-token-b-0123456789")
    );
    // Another incarnation of an admitted node, and a node not admitted, have none.
    assert_eq!(tokens.control_token(&key("nodea", 2)), None);
    assert_eq!(tokens.control_token(&key("nodec", 1)), None);
    // A reload's admissions are read at the next dial.
    client.set_admissions(Arc::default());
    assert_eq!(tokens.control_token(&key("nodea", 1)), None);
}

#[tokio::test]
async fn a_replica_with_no_placement_names_no_attempt() {
    let why = NoPlacement
        .place(
            PlaceRequest {
                operation: agentrun_identity::OperationId::new_create(),
                tenant: TenantId::parse("tenant01").unwrap(),
                arrival: agentrun_scheduling::UnixMs(0),
                not_after: agentrun_scheduling::UnixMs(1),
                queue_until: agentrun_scheduling::UnixMs(u64::MAX),
                request: agentrun_scheduling::ResourceVector::new(),
                meanings: Vec::new(),
                constraints: agentrun_scheduling::PlacementConstraints::default(),
                workload: Vec::new(),
                kind: agentrun_cp_placement::engine::CreateKind::Create { stock: None },
            },
            std::time::Duration::from_secs(1),
        )
        .await
        .unwrap_err();
    assert_eq!(
        why.reason,
        Reason::Unplaced(agentrun_scheduling::Unplaced::NoCapacity)
    );
    assert!(why.attempts.is_empty());
    assert!(!NoPlacement.is_ready());
}

/// Reaches no node.
struct Nowhere;

impl NodeDialer for Nowhere {
    type Service = <agentrun_cp_placement::client::TlsDialer as NodeDialer>::Service;

    async fn dial(
        &self,
        target: &NodeTarget,
    ) -> std::result::Result<Self::Service, agentrun_error::BoxError> {
        Err(agentrun_error::BoxError::new(ApiError::config(format!(
            "{} is not there",
            target.address
        ))))
    }
}

#[tokio::test]
async fn the_terms_of_all_tenants_are_installed_or_of_none() {
    use agentrun_cp_placement::worker::{SystemClock, WorkerConfig, WorkerParts};
    use agentrun_scheduling::{DomainId, Weight};

    let (table, client) = reaped(&Arc::default());
    let worker = PlacementWorker::start(
        WorkerConfig::new(
            agentrun_identity::SchedulerInstanceId::new_v7(),
            DomainId::default_domain(),
        ),
        WorkerParts {
            dialer: Nowhere,
            keyring: Arc::new(AdmittedTokens::new(Arc::clone(&client))),
            membership: Arc::new(TableMembership::new(Arc::clone(&table))),
            clock: Arc::new(SystemClock),
            strays: None,
            stock_ends: None,
        },
    )
    .unwrap();
    let placer = WorkerPlacer::new(worker, Arc::new(StrayReaper::new(table, client).unwrap()));
    let [one, other] = ["tenant01", "tenant02"].map(|id| TenantId::parse(id).unwrap());
    let terms = |weight, max_queued_operations| TenantTerms {
        weight: Weight::new(weight).unwrap(),
        max_queued_operations,
        ..TenantTerms::default()
    };
    let installed = || (placer.terms(one), placer.terms(other));
    placer
        .set_terms(&[(one, terms(2, 10)), (other, terms(3, 10))])
        .unwrap();
    // The last one is refused: the first keeps what it had.
    let refused = placer.set_terms(&[(one, terms(7, 10)), (other, terms(7, 0))]);
    assert!(refused.is_err());
    assert_eq!(installed(), (terms(2, 10), terms(3, 10)));
    placer
        .set_terms(&[(one, terms(7, 10)), (other, terms(7, 5))])
        .unwrap();
    assert_eq!(installed(), (terms(7, 10), terms(7, 5)));
}

/// A table of node `nodea` (incarnation 1, tag `node0001`) and a client over `transport`.
fn reaped(transport: &Arc<Scripted>) -> (Arc<NodeTable>, Arc<NodeClient>) {
    let mut admissions = NodeAdmissions::new();
    admissions.admit(
        NodeId::parse("nodea").unwrap(),
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        Arc::from("control-token-a-0123456789"),
    );
    let table = Arc::new(NodeTable::new());
    let admissions = std::sync::Arc::new(admissions);
    table.set_admissions(std::sync::Arc::clone(&admissions));
    table.install(
        agentrun_internal_api::models::NodeRegistrySnapshot {
            epoch: "e".to_owned(),
            revision: 1,
            nodes: vec![crate::testkit::node_record(
                "nodea",
                agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
                "node0001",
                "node-a.test:8443",
            )],
        },
        crate::testkit::read_at(1),
    );
    let client = Arc::new(NodeClient::new(
        Arc::clone(transport) as Arc<dyn crate::transport::PeerTransport>,
        admissions,
    ));
    (table, client)
}

/// A create attempt's sandbox at `nodea`.
fn stray_sandbox(operation: OperationId) -> SandboxId {
    SandboxId::create_attempt(
        TenantId::parse("t0a1b2c3").unwrap(),
        operation,
        InstanceId::from_uuid(agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1))),
        agentrun_identity::NodeTag::parse("node0001").unwrap(),
    )
}

const ORIGIN: &str = "https://node-a.test:8443";

/// What the node of [`reaped`] is asked for `sandbox`, and answers.
struct Kills {
    transport: Arc<Scripted>,
    table: Arc<NodeTable>,
    client: Arc<NodeClient>,
    operation: OperationId,
    sandbox: SandboxId,
    path: String,
}

impl Kills {
    fn new() -> Self {
        let transport = Arc::new(Scripted::default());
        let (table, client) = reaped(&transport);
        let operation = OperationId::new_create();
        let sandbox = stray_sandbox(operation);
        Kills {
            transport,
            table,
            client,
            operation,
            sandbox,
            path: format!("/internal/v1/sandboxes/{sandbox}:kill"),
        }
    }

    fn ended(&self) -> Reply {
        let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
        let mut record = crate::testkit::record(&self.sandbox.to_string(), "nodea", instance);
        record.state = NodeSandboxLifecycle::TerminalLocal;
        Reply::Answer(200, serde_json::to_value(record).unwrap())
    }

    /// Answers the kills with `replies`, one each, and says how the kill ended and which
    /// operation each call carried.
    async fn kill(&self, replies: impl IntoIterator<Item = Reply>) -> (Killed, Vec<String>) {
        for reply in replies {
            match reply {
                Reply::Answer(status, body) => {
                    self.transport
                        .answer_once(ORIGIN, "POST", &self.path, status, body);
                }
                Reply::Silence => self.transport.lose_once(ORIGIN, "POST", &self.path),
            }
        }
        let killed = StrayReaper::kill(
            &self.table,
            &self.client,
            &key("nodea", 1),
            self.operation,
            self.sandbox,
            std::time::Duration::from_millis(1),
        )
        .await;
        let asked = self.transport.bodies(ORIGIN, "POST", &self.path);
        let operation = |body: &serde_json::Value| {
            let operation = &body["mutation"]["operation_id"];
            operation.as_str().unwrap().to_owned()
        };
        (killed, asked.iter().map(operation).collect())
    }
}

enum Reply {
    Answer(u16, serde_json::Value),
    Silence,
}

fn refused(status: u16, code: &str) -> Reply {
    Reply::Answer(
        status,
        serde_json::json!({"code": code, "message": code, "retryable": false,
            "request_id": agentrun_identity::Uuid::from_bytes([1; 16])}),
    )
}

#[tokio::test(start_paused = true)]
async fn a_stray_is_killed_at_its_node_once() {
    let kills = Kills::new();
    let (killed, asked) = kills.kill([kills.ended()]).await;
    assert_eq!((killed, asked.len()), (Killed::Ended, 1));
    let body = kills.transport.last_body(ORIGIN, "POST", &kills.path);
    let body = body.unwrap();
    assert_eq!(body["mutation"]["tenant_id"], "t0a1b2c3");
    assert!(body["run"].is_null());
}

/// Only an answer of the node ends the reap: a refusal is no kill, and a proxy's 404 no answer.
#[tokio::test(start_paused = true)]
async fn a_refused_kill_is_asked_again() {
    for refusal in [
        refused(409, "lifecycle_conflict"),
        refused(429, "capacity_unavailable"),
        refused(503, "owner_unavailable"),
        refused(401, "unauthenticated"),
        Reply::Answer(404, serde_json::json!("no route")),
        Reply::Answer(200, serde_json::json!({})),
        Reply::Silence,
    ] {
        let kills = Kills::new();
        let (killed, asked) = kills.kill([refusal, kills.ended()]).await;
        assert_eq!((killed, asked.len()), (Killed::Ended, 2));
    }
    for (status, code) in [(404, "not_found"), (410, "gone")] {
        let kills = Kills::new();
        let (killed, asked) = kills.kill([refused(status, code)]).await;
        assert_eq!((killed, asked.len()), (Killed::NotHeld, 1));
    }
}

/// A node keeps a kill whose VM would not stop as failed, and answers its repeats from that: the
/// next is a kill of its own. Where nothing was heard it is the same one, which may have landed.
#[tokio::test(start_paused = true)]
async fn a_failed_kill_is_asked_anew_and_an_unheard_one_repeated() {
    let kills = Kills::new();
    let replies = [
        Reply::Silence,
        refused(500, "internal"),
        Reply::Silence,
        refused(403, "forbidden"),
        kills.ended(),
    ];
    let (killed, asked) = kills.kill(replies).await;
    assert_eq!(killed, Killed::Ended);
    assert_eq!(asked[0], asked[1], "nothing was heard of the first");
    assert_ne!(asked[1], asked[2], "the node said that it failed");
    assert_eq!(asked[2], asked[3]);
    assert_eq!(asked[3], asked[4], "the node read no kill");
}

/// A node that never ends it is asked a bounded number of times, over most of a minute.
#[tokio::test(start_paused = true)]
async fn a_stray_no_node_ends_is_given_up_after_its_time() {
    let kills = Kills::new();
    let started = tokio::time::Instant::now();
    let tried = || refused(503, "owner_unavailable");
    let replies = (0..STRAY_KILL_ATTEMPTS).map(|_| tried());
    let (killed, asked) = kills.kill(replies).await;
    let given_up = Killed::GaveUp(Some(InternalErrorCode::OwnerUnavailable));
    assert_eq!(killed, given_up);
    assert!(!killed.is_over());
    assert_eq!(asked.len(), STRAY_KILL_ATTEMPTS as usize);
    assert!(started.elapsed() < std::time::Duration::from_secs(60));
}

#[tokio::test]
async fn a_stray_of_a_gone_incarnation_is_not_asked() {
    let transport = Arc::new(Scripted::default());
    let (table, client) = reaped(&transport);
    let operation = OperationId::new_create();
    let sandbox = stray_sandbox(operation);
    let killed = StrayReaper::kill(
        &table,
        &client,
        &key("nodea", 2),
        operation,
        sandbox,
        std::time::Duration::from_millis(1),
    )
    .await;
    assert_eq!(
        killed,
        Killed::NotHeld,
        "its runs died with its incarnation"
    );
    assert_eq!(
        transport.count(
            ORIGIN,
            "POST",
            &format!("/internal/v1/sandboxes/{sandbox}:kill")
        ),
        0
    );
}

/// Strays that wait are killed oldest first, by a bounded number of tasks, and past the bound
/// the oldest is left to its TTL.
#[test]
fn strays_wait_in_order_and_are_bounded() {
    let stray = || Stray {
        node: key("nodea", 1),
        operation: OperationId::new_create(),
        sandbox: stray_sandbox(OperationId::new_create()),
    };
    let mut backlog = Backlog::default();
    let mut filed = Vec::new();
    for index in 0..STRAYS_WAITING {
        let stray = stray();
        filed.push(stray.operation);
        let (start, left) = backlog.push(stray);
        assert_eq!(start, index < KILLS_AT_ONCE);
        assert!(left.is_none());
    }
    let last = stray();
    filed.push(last.operation);
    let (_, left) = backlog.push(last);
    assert_eq!(left.unwrap().operation, filed[0]);
    for operation in &filed[1..] {
        assert_eq!(backlog.next().unwrap().operation, *operation);
    }
    // Each task ends once nothing waits, and the next stray starts one again.
    for _ in 0..KILLS_AT_ONCE {
        assert!(backlog.next().is_none());
    }
    assert_eq!(backlog.killing, 0);
    assert!(backlog.push(stray()).0);
}

/// A node that registers again at another address is the member it was: its channel stays open and
/// what it said stands.
#[test]
fn a_new_address_of_an_incarnation_leaves_what_the_node_said() {
    use agentrun_cp_placement::view::NodeView;
    use agentrun_scheduling::{DomainId, UnixMs};

    let (table, _) = reaped(&Arc::default());
    let members = TableMembership::new(Arc::clone(&table));
    let member = || {
        let [member] = members.admitted().try_into().unwrap();
        member
    };
    let first: NodeTarget = member();
    let mut view = NodeView::new(DomainId::default_domain(), 3);
    view.set_membership([first.key.clone()].into());
    view.attach(first.key.clone(), UnixMs(0));

    let mut again = crate::testkit::node_record(
        "nodea",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        "node0001",
        "node-a.test:8443",
    );
    again.fact_address = Some("https://moved.facts.test:7443".to_owned());
    table.install(
        agentrun_internal_api::models::NodeRegistrySnapshot {
            epoch: "e".to_owned(),
            revision: 2,
            nodes: vec![again],
        },
        crate::testkit::read_at(2),
    );
    let second = member();
    assert_ne!(second.address, first.address, "the next dial goes there");
    assert!(view.set_membership([second.key].into()).is_empty());
    assert!(view.is_attached(&first.key));
}
