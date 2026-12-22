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
    let client = Arc::new(NodeClient::new(Arc::new(Scripted::default()), admissions));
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
    client.set_admissions(NodeAdmissions::new());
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

/// A table of node `nodea` (incarnation 1, tag `node0001`) and a client over `transport`.
fn reaped(transport: &Arc<Scripted>) -> (Arc<NodeTable>, Arc<NodeClient>) {
    let mut admissions = NodeAdmissions::new();
    admissions.admit(
        NodeId::parse("nodea").unwrap(),
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        Arc::from("control-token-a-0123456789"),
    );
    let table = Arc::new(NodeTable::new());
    table.install(
        &agentrun_internal_api::models::NodeRegistrySnapshot {
            revision: 1,
            nodes: vec![crate::testkit::node_record(
                "nodea",
                agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
                "node0001",
                "node-a.test:8443",
            )],
        },
        &admissions,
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

#[tokio::test]
async fn a_stray_is_killed_at_its_node_under_its_operation() {
    let transport = Arc::new(Scripted::default());
    let (table, client) = reaped(&transport);
    let operation = OperationId::new_create();
    let sandbox = stray_sandbox(operation);
    let path = format!("/internal/v1/sandboxes/{sandbox}:kill");
    let origin = "https://node-a.test:8443";
    transport.answer(origin, "POST", &path, 200, serde_json::json!({}));
    let killed = StrayReaper::kill(
        &table,
        &client,
        &key("nodea", 1),
        operation,
        sandbox,
        std::time::Duration::from_millis(1),
    )
    .await;
    assert!(killed);
    assert_eq!(transport.count(origin, "POST", &path), 1);
    let body = transport.last_body(origin, "POST", &path).unwrap();
    assert_eq!(body["mutation"]["tenant_id"], "t0a1b2c3");
    assert!(body["run"].is_null());

    // A node that answers no one is asked again, then the stray is left to its TTL.
    let unanswered = stray_sandbox(OperationId::new_create());
    let path = format!("/internal/v1/sandboxes/{unanswered}:kill");
    transport.answer(origin, "POST", &path, 503, serde_json::json!({}));
    let killed = StrayReaper::kill(
        &table,
        &client,
        &key("nodea", 1),
        operation,
        unanswered,
        std::time::Duration::from_millis(1),
    )
    .await;
    assert!(!killed);
    assert_eq!(
        transport.count(origin, "POST", &path),
        STRAY_KILL_ATTEMPTS as usize
    );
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
    assert!(killed, "its runs died with its incarnation");
    assert_eq!(
        transport.count(
            "https://node-a.test:8443",
            "POST",
            &format!("/internal/v1/sandboxes/{sandbox}:kill")
        ),
        0
    );
}
