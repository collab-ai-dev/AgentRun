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
        .place(PlaceRequest {
            operation: agentrun_identity::OperationId::new_create(),
            tenant: TenantId::parse("tenant01").unwrap(),
            arrival: agentrun_scheduling::UnixMs(0),
            not_after: agentrun_scheduling::UnixMs(1),
            request: agentrun_scheduling::ResourceVector::new(),
            meanings: Vec::new(),
            constraints: agentrun_scheduling::PlacementConstraints::default(),
            workload: Vec::new(),
            warm_key: None,
        })
        .await
        .unwrap_err();
    assert_eq!(
        why.reason,
        Reason::Unplaced(agentrun_scheduling::Unplaced::NoCapacity)
    );
    assert!(why.attempts.is_empty());
    assert!(!NoPlacement.is_ready());
}
