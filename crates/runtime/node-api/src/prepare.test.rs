#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{
    ArtifactId, ArtifactPurpose, InstanceId, NodeTag, OperationId, SandboxId, TenantId, Uuid,
};
use agentrun_internal_api::models as internal;
use serde_json::json;

use super::{BUILDS_AT_ONCE, StartupBuilds, check_class, order_of};
use crate::error::NodeApiError;

fn tenant() -> TenantId {
    TenantId::from_value(77).unwrap()
}

fn node() -> (InstanceId, NodeTag) {
    (
        InstanceId::from_uuid(Uuid::now_v7()),
        NodeTag::from_value(3).unwrap(),
    )
}

fn request(
    operation: Uuid,
    sandbox: &SandboxId,
    artifact: &ArtifactId,
    start: serde_json::Value,
) -> internal::NodeTemplatePrepareRequest {
    serde_json::from_value(json!({
        "mutation": {
            "request_id": Uuid::now_v7(),
            "tenant_id": tenant().as_str(),
            "operation_id": operation,
            "operation_digest": format!("sha256:{}", "a".repeat(64)),
        },
        "sandbox_id": sandbox.to_string(),
        "workload": {
            "tenant_id": tenant().as_str(),
            "start": start,
            "budget_ms": 5_000,
            "effective_lifecycle": {"ttl_secs": 60, "on_expiry": "kill", "idle_timeout_secs": 0},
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
            "remote_memory": [],
            "rootfs": [],
            "archive_target": "none"
        },
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 0},
        "artifact_id": artifact.to_string(),
        "class": null
    }))
    .unwrap()
}

fn boot() -> serde_json::Value {
    json!({"kind": "boot_configured", "template_ref": "t0a1b2c3/base:1"})
}

#[test]
fn a_build_boots_the_sandbox_its_operation_derives_into_the_owners_checkpoint() {
    let (instance, tag) = node();
    let operation = Uuid::now_v7();
    let op = OperationId::from_uuid(operation);
    let sandbox = SandboxId::create_attempt(tenant(), op, instance, tag);
    let artifact =
        ArtifactId::of_operation(false, tenant(), op, ArtifactPurpose::StartupCheckpoint);
    let order = order_of(
        &request(operation, &sandbox, &artifact, boot()),
        instance,
        tag,
    )
    .unwrap();
    assert_eq!(order.sandbox, sandbox);
    assert_eq!(order.operation, op);
    assert_eq!(order.artifact, artifact);

    // Another node's sandbox, another tenant's checkpoint, and a stock build are refused.
    let (other, _) = node();
    let elsewhere = SandboxId::create_attempt(tenant(), op, other, tag);
    assert!(matches!(
        order_of(
            &request(operation, &elsewhere, &artifact, boot()),
            instance,
            tag
        ),
        Err(NodeApiError::Invalid { .. })
    ));
    let foreign = ArtifactId::of_operation(
        false,
        TenantId::from_value(78).unwrap(),
        op,
        ArtifactPurpose::StartupCheckpoint,
    );
    assert!(matches!(
        order_of(
            &request(operation, &sandbox, &foreign, boot()),
            instance,
            tag
        ),
        Err(NodeApiError::Invalid { .. })
    ));
    let stock = json!({
        "kind": "boot_configured",
        "template_ref": "t0a1b2c3/base:1",
        "warm": {"key": "k", "frozen": false}
    });
    if let Ok(stock) = serde_json::from_value::<internal::NodeStart>(stock) {
        let mut asked = request(operation, &sandbox, &artifact, boot());
        asked.workload.start = stock;
        assert!(order_of(&asked, instance, tag).is_err());
    }
    let restore = json!({
        "kind": "restore_startup_local",
        "template_ref": "t0a1b2c3/base:1"
    });
    let mut asked = request(operation, &sandbox, &artifact, boot());
    asked.workload.start = serde_json::from_value(restore).unwrap();
    assert!(order_of(&asked, instance, tag).is_err());
}

