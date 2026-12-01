#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{InstanceId, NodeTag, TenantId, Uuid};
use serde_json::{Value, json};

use super::*;

fn tenant() -> TenantId {
    TenantId::from_value(77).unwrap()
}

fn workload(edit: impl FnOnce(&mut Value)) -> internal::NodeWorkload {
    let mut value = json!({
        "tenant_id": tenant().as_str(),
        "start": {"kind": "boot_configured", "template_ref": "t0a1b2c3/base:1", "vcpus_max": 4},
        "budget_ms": 5_000,
        "effective_lifecycle": {"ttl_secs": 60, "on_expiry": "pause", "expiry_pause_kind": "memory", "idle_timeout_secs": 30},
        "network": {
            "egress_mode": "native",
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []}
        },
        "labels": {"a": "b"},
        "class": "best_effort",
        "limits": {"disk": null, "egress": null},
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "archive_target": "none"
    });
    edit(&mut value);
    serde_json::from_value(value).unwrap()
}

fn attempt() -> Attempt {
    Attempt {
        sandbox: SandboxId::standalone_create(tenant(), NodeTag::from_value(1).unwrap()),
        placement_operation_id: None,
        target_instance: Some(InstanceId::from_uuid(Uuid::now_v7())),
        not_after_ms: None,
        digest: SemanticDigest::of_bytes(b"x"),
    }
}

fn resources() -> internal::ResourceRequest {
    internal::ResourceRequest {
        vcpus: 2,
        mem_mib: 1_024,
        disk_mib: 2_048,
    }
}

const MAX: Duration = Duration::from_secs(60);

#[test]
fn a_configured_boot_becomes_the_engine_s_create() {
    let create = workload_create(&workload(|_| {}), Some(&resources()), attempt(), MAX).unwrap();
    assert_eq!(
        create.source,
        StartSource::Template {
            reference: "t0a1b2c3/base:1".to_owned()
        }
    );
    assert_eq!(create.size, Some(Size::new(2, 1_024).unwrap()));
    assert_eq!(create.disk_mib, Some(2_048));
    assert_eq!(create.vcpus_resize, Some(VcpusResize::new(4).unwrap()));
    assert_eq!(create.class, SandboxClass::BestEffort);
    assert_eq!(create.budget, Duration::from_millis(5_000));
    assert_eq!(create.lifecycle.on_expiry, ExpiryAction::Pause);
    assert_eq!(
        create.lifecycle.expiry_pause_kind.as_deref(),
        Some("memory")
    );
    assert_eq!(create.lifecycle.idle_timeout_secs, Some(30));
    assert_eq!(create.labels.get("a").map(String::as_str), Some("b"));
}

#[test]
fn what_the_engine_does_not_run_is_unsupported_and_a_bad_field_invalid() {
    let unsupported = |edit: fn(&mut Value)| {
        let error =
            workload_create(&workload(edit), Some(&resources()), attempt(), MAX).unwrap_err();
        assert!(matches!(error, NodeApiError::Unsupported { .. }), "{error}");
    };
    unsupported(|w| w["restart_application"] = json!(true));
    unsupported(|w| w["replica_period_secs"] = json!(60));
    unsupported(|w| w["archive_after_secs"] = json!(60));
    unsupported(|w| w["env"] = json!({"A": "1"}));
    unsupported(|w| w["network"]["required_capabilities"] = json!(["dns"]));
    unsupported(|w| w["rootfs"] = json!(["served"]));
    unsupported(|w| w["start"]["export_path"] = json!("/out"));
    unsupported(|w| w["start"] = json!({"kind": "restore_startup_local", "template_ref": "x"}));
    let invalid = |edit: fn(&mut Value)| {
        let error =
            workload_create(&workload(edit), Some(&resources()), attempt(), MAX).unwrap_err();
        assert!(
            matches!(
                error,
                NodeApiError::Invalid { .. } | NodeApiError::Domain { .. }
            ),
            "{error}"
        );
    };
    invalid(|w| w["tenant_id"] = json!("zzzzzzzz"));
    invalid(|w| w["budget_ms"] = json!(120_000));
}

#[test]
fn a_restore_names_the_descriptor_s_artifact_and_keeps_its_saved_size() {
    let artifact = "art1-t0a1b2c3-0123456789abcdef0123456789abcdef";
    let descriptor: internal::AuthorizedArtifactDescriptor = serde_json::from_value(json!({
        "kind": "sealed",
        "sealed": {
            "artifact_id": artifact,
            "tenant_id": tenant().as_str(),
            "compatibility_fingerprint": "f",
            "cpu_template": "t2",
            "restore_format": {"family": "firecracker", "revision": 1},
            "agent_wire": "1.0",
            "memory_base": null,
            "boot_fingerprint": format!("sha256:{}", "b".repeat(64)),
            "origin": {"node_id": "n", "instance_uid": agentrun_identity::Uuid::now_v7()},
            "operation_id": agentrun_identity::Uuid::now_v7(),
        },
        "committed": null,
        "ready": null,
    }))
    .unwrap();
    assert_eq!(
        descriptor_artifact(&descriptor).unwrap().to_string(),
        artifact
    );
    let empty: internal::AuthorizedArtifactDescriptor = serde_json::from_value(json!({
        "kind": "sealed", "sealed": null, "committed": null, "ready": null,
    }))
    .unwrap();
    assert!(descriptor_artifact(&empty).is_err());
    let restore = workload(|w| {
        w["start"] = json!({
            "kind": "restore_snapshot_configured",
            "template_ref": "t0a1b2c3/base:1",
            "source": serde_json::to_value(&descriptor).unwrap(),
        });
    });
    let create = workload_create(&restore, Some(&resources()), attempt(), MAX).unwrap();
    assert!(matches!(create.source, StartSource::Checkpoint { .. }));
    assert_eq!(create.size, None);
    assert_eq!(create.disk_mib, None);
}

#[test]
fn a_public_create_takes_its_size_whole_or_not_at_all() {
    let request =
        |value: Value| -> public::CreateSandboxRequest { serde_json::from_value(value).unwrap() };
    let sandbox = attempt().sandbox;
    let digest = SemanticDigest::of_bytes(b"d");
    let boot =
        request(json!({"source": {"kind": "boot", "template": "t", "vcpus": 2, "mem_mib": 512}}));
    let create = public_create(&boot, sandbox, digest, MAX).unwrap();
    assert_eq!(create.size, Some(Size::new(2, 512).unwrap()));
    assert_eq!(create.lifecycle, LifecyclePolicy::default());
    let half = request(json!({"source": {"kind": "boot", "template": "t", "vcpus": 2}}));
    assert!(matches!(
        public_create(&half, sandbox, digest, MAX),
        Err(NodeApiError::Invalid { .. })
    ));
    let startup = request(
        json!({"source": {"kind": "restore", "template": "t", "from": {"kind": "startup"}}}),
    );
    assert!(matches!(
        public_create(&startup, sandbox, digest, MAX),
        Err(NodeApiError::Unsupported { .. })
    ));
    let limited = request(
        json!({"source": {"kind": "boot", "template": "t"}, "limits": {"egress": {"bytes_per_sec": 1}}}),
    );
    assert!(matches!(
        public_create(&limited, sandbox, digest, MAX),
        Err(NodeApiError::Unsupported { .. })
    ));
    let digest_one = digest_of("x", &json!({"b": 1, "a": null})).unwrap();
    let digest_two = digest_of("x", &json!({"b": 1})).unwrap();
    assert_eq!(
        digest_one, digest_two,
        "an absent member and a null one are the same request"
    );
}
