#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Bodies as the server and its callers send them. Each decodes into its model and encodes back
//! unchanged, so a field that is renamed, removed or read as another type fails here and not at
//! a caller of an older version.

use agentrun_api::models;
use agentrun_api::validate::Validated;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const ID: &str = "0190f1e2d3c47a5b8c6d00000001b13f";
const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n9x8y7w6";

/// Reads `body` as the boundary does and writes it again; then it takes one part after the other
/// away or gives it another type, and nothing of that may pass for the same body.
fn holds<T: Validated + DeserializeOwned + Serialize>(body: &Value) {
    let through = |body: &Value| -> Option<Value> {
        T::validate(body).ok()?;
        let read: T = serde_json::from_value(body.clone()).ok()?;
        Some(serde_json::to_value(read).unwrap())
    };
    let name = std::any::type_name::<T>();
    assert_eq!(through(body).as_ref(), Some(body), "{name}");
    for (field, value) in body.as_object().unwrap() {
        let mut other = body.clone();
        other[field] = match value {
            Value::Object(_) | Value::Array(_) => json!(1),
            // A null is a member that is not there yet: a text, a number or an object.
            _ => json!(["another type"]),
        };
        assert_eq!(through(&other), None, "{name}.{field} of another type");
        let mut renamed = body.clone();
        let members = renamed.as_object_mut().unwrap();
        let moved = members.remove(field).unwrap();
        members.insert(format!("{field}_2"), moved);
        assert_ne!(through(&renamed), Some(renamed), "{name}.{field} renamed");
    }
}

fn network() -> Value {
    json!({
        "egress_mode": "native", "adapter_profile_version": 1, "inspection": "http_tls_sni",
        "policy": {"restrictions": [{"policy_id": "web", "version": "v1"}]},
        "dns": {"servers": [{"address": "192.0.2.53", "port": 53}]}
    })
}

#[test]
fn what_a_caller_sends_is_read_whole() {
    let life = json!({
        "ttl_secs": 3_600, "on_expiry": "pause", "expiry_pause_kind": "memory",
        "auto_resume": true, "idle_timeout_secs": 600
    });
    holds::<models::CreateSandboxRequest>(&json!({
        "source": {"kind": "boot", "template": "t0a1b2c3/python@3", "vcpus": 2, "mem_mib": 1_024},
        "class": "best_effort", "env": {"HOME": "/root"}, "labels": {"team": "a"},
        "lifecycle": life, "network": network()
    }));
    holds::<models::CreateSandboxRequest>(&json!({
        "source": {
            "kind": "restore", "from": {"kind": "snapshot", "snapshot": format!("art1-t0a1b2c3-{ID}")},
            "template": "base", "remote_memory": ["device"], "root": ["assembled"]
        },
        "labels": {"team": "a"}
    }));
    holds::<models::PauseRequest>(&json!({
        "kind": "filesystem_only", "archive_after_secs": 60, "hook_timeout_ms": 5_000,
        "drop_page_cache": true
    }));
    holds::<models::IngressTicketRequest>(&json!({"port": 8_080, "ttl_secs": 300}));
    holds::<models::UpdateEnvironmentRequest>(&json!({
        "expected_epoch": ID, "expected_revision": 3, "mode": "patch",
        "env": {"TOKEN": "", "HOME": "/root"}, "remove": ["OLD"], "reader_gid": 1_000
    }));
    holds::<models::RestartApplicationRequest>(&json!({
        "expected_epoch": ID, "expected_revision": 3, "expected_generation": 7,
        "timeout_ms": 60_000
    }));
    holds::<models::WarmProfileRequest>(&json!({
        "source": {"kind": "restore", "template": "t0a1b2c3/python"}, "count": 4,
        "frozen_count": 2, "network": network()
    }));
}

#[test]
fn what_the_server_answers_is_read_whole() {
    let mut effective = network();
    effective["binding_revision"] = json!(2);
    effective["policy_digest"] = json!(format!("sha256:{}", "ab".repeat(32)));
    holds::<models::Sandbox>(&json!({
        "sandbox_id": SANDBOX, "tenant_id": "t0a1b2c3", "template": "t0a1b2c3/python@3",
        "tools_image": format!("sha256:{}", "cd".repeat(32)), "state": "running",
        "archived": false, "execution_id": ID, "backend": "firecracker", "cpu_template": "t2",
        "vcpus": 2, "mem_mib": 1_024, "disk_mib": 2_048, "vcpus_resize": null,
        "mem_resize": null, "class": "best_effort",
        "limits": {
            "disk": {"bytes_per_sec": 104_857_600, "operations_per_sec": 2_000, "burst_secs": 1}
        },
        "labels": {"team": "a"},
        "effective_lifecycle": {"ttl_secs": 3_600, "on_expiry": "kill", "auto_resume": true},
        "effective_network": effective, "pause_kind": null, "resume_mode": null,
        "checkpoint_artifact_id": null, "survives_node_failure": false,
        "served_from": "snapshot", "connect_ticket": "v1.ticket",
        "ticket_expires_at": 1_760_000_300_000_i64, "created_at_ms": 1_760_000_000_000_i64,
        "updated_at_ms": 1_760_000_000_001_i64, "expires_at_ms": 1_760_003_600_000_i64
    }));
    let failed = json!({
        "code": "quota_exceeded", "message": "the tenant's sandboxes are at their most",
        "retryable": true, "request_id": ID, "sandbox_ids": [SANDBOX], "retry_after_ms": 1_000
    });
    holds::<models::ErrorBody>(&failed);
    holds::<models::Operation>(&json!({
        "operation_id": ID, "kind": "pause", "state": "failed", "revision": 3,
        "resource": {"kind": "sandbox", "id": SANDBOX}, "result": null, "error": failed,
        "created_at_ms": 1_760_000_000_000_i64, "updated_at_ms": 1_760_000_000_001_i64
    }));
    holds::<models::IngressTicket>(&json!({
        "ticket": "v1.ticket", "expires_at_ms": 1_760_000_300_000_i64,
        "url": "https://8080-ar1.ingress.example.test/"
    }));
    holds::<models::EnvironmentStatus>(&json!({
        "epoch": ID, "revision": 4, "names": ["HOME", "TOKEN"], "agent_applied": true,
        "file_applied": true, "envd_applied": false, "operation_id": ID,
        "failure": "the daemon did not answer", "reader_gid": 1_000
    }));
    holds::<models::ApplicationStatus>(&json!({
        "generation": 8, "phase": "ready", "environment_epoch": ID, "environment_revision": 4,
        "execution_id": 12, "failure": "none", "operation_id": ID
    }));
    holds::<models::WarmProfile>(&json!({
        "profile_id": "web-1",
        "source": {"kind": "boot", "template": "t0a1b2c3/python@3", "vcpus": 2}, "count": 4,
        "frozen_count": 2, "network": network(), "ready": 3, "creating": 1, "frozen_ready": 2,
        "frozen_creating": 0,
        "last_failure": {
            "reason": "create_failed", "message": "no node", "at": 1_760_000_000_000_i64
        },
        "created_at_ms": 1_760_000_000_000_i64, "updated_at_ms": 1_760_000_000_001_i64
    }));
}