#[test]
fn a_build_is_answered_from_memory_while_it_runs_and_once_it_ended() {
    let builds = StartupBuilds::new();
    let operation = Uuid::now_v7();
    assert!(builds.disposition(operation).is_none());
    assert!(builds.admit(operation).unwrap());
    assert!(!builds.admit(operation).unwrap(), "one build an operation");
    let running = builds.disposition(operation).unwrap();
    assert_eq!(running.disposition, internal::Disposition::Indeterminate);
    assert_eq!(running.phase, internal::NodeOperationPhase::Checkpointing);
    let execution = Uuid::now_v7();
    let sealed = internal::NodeForkSourceSealed {
        sandbox_id: "s".to_owned(),
        execution_id: execution,
        ..internal::NodeForkSourceSealed::default()
    };
    builds.end(operation, Ok(sealed.clone()));
    let applied = builds.disposition(operation).unwrap();
    assert_eq!(applied.disposition, internal::Disposition::Applied);
    assert_eq!(applied.phase, internal::NodeOperationPhase::Applied);
    assert_eq!(applied.fork_source_sealed, Some(sealed));
    assert_eq!(applied.execution_id, Some(execution));
}

#[test]
fn a_failed_build_answers_its_error_and_its_retryability() {
    let builds = StartupBuilds::new();
    let operation = Uuid::now_v7();
    builds.admit(operation).unwrap();
    builds.end(
        operation,
        Err(NodeApiError::refused(
            agentrun_error::InternalCode::ArtifactUnavailable,
            "the fill stalled",
        )),
    );
    let failed = builds.disposition(operation).unwrap();
    assert_eq!(failed.disposition, internal::Disposition::NotApplied);
    assert_eq!(failed.phase, internal::NodeOperationPhase::Failed);
    let error = failed.error.unwrap();
    assert_eq!(error.code, internal::InternalErrorCode::ArtifactUnavailable);
    assert!(error.retryable);
}

#[test]
fn builds_past_the_bound_are_refused_retryable() {
    let builds = StartupBuilds::new();
    for _ in 0..BUILDS_AT_ONCE {
        assert!(builds.admit(Uuid::now_v7()).unwrap());
    }
    let refused = builds.admit(Uuid::now_v7()).unwrap_err();
    assert!(
        agentrun_error::ErrorExt::is_retryable(&refused),
        "{refused}"
    );
}

#[test]
fn a_build_of_another_class_than_the_node_s_is_refused() {
    let format = |revision, virt| internal::RestoreFormat {
        family: "fc".to_owned(),
        revision,
        virt,
        guest_link: None,
    };
    let asked = |restore_format, cpu_template: &str| internal::NodeClass {
        restore_format,
        cpu_template: cpu_template.to_owned(),
    };
    let ours = format(2, Some(internal::Virt::Hardware));
    let check = |asked: Option<&internal::NodeClass>| check_class(asked, &ours, "t2").is_ok();
    assert!(check(None));
    assert!(check(Some(&asked(ours.clone(), "t2"))));
    assert!(check(Some(&asked(format(2, None), "t2"))), "of any kind");
    for other in [
        asked(ours.clone(), "t3"),
        asked(format(1, None), "t2"),
        asked(format(2, Some(internal::Virt::Pvm)), "t2"),
        internal::NodeClass {
            restore_format: internal::RestoreFormat {
                family: "ch".to_owned(),
                ..ours.clone()
            },
            cpu_template: "t2".to_owned(),
        },
    ] {
        assert!(!check(Some(&other)), "{other:?}");
    }
    let refused = check_class(Some(&asked(ours.clone(), "t2")), &ours, "t3").unwrap_err();
    assert_eq!(
        agentrun_error::ErrorExt::status_code(&refused),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::NodeInfeasible)
    );
}
