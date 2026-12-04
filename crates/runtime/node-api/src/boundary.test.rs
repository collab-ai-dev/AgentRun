#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_internal_api::models as internal;
use serde_json::json;

use super::*;

fn workload() -> serde_json::Value {
    json!({
        "tenant_id": "t0a1b2c3",
        "start": {"kind": "boot_configured", "template_ref": "t0a1b2c3/base:1"},
        "budget_ms": 5_000,
        "effective_lifecycle": {"ttl_secs": null, "on_expiry": "kill", "auto_resume": true},
        "network": {
            "egress_mode": "native",
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []}
        },
        "labels": {},
        "class": "latency_sensitive",
        "limits": {"disk": null, "egress": {"bytes_per_sec": null, "operations_per_sec": 10, "burst_secs": 1}},
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "archive_target": "none"
    })
}

#[test]
fn a_canonical_workload_decodes_without_its_nulls() {
    let plain: internal::NodeWorkload =
        internal(&serde_json::to_vec(&workload()).unwrap()).unwrap();
    let canonical = agentrun_identity::canon(&workload()).unwrap();
    assert!(
        !String::from_utf8_lossy(&canonical).contains("null"),
        "the canonical form leaves out every null"
    );
    let decoded: internal::NodeWorkload = internal(&canonical).unwrap();
    assert_eq!(decoded, plain, "absent and null are one value");
    assert!(decoded.effective_lifecycle.ttl_secs.is_none());
    assert!(decoded.limits.disk.is_none());
    let egress = decoded.limits.egress.unwrap();
    assert!(egress.bytes_per_sec.is_none());
    assert_eq!(egress.operations_per_sec, Some(10));
}

#[test]
fn a_workload_missing_a_member_that_is_never_null_is_refused() {
    let mut body = workload();
    body.as_object_mut().unwrap().remove("class");
    let error =
        internal::<internal::NodeWorkload>(&serde_json::to_vec(&body).unwrap()).unwrap_err();
    assert!(matches!(error, NodeApiError::Body { .. }), "{error:?}");
    let error = internal::<internal::NodeWorkload>(b"not json").unwrap_err();
    assert!(matches!(error, NodeApiError::Body { .. }), "{error:?}");
}

#[test]
fn a_public_body_is_checked_against_its_schema() {
    let pause: agentrun_api::models::PauseRequest = public(b"", true).unwrap();
    assert!(pause.kind.is_none());
    assert!(public::<agentrun_api::models::PauseRequest>(b"", false).is_err());
    assert!(public::<agentrun_api::models::PauseRequest>(br#"{"kind":"nap"}"#, true).is_err());
    assert!(public::<agentrun_api::models::PauseRequest>(br#"{"extra":1}"#, true).is_err());
}
