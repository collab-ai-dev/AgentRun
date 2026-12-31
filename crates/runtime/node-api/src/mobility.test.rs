#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_error::ErrorExt as _;
use agentrun_internal_api::models as internal;
use serde_json::json;

use super::{HoldFlights, first_holder, handoff_plan, handoff_record};
use crate::error::NodeApiError;

fn plan(mode: serde_json::Value) -> internal::HandoffPlan {
    serde_json::from_value(json!({
        "migration_id": "0190f000aaaa7bbb8ccc000000000042",
        "target": {"node_id": "node-b", "instance_uid": "0190f000aaaa7bbb8ccc000000000002"},
        "restore_operation_id": "0190f000aaaa7bbb8ccc000000000043",
        "mode": mode,
        "restore_lease_secs": 120,
        "retry_attempts": 3,
        "retry_window_secs": 600,
        "restore_plan": {
            "operation_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000",
            "remote_memory": [],
            "rootfs": [],
            "network_authority": {"mandatory_epoch": 0},
            "archive_target": "object_storage"
        }
    }))
    .unwrap()
}

#[test]
fn a_plan_is_kept_unchanged_and_read_for_its_mode() {
    let running = plan(json!({"kind": "running", "stop_timeout_secs": 30}));
    let record = handoff_record(&running).unwrap();
    assert!(record.running);
    assert_eq!(record.stop_timeout_secs, 30);
    assert_eq!(record.migration, running.migration_id);
    assert_eq!(handoff_plan(&record).unwrap(), running, "carried unchanged");
    let paused = handoff_record(&plan(json!({"kind": "paused"}))).unwrap();
    assert!(!paused.running);
    assert_eq!(paused.stop_timeout_secs, 0);
}

#[test]
fn a_hold_imports_from_each_holder_that_states_a_peer_endpoint() {
    let held = |holders: serde_json::Value| -> internal::NodeArtifactHoldRequest {
        serde_json::from_value(json!({
            "migration_id": "0190f000aaaa7bbb8ccc000000000042",
            "sandbox_id": "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
            "tenancy": "1",
            "deadline_at": 2_000_000u64,
            "held": {
                "artifact_id": "art1-t0a1b2c3-b5242ef296b58fdea321790a087ae34b",
                "kind": "snapshot",
                "manifest_digest": format!("sha256:{}", "11".repeat(32)),
                "tenant_id": "t0a1b2c3",
                "compatibility_fingerprint": "f",
                "cpu_template": "T2",
                "restore_format": {"family": "firecracker-14", "revision": 1},
                "agent_wire": "1.0",
                "boot_fingerprint": "b",
                "vcpus": 1,
                "mem_mib": 256,
                "disk_mib": 64,
                "root": format!("sha256:{}", "22".repeat(32)),
                "holders": holders,
            }
        }))
        .unwrap()
    };
    let instance = json!({"node_id": "node-a", "instance_uid": "0190f000aaaa7bbb8ccc000000000002"});
    let request = held(json!([
        {"instance": instance, "endpoint_id": "node-a", "direct_addresses": []},
        {"instance": instance, "endpoint_id": "ab".repeat(32), "direct_addresses": ["10.0.0.1:7443"]},
        {"instance": instance, "endpoint_id": "cd".repeat(32), "direct_addresses": []},
    ]));
    let artifact = agentrun_identity::ArtifactId::parse(&request.held.artifact_id).unwrap();
    let imports = super::imports_of(&request, artifact, 1_000_000);
    assert_eq!(
        imports.len(),
        1,
        "only a stated endpoint with an address is dialed"
    );
    let import = &imports[0];
    assert_eq!(import.source.endpoint, "ab".repeat(32));
    assert_eq!(
        import.source.instance,
        "node-a/0190f000aaaa7bbb8ccc000000000002"
    );
    assert_eq!(import.deadline_unix_millis, 2_000_000);
    assert!(
        import.refusal(1_000_000).is_none(),
        "{:?}",
        import.refusal(1_000_000)
    );
    assert!(import.sole_source, "its busy answer is waited out");
    let two = held(json!([
        {"instance": instance, "endpoint_id": "ab".repeat(32), "direct_addresses": ["10.0.0.1:7443"]},
        {"instance": instance, "endpoint_id": "cd".repeat(32), "direct_addresses": ["10.0.0.2:7443"]},
    ]));
    let two = super::imports_of(&two, artifact, 1_000_000);
    assert_eq!(two.len(), 2);
    assert!(two.iter().all(|import| !import.sole_source));
    // No deadline named: 30 minutes at most.
    let mut open = request.clone();
    open.deadline_at = 0;
    assert_eq!(
        super::imports_of(&open, artifact, 1_000_000)[0].deadline_unix_millis,
        1_000_000 + super::IMPORT_MOST_MS
    );
}

#[test]
fn a_closure_no_holder_gives_is_refused_as_the_first_answer_a_retry_may_mend() {
    let busy = || {
        NodeApiError::refused(
            agentrun_error::InternalCode::ArtifactUnavailable,
            "the holder is busy",
        )
    };
    let undialed = || NodeApiError::unsupported("this node dials no peer");
    assert_eq!(first_holder([Ok(1)]).unwrap(), Some(1));
    assert_eq!(first_holder([Err(undialed()), Ok(2)]).unwrap(), Some(2));
    // A holder past the one that gave it is never asked.
    let asked = std::cell::Cell::new(0);
    let tries = [Some(3), Some(4)].into_iter().map(|given| {
        asked.set(asked.get() + 1);
        given.ok_or_else(busy)
    });
    assert_eq!(first_holder(tries).unwrap(), Some(3));
    assert_eq!(asked.get(), 1);

    let refused = first_holder::<u8>([Err(undialed()), Err(busy())]).unwrap_err();
    assert!(refused.is_retryable(), "{refused}");
    let refused = first_holder::<u8>([Err(busy()), Err(undialed())]).unwrap_err();
    assert!(refused.is_retryable(), "{refused}");
    let refused = first_holder::<u8>([Err(undialed())]).unwrap_err();
    assert!(!refused.is_retryable(), "{refused}");
    // No holder to dial is no refusal: the restore reads the origin.
    assert_eq!(first_holder::<u8>([]).unwrap(), None);
}

