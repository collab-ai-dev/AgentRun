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
    let admissions = std::sync::Arc::new(admissions);
    table.set_admissions(std::sync::Arc::clone(&admissions));
    table.install(
        NodeRegistrySnapshot {
            revision: 1,
            nodes: vec![stated, silent],
        },
        crate::testkit::read_at(1),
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
fn a_handoff_s_target_is_a_holder_once_and_never_its_own_source() {
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let key = |node: &str| internal::NodeInstanceKey {
        node_id: node.to_owned(),
        instance_uid: instance,
    };
    let mut peers = internal::PeerHeld::new("root".to_owned(), vec![key("nodea")]);
    super::add_holder(&mut peers, &key("nodeb"));
    super::add_holder(&mut peers, &key("nodeb"));
    assert_eq!(peers.holders, [key("nodea"), key("nodeb")]);
    for n in 0..20 {
        super::add_holder(&mut peers, &key(&format!("more{n}")));
    }
    assert_eq!(peers.holders.len(), super::MOST_HOLDERS);

    let mut admissions = crate::nodes::NodeAdmissions::new();
    admissions.admit(
        agentrun_identity::NodeId::parse("nodeb").unwrap(),
        instance,
        std::sync::Arc::from("control-token-b-0123456789"),
    );
    let table = crate::nodes::NodeTable::new();
    let admissions = std::sync::Arc::new(admissions);
    table.set_admissions(std::sync::Arc::clone(&admissions));
    table.install(
        internal::NodeRegistrySnapshot {
            revision: 1,
            nodes: vec![crate::testkit::node_record(
                "nodeb",
                instance,
                "node0002",
                "node-b.test:8443",
            )],
        },
        crate::testkit::read_at(1),
    );
    let view = table.view();
    let target = view.nodes().next().unwrap();
    let named = |nodes: &[&str]| -> Vec<internal::PeerHolder> {
        nodes
            .iter()
            .map(|node| super::peer_holder(&view, &key(node)))
            .collect()
    };
    let mut holders = named(&["nodea", "nodeb", "nodec"]);
    super::leave_out_itself(&mut holders, target);
    let left: Vec<&str> = holders
        .iter()
        .map(|h| h.instance.node_id.as_str())
        .collect();
    assert_eq!(left, ["nodea", "nodec"]);
    // Itself alone stays: a closure names one holder at least.
    let mut alone = named(&["nodeb"]);
    super::leave_out_itself(&mut alone, target);
    assert_eq!(alone.len(), 1);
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

fn round(deadline_at: u64) -> internal::HandoffRoundRequest {
    internal::HandoffRoundRequest {
        migration_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(0x42)),
        sandbox_id: "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6".to_owned(),
        artifact_id: "artifact".to_owned(),
        round: 2,
        memory_chain: format!("sha256:{}", "ab".repeat(32)),
        deadline_at,
        rootfs_chain: None,
        rootfs_base: None,
    }
}

fn node_key(node: &str, uid: u128) -> internal::NodeInstanceKey {
    internal::NodeInstanceKey {
        node_id: node.to_owned(),
        instance_uid: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_f000_aaaa_7bbb_8ccc_0000_0000_0000 + uid,
        )),
    }
}

#[test]
fn only_the_source_of_a_migration_under_way_relays_its_rounds() {
    let running = operation("running", serde_json::Value::Null);
    let source = node_key("node-a", 1);
    let target = super::round_target(&running, &source, &round(5_000)).unwrap();
    assert_eq!(target, node_key("node-b", 2));
    // The target, or another incarnation of the source, is not the source.
    for caller in [node_key("node-b", 2), node_key("node-a", 9)] {
        assert!(super::round_target(&running, &caller, &round(5_000)).is_err());
    }
    // An ended migration takes no round.
    let ended = operation("completed", json!({"outcome": "running_on_target"}));
    assert!(super::round_target(&ended, &source, &round(5_000)).is_err());
    // A round of another sandbox is no round of this migration.
    let mut other = round(5_000);
    other.sandbox_id = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-00000000".to_owned();
    assert!(super::round_target(&running, &source, &other).is_err());
}

