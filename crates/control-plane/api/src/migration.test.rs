#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::OperationId;
use agentrun_internal_api::models as internal;
use serde_json::json;

use super::{restore_attempt, terminal, view_of};

fn operation(status: &str, result: serde_json::Value) -> internal::InternalOperationView {
    serde_json::from_value(json!({
        "operation_id": "0190f000aaaa7bbb8ccc000000000042",
        "tenant_id": "t0a1b2c3",
        "idempotency_key": "k",
        "request_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
        "sandbox_id": "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
        "kind": "migrate",
        "status": status,
        "phase": "finalizing",
        "revision": 2,
        "requested_completion": "migration_settled",
        "coordinator_plan": {
            "source_node": {"node_id": "node-a", "instance_uid": "0190f000aaaa7bbb8ccc000000000001"},
            "target_node": {"node_id": "node-b", "instance_uid": "0190f000aaaa7bbb8ccc000000000002"},
            "fork_source_request": null,
            "accepted_at": 1,
            "fork_network_authority": null,
            "template_prepare_request": null,
            "template_publish": null,
            "migration_on_timeout": "abort"
        },
        "artifact_stage": null,
        "artifact_progress": null,
        "sandbox_progress": null,
        "children": [],
        "result": result,
        "error": null,
        "deadline": 1000,
        "created_at": 1,
        "updated_at": 2
    }))
    .unwrap()
}

#[test]
fn a_failed_migration_names_its_reason_and_where_the_sandbox_is() {
    let view = view_of(&operation(
        "failed",
        json!({"reason": "no_target", "outcome": "running_on_source", "message": "none"}),
    ));
    assert_eq!(view.source_node_id.as_deref(), Some("node-a"));
    assert_eq!(view.target_node_id.as_deref(), Some("node-b"));
    assert_eq!(
        view.outcome,
        Some(internal::HandoffOutcome::RunningOnSource)
    );
    let error = view.error.unwrap();
    assert_eq!(error.reason, internal::MigrationReason::NoTarget);
    assert!(error.retryable, "no target is tried again");
    let aborted = view_of(&operation(
        "failed",
        json!({"reason": "aborted", "outcome": null, "message": "a"}),
    ));
    assert!(!aborted.error.unwrap().retryable, "an abort is final");
}

#[test]
fn a_completed_migration_names_its_target_and_stop() {
    let view = view_of(&operation(
        "completed",
        json!({
            "outcome": "running_on_target",
            "message": "moved",
            "target_node_id": "node-c",
            "stop": {"source_ms": 40, "after_commit_ms": 25}
        }),
    ));
    assert_eq!(view.target_node_id.as_deref(), Some("node-c"));
    assert_eq!(view.step, Some(internal::MigrationStep::Done));
    assert!(view.error.is_none());
    let stop = view.stop.unwrap();
    assert_eq!((stop.source_ms, stop.after_commit_ms), (Some(40), Some(25)));
    assert!(terminal(view.status));
}

#[test]
fn each_attempt_restores_under_an_operation_of_its_own() {
    let migration = OperationId::new_create();
    assert_ne!(restore_attempt(migration, 0), restore_attempt(migration, 1));
    assert_eq!(restore_attempt(migration, 2), restore_attempt(migration, 2));
}

#[test]
fn a_holder_is_named_by_the_peer_endpoint_its_incarnation_registered() {
    use agentrun_internal_api::models::{NodePeerEndpoint, NodeRegistrySnapshot};

    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let mut admissions = crate::nodes::NodeAdmissions::new();
    admissions.admit(
        agentrun_identity::NodeId::parse("nodea").unwrap(),
        instance,
        std::sync::Arc::from("control-token-a-0123456789"),
    );
    admissions.admit(
        agentrun_identity::NodeId::parse("nodeb").unwrap(),
        instance,
        std::sync::Arc::from("control-token-b-0123456789"),
    );
    let mut stated = crate::testkit::node_record("nodea", instance, "node0001", "node-a.test:8443");
    stated.peer = Some(NodePeerEndpoint {
        endpoint_id: "ab".repeat(32),
        direct_addresses: vec!["10.0.0.1:7443".to_owned()],
    });
    let silent = crate::testkit::node_record("nodeb", instance, "node0002", "node-b.test:8443");
    let table = crate::nodes::NodeTable::new();
    table.install(
        &NodeRegistrySnapshot {
            revision: 1,
            nodes: vec![stated, silent],
        },
        &admissions,
    );
    let view = table.view();
    let key = |node: &str| internal::NodeInstanceKey {
        node_id: node.to_owned(),
        instance_uid: instance,
    };
    let holder = super::peer_holder(&view, &key("nodea"));
    assert_eq!(holder.endpoint_id, "ab".repeat(32));
    assert_eq!(holder.direct_addresses, vec!["10.0.0.1:7443".to_owned()]);
    // A holder that stated no endpoint is named by its node: the target reads the origin.
    let holder = super::peer_holder(&view, &key("nodeb"));
    assert_eq!(holder.endpoint_id, "nodeb");
    assert!(holder.direct_addresses.is_empty());
    // Another incarnation of the node is not the one that stated the endpoint.
    let mut other = key("nodea");
    other.instance_uid = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(5));
    assert_eq!(super::peer_holder(&view, &other).endpoint_id, "nodea");
}

#[test]
fn a_checkpoint_only_its_peers_hold_restores_from_a_held_descriptor() {
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let holder = internal::NodeInstanceKey {
        node_id: "nodea".to_owned(),
        instance_uid: instance,
    };
    let root = "sha256:807fc2c0680a9e3b1c9f0427a58aa9e86d00740f3bdf714b5c1f97c31cea3e27";
    let record = internal::InternalArtifactRecord {
        artifact_id: "art1-t0a1b2c3-24ebb526ef4883f3aa2aa5435a50d02d".to_owned(),
        tenant_id: "t0a1b2c3".to_owned(),
        kind: internal::ArtifactKind::Snapshot,
        state: internal::ArtifactState::Sealed,
        manifest_digest: Some(format!("sha256:{}", "1".repeat(64))),
        compatibility_fingerprint: Some("fp".to_owned()),
        cpu_template: Some("T2".to_owned()),
        restore_format: Some(internal::RestoreFormat::default()),
        agent_wire: Some("1.0".to_owned()),
        boot_fingerprint: Some("boot".to_owned()),
        vcpus: Some(2),
        mem_mib: Some(256),
        disk_mib: Some(1024),
        held: Some(internal::PeerHeld::new(
            root.to_owned(),
            vec![holder.clone()],
        )),
        ..internal::InternalArtifactRecord::default()
    };
    let view = crate::nodes::NodeTable::new().view();
    let held = super::held_descriptor(&record, None, &view).unwrap();
    assert_eq!(held.artifact_id, record.artifact_id);
    assert_eq!(held.root, root);
    assert_eq!(held.mem_mib, 256);
    assert_eq!(held.holders.len(), 1);
    assert_eq!(held.holders[0].instance, holder);
    // A record that names no peers, or lacks what a restore checks, gives none.
    let unheld = internal::InternalArtifactRecord {
        held: None,
        ..record.clone()
    };
    assert!(super::held_descriptor(&unheld, None, &view).is_none());
    let partial = internal::InternalArtifactRecord {
        agent_wire: None,
        ..record
    };
    assert!(super::held_descriptor(&partial, None, &view).is_none());
}
