#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_internal_api::models as internal;
use serde_json::json;

use super::{images_of, terminal, view_of};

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

fn round(deadline_at: u64) -> internal::HandoffRoundRequest {
    internal::HandoffRoundRequest {
        migration_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(0x42)),
        sandbox_id: "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6".to_owned(),
        artifact_id: format!("art1-t0a1b2c3-{}", "7".repeat(32)),
        round: 2,
        memory_chain: format!("sha256:{}", "ab".repeat(32)),
        deadline_at,
        rootfs_chain: None,
        rootfs_base: None,
        rootfs_drive: None,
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
    // Nor is one that names what another tenant owns, or nothing at all.
    for artifact in [
        format!("art1-t0a1b2c4-{}", "7".repeat(32)),
        "artifact".to_owned(),
    ] {
        let mut foreign = round(5_000);
        foreign.artifact_id = artifact;
        assert!(super::round_target(&running, &source, &foreign).is_err());
    }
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

/// The target fetches what the guest reads while the guest still runs: an export that the sandbox
/// got after its start is among it.
#[test]
fn a_move_fetches_the_images_of_the_mounts_and_the_exports_once_each() {
    let export = |n: u8| internal::NodeExport {
        digest: format!("sha256:{n}"),
        size_bytes: u64::from(n),
        copy: Some(format!("copy-{n}")),
        ..internal::NodeExport::default()
    };
    let mount = internal::NodeToolkitMount {
        digest: "sha256:1".to_owned(),
        size_bytes: 1,
        ..internal::NodeToolkitMount::default()
    };
    let record = internal::NodeSandboxRecord {
        toolkit_mounts: Some(vec![mount]),
        exports: Some(vec![export(1), export(2)]),
        ..internal::NodeSandboxRecord::default()
    };
    let images = images_of(&record);
    let named: Vec<_> = images.iter().map(|i| (&*i.digest, i.size_bytes)).collect();
    assert_eq!(named, [("sha256:1", 1), ("sha256:2", 2)]);
    assert_eq!(images[1].copy.as_deref(), Some("copy-2"));
    assert!(images_of(&internal::NodeSandboxRecord::default()).is_empty());
}