#[test]
fn a_round_s_fetch_names_the_source_and_waits_at_most_20_s() {
    let mut migration = operation("running", serde_json::Value::Null);
    migration.deadline = Some(1_000_000);
    let holder = internal::PeerHolder {
        instance: node_key("node-a", 1),
        endpoint_id: "ab".repeat(32),
        direct_addresses: vec!["10.0.0.1:7443".to_owned()],
    };
    let fetch = super::round_prefetch(&round(900_000), holder.clone(), &migration, 1_000).unwrap();
    assert_eq!(fetch.holders, vec![holder.clone()]);
    assert_eq!(fetch.deadline_at, 21_000);
    assert_eq!(fetch.memory_chain, round(0).memory_chain);
    // The nearer of the round's and the migration's deadlines bounds it.
    assert_eq!(
        super::round_prefetch(&round(5_000), holder.clone(), &migration, 1_000)
            .unwrap()
            .deadline_at,
        5_000
    );
    migration.deadline = Some(3_000);
    assert_eq!(
        super::round_prefetch(&round(900_000), holder.clone(), &migration, 1_000)
            .unwrap()
            .deadline_at,
        3_000
    );
    // A round past its deadline is not fetched.
    assert!(super::round_prefetch(&round(900), holder, &migration, 1_000).is_err());
}

fn answered(code: internal::InternalErrorCode, retryable: bool) -> crate::error::ApiError {
    crate::error::ApiError::Answered {
        peer: crate::error::Peer::Node("node-a".to_owned()),
        code,
        message: "refused".to_owned(),
        detail: None,
        retryable,
        retry_after: None,
        location: snafu::location!(),
    }
}

#[test]
fn a_target_that_cannot_hold_the_closure_ends_the_handoff_at_once_or_at_the_window_s_end() {
    use internal::InternalErrorCode as W;
    use std::time::Duration;
    let window = Duration::from_secs(5);
    let refused = |error: &crate::error::ApiError, secs| {
        super::hold_refused(error, Duration::from_secs(secs), window)
    };
    // Refused for good: never asked again.
    let unqualified = answered(W::UnsupportedCombination, false);
    assert!(refused(&unqualified, 0));
    // No holder gave it, or no answer: asked again until the stop's window is spent.
    let ungiven = answered(W::ArtifactUnavailable, true);
    let silent = crate::error::ApiError::Unreachable {
        peer: crate::error::Peer::Store,
        reason: "timed out".to_owned(),
        sent: true,
        location: snafu::location!(),
    };
    for error in [&ungiven, &silent] {
        assert!(!refused(error, 0), "{error}");
        assert!(!refused(error, 4), "{error}");
        assert!(refused(error, 5), "{error}");
    }
    // A stop that spent the window already leaves one try.
    assert!(super::hold_refused(
        &ungiven,
        Duration::ZERO,
        Duration::ZERO
    ));
}

#[test]
fn the_source_s_own_attempt_waits_out_a_retryable_unavailable_artifact_within_its_lease() {
    let recovery = internal::HandoffRecovery {
        source: node_key("node-a", 1),
        ..Default::default()
    };
    let attempt = |owner| internal::HandoffAttempt {
        owner,
        ..Default::default()
    };
    let unavailable = answered(internal::InternalErrorCode::ArtifactUnavailable, true);
    // The source builds the image of the chain its rounds sealed: it is asked again.
    assert!(super::source_waits(
        &recovery,
        &attempt(node_key("node-a", 1)),
        &unavailable
    ));
    // A target, or another incarnation of the source, is reverted for the next candidate.
    for owner in [node_key("node-b", 2), node_key("node-a", 9)] {
        assert!(!super::source_waits(
            &recovery,
            &attempt(owner),
            &unavailable
        ));
    }
    assert!(super::refused_for_good(&unavailable));
    // A refusal for good, or another code, reverts the source's attempt too.
    for error in [
        answered(internal::InternalErrorCode::ArtifactUnavailable, false),
        answered(internal::InternalErrorCode::CapacityUnavailable, true),
    ] {
        assert!(!super::source_waits(
            &recovery,
            &attempt(node_key("node-a", 1)),
            &error
        ));
    }
}