#[test]
fn holds_of_one_closure_take_turns_and_an_ended_turn_is_forgotten() {
    let flights = HoldFlights::default();
    let tenant = agentrun_identity::TenantId::parse("t0a1b2c3").unwrap();
    let one = agentrun_identity::ArtifactId::new_v7(false, tenant);
    let other = agentrun_identity::ArtifactId::new_v7(false, tenant);
    let first = flights.of(one);
    // A hold of the same closure sent again waits for the first; another closure does not.
    let again = flights.of(one);
    assert!(std::sync::Arc::ptr_eq(&first, &again));
    let turn = first.try_lock().unwrap();
    assert!(again.try_lock().is_err());
    assert!(flights.of(other).try_lock().is_ok());
    drop(turn);
    drop((first, again));
    // Every turn ended: the next hold of anything forgets them.
    let _ = flights.of(other);
    assert_eq!(flights.len(), 1);
}

#[test]
fn a_round_is_fetched_from_its_holders_that_state_a_peer_endpoint_within_20_s() {
    let artifact = agentrun_identity::ArtifactId::new_v7(
        false,
        agentrun_identity::TenantId::parse("t0a1b2c3").unwrap(),
    );
    let holder = |endpoint: &str, address: &str| internal::PeerHolder {
        instance: internal::NodeInstanceKey {
            node_id: "node-a".into(),
            instance_uid: agentrun_identity::Uuid::from_bytes([1; 16]),
        },
        endpoint_id: endpoint.to_owned(),
        direct_addresses: vec![address.to_owned()],
    };
    let chain = format!("sha256:{}", "cd".repeat(32));
    let mut request = internal::NodeArtifactPrefetchRequest {
        migration_id: agentrun_identity::Uuid::from_bytes([2; 16]),
        sandbox_id: "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6".into(),
        memory_chain: chain.clone(),
        holders: vec![
            holder("node-a", "10.0.0.1:7443"),
            holder(&"ab".repeat(32), "not an address"),
            holder(&"ab".repeat(32), "10.0.0.1:7443"),
        ],
        deadline_at: 1_000_000,
        rootfs_chain: Some(chain.clone()),
        rootfs_base: Some(internal::RootfsChainBase {
            layers: 2,
            image: chain.clone(),
            image_size: 1 << 30,
        }),
        rootfs_drive: Some(1),
    };
    let prefetch = super::prefetch_of(&request, artifact, 1_000).unwrap();
    assert_eq!(prefetch.holders.len(), 1);
    assert_eq!(prefetch.holders[0].endpoint, "ab".repeat(32));
    assert_eq!(prefetch.deadline_unix_millis, 21_000);
    assert_eq!(prefetch.memory_chain.to_string(), chain);
    assert_eq!(prefetch.rootfs_chain, Some(prefetch.memory_chain));
    let base = prefetch.rootfs_base.unwrap();
    assert_eq!((base.layers, base.size), (2, 1 << 30));
    assert_eq!(base.image.to_string(), chain);
    assert_eq!(prefetch.rootfs_drive, Some(1));
    // A round past its deadline, with no holder to dial, or naming no chain is refused.
    assert!(super::prefetch_of(&request, artifact, 1_000_000).is_err());
    request.holders.truncate(2);
    assert!(super::prefetch_of(&request, artifact, 1_000).is_err());
    request
        .holders
        .push(holder(&"ab".repeat(32), "10.0.0.1:7443"));
    request.memory_chain = "chain".into();
    assert!(super::prefetch_of(&request, artifact, 1_000).is_err());
}

/// The replica period has one schema, which every field that carries one names.
#[test]
fn the_shortest_replica_period_is_the_contract_s() {
    let taken = |secs: u64| {
        agentrun_internal_api::validate::validate("ReplicaPeriodSecs", &json!(secs))
            .unwrap()
            .is_ok()
    };
    assert!(taken(super::MIN_REPLICA_PERIOD_SECS));
    assert!(!taken(super::MIN_REPLICA_PERIOD_SECS - 1));
    let contract = include_str!("../../../../specs/openapi/internal.yaml");
    let fields: Vec<&str> = contract
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("replica_period_secs:"))
        .collect();
    assert!(fields.len() > 5, "{fields:?}");
    for field in fields {
        assert!(field.contains("/ReplicaPeriodSecs\""), "{field}");
    }
}

#[test]
fn a_closure_of_another_restore_format_is_refused_before_it_is_fetched() {
    let format = |family: &str, revision| internal::RestoreFormat::new(family.to_owned(), revision);
    let hardware = format("fc-v1/async+linux-6.18+versioned-14", 2);
    let pvm = format("fc-v1/async+linux-6.12-pvm+versioned-14", 2);
    crate::facts::inventory::check_format(&hardware, &hardware).unwrap();
    crate::facts::inventory::check_format(&hardware, &format(&hardware.family, 1)).unwrap();
    for saved in [&pvm, &format(&hardware.family, 3)] {
        let error = crate::facts::inventory::check_format(&hardware, saved).unwrap_err();
        assert!(
            error.to_string().contains("is not read by this node"),
            "{error}"
        );
    }
}
