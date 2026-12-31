//! The generated models against the operation schema they were generated from: every tag of
//! every union and every value of every enumeration, in the schema's order; every pattern
//! compiles; and payloads the schema accepts decode, encode canonically and decode back.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_guest_wire::operations::{
    self, AgentRequest, AgentResponse, ExecRequest, GuestFrame, HostFrame, validate,
};
use agentrun_guest_wire::{canonical_json, decode_checked, decode_control_json};
use serde_json::{Value, json};

fn schema() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../specs/json/agent-operations.schema.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn tags(schema: &Value, union: &str, tag: &str) -> Vec<String> {
    schema["$defs"][union]["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| {
            member["properties"][tag]["const"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

#[test]
fn every_union_tag_is_a_variant_in_the_schema_s_order() {
    let schema = schema();
    assert_eq!(tags(&schema, "HostFrame", "op"), HostFrame::OPS);
    assert_eq!(tags(&schema, "GuestFrame", "op"), GuestFrame::OPS);
    assert_eq!(
        tags(&schema, "AgentRequest", "operation"),
        AgentRequest::OPERATIONS
    );
    assert_eq!(
        tags(&schema, "AgentResponse", "operation"),
        AgentResponse::OPERATIONS
    );
}

#[test]
fn every_enumeration_is_the_schema_s() {
    let schema = schema();
    let defs = schema["$defs"].as_object().unwrap();
    let mut checked = 0;
    for (name, values) in validate::ENUMERATIONS {
        let want: Vec<&str> = defs[*name]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(&want, values, "{name}");
        checked += 1;
    }
    assert!(checked >= 30);
    assert_eq!(
        operations::ReclaimStep::ALL.map(operations::ReclaimStep::as_str),
        [
            "sync",
            "drop_caches",
            "compact_memory",
            "fstrim",
            "stop_reclaim"
        ]
    );
    assert_eq!(validate::NAMES.len(), defs.len());
    assert!(validate::patterns_compile());
}

/// Decodes `value` as a host frame through the schema check, encodes it canonically and decodes
/// it again.
fn host_round_trip(value: Value) -> HostFrame {
    let json = serde_json::to_vec(&value).unwrap();
    let frame: HostFrame = decode_control_json(&json).unwrap();
    let canonical = canonical_json(&frame).unwrap();
    let again: HostFrame = decode_control_json(&canonical).unwrap();
    assert_eq!(again, frame);
    assert_eq!(serde_json::from_slice::<Value>(&canonical).unwrap(), value);
    frame
}

fn request(operation: &str, payload: Option<Value>) -> Value {
    let mut request = json!({"operation": operation});
    if let Some(payload) = payload {
        request["payload"] = payload;
    }
    json!({"op": "request", "request_id": 5, "idempotency_key": "k", "request": request})
}

#[test]
fn payloads_the_schema_accepts_round_trip() {
    let samples = [
        request(
            "execute",
            Some(json!({
                "argv": ["sh", "-c", "echo ok"],
                "env": {"A": "b"},
                "cwd": "/root",
                "run_as": {"kind": "user", "name": "1000"},
                "confinement": {"kind": "sandbox", "network": "private", "timeout_ms": 1000, "workspace_id": "w-1"},
                "name": "app",
                "supervision": {"liveness": {"probe": {"kind": "http", "port": 8080, "path": "/health"},
                    "period_ms": 1000, "timeout_ms": 100, "failure_threshold": 3}, "restart": "on_failure"},
                "oom_score_adj": -900
            })),
        ),
        request(
            "create_session",
            Some(
                json!({"argv": ["bash"], "kind": "pty", "rows": 24, "columns": 80,
                "run_as": {"kind": "root"}, "confinement": {"kind": "none"}}),
            ),
        ),
        request(
            "open_transfer",
            Some(
                json!({"path": "/tmp/f", "direction": {"kind": "download", "offset": 0, "window": 1048576}}),
            ),
        ),
        request(
            "open_transfer",
            Some(
                json!({"path": "/tmp/f", "direction": {"kind": "upload", "commit": "atomic", "mode": 420},
                "digest": "sha256"}),
            ),
        ),
        request(
            "mount_filesystems",
            Some(json!({"generation": 3, "mode": "coldplug",
                "mounts": [{"mount_point": "/mnt/data", "read_only": true, "tag": "data-1"}]})),
        ),
        request(
            "set_hooks",
            Some(
                json!({"env": {}, "before_checkpoint": {"action": {"kind": "exec", "argv": ["sync"]},
                "mode": "sync", "on_failure": "abort", "timeout_ms": 1000}}),
            ),
        ),
        request(
            "service_resume",
            Some(
                json!({"instance_id": "i", "sandbox_id": "s", "tenancy": 1, "generation": 2,
                "restore_id": "0a".repeat(16), "wall_clock_unix_nanos": 3, "network": null,
                "entropy": "0f".repeat(32)}),
            ),
        ),
        request("get_metrics", None),
        request(
            "resize_pty",
            Some(json!({"session_id": 2, "request": {"columns": 1, "rows": 65535}})),
        ),
        json!({"op": "kill_execution", "execution_id": 4, "grace_ms": 60000}),
        json!({"op": "execution_input", "execution_id": 4, "offset": 3, "data": "YWJj", "eof": true}),
    ];
    for sample in samples {
        host_round_trip(sample);
    }
    let HostFrame::Request(frame) = host_round_trip(request(
        "service_resume",
        Some(
            json!({"instance_id": "i", "sandbox_id": "s", "tenancy": 1, "generation": 2,
            "restore_id": "0a".repeat(16), "wall_clock_unix_nanos": 3, "network": null,
                "entropy": "0f".repeat(32)}),
        ),
    )) else {
        panic!("a request");
    };
    let AgentRequest::ServiceResume(resume) = frame.request else {
        panic!("a resume");
    };
    assert!(resume.network.is_none(), "a nullable field holds null");
}

#[test]
fn what_the_schema_refuses_is_refused() {
    let refused = [
        request(
            "execute",
            Some(json!({"argv": ["sh"], "run_as": {"kind": "admin"}})),
        ),
        request(
            "execute",
            Some(json!({"argv": ["sh"], "confinement": {"kind": "none", "x": 1}})),
        ),
        request(
            "create_session",
            Some(json!({"argv": ["bash"], "kind": "pty", "rows": 0})),
        ),
        request(
            "mount_filesystems",
            Some(json!({"generation": 3, "mode": "coldplug",
                "mounts": [{"mount_point": "/mnt/data", "read_only": true, "tag": ".."}]})),
        ),
        request(
            "service_resume",
            Some(
                json!({"instance_id": "i", "sandbox_id": "s", "tenancy": 1, "generation": 2,
                "restore_id": "0a".repeat(16), "wall_clock_unix_nanos": 3,
                "entropy": "0f".repeat(32)}),
            ),
        ),
        request("get_metrics", Some(json!({}))),
        json!({"op": "kill_execution", "execution_id": 4, "grace_ms": null}),
        json!({"op": "execution_input", "execution_id": -1}),
    ];
    for value in refused {
        let json = serde_json::to_vec(&value).unwrap();
        assert!(decode_control_json::<HostFrame>(&json).is_err(), "{value}");
    }
    assert!(decode_checked::<ExecRequest>(json!({"argv": ["sh"], "name": ""})).is_err());
}

#[test]
fn every_guest_frame_round_trips() {
    let samples = [
        json!({"op": "ready", "boot": {"agent_start_uptime_us": 1, "ready_uptime_us": 2},
            "rootfs": {"transport": "block", "device": "vda", "source": "/dev/vda", "filesystem": "ext4",
                "read_only": false, "dax": false,
                "lower": {"device": "vdb", "devices": ["vdc"], "filesystem": "erofs", "read_only": true, "dax": false}},
            "exchange": {"hello_us": 3, "ready_us": 4}, "restored": "m", "vm_generation_device": true,
            "hooks": {"before_checkpoint": true}}),
        json!({"op": "exit", "result": {"execution_id": 1, "exit_code": 4294967295u64, "oom_killed": true}}),
        json!({"op": "session_exit", "session_id": 1, "exit_code": -9}),
        json!({"op": "input_refused", "execution_id": 1, "accepted": 4096}),
        json!({"op": "transfer_ended", "transfer_id": 2, "result": {"bytes": 5, "sha256": "0".repeat(64)}}),
        json!({"op": "transfer_failed", "transfer_id": 2,
            "error": {"code": "conflict", "message": "m", "retryable": false}}),
        json!({"op": "file_watch_event", "event": {"kind": "created", "path": "/a", "watch_id": 1}}),
        json!({"op": "response", "request_id": 1, "response": {"operation": "exec_accepted",
            "payload": {"started": true, "execution_id": 7}}}),
        json!({"op": "stdout", "execution_id": 1, "offset": 0, "data": "YQ=="}),
    ];
    for value in samples {
        let json = serde_json::to_vec(&value).unwrap();
        let frame: GuestFrame = decode_control_json(&json).unwrap();
        let canonical = canonical_json(&frame).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&canonical).unwrap(), value);
    }
    let bad = json!({"op": "exit", "result": {"execution_id": 0, "exit_code": 0}});
    assert!(decode_control_json::<GuestFrame>(&serde_json::to_vec(&bad).unwrap()).is_err());
}

/// The agent acts on a resume as root, before anything else of its guest runs: each of its values
/// has its form when it is decoded.
#[test]
fn a_malformed_binding_is_refused_as_it_is_decoded() {
    let resume = |change: &dyn Fn(&mut Value)| {
        let mut payload = json!({
            "instance_id": "vm-1", "sandbox_id": "sbx", "tenancy": 0, "generation": 1,
            "restore_id": "0a".repeat(16), "wall_clock_unix_nanos": 1, "network": null,
            "entropy": "0f".repeat(32),
        });
        change(&mut payload);
        let frame = serde_json::to_vec(&request("service_resume", Some(payload))).unwrap();
        decode_control_json::<HostFrame>(&frame)
    };
    resume(&|_| {}).unwrap();
    let changes: [(&str, Value); 14] = [
        ("instance_id", json!("")),
        ("instance_id", json!("bad\0id")),
        ("instance_id", json!("a".repeat(129))),
        ("sandbox_id", json!("")),
        ("sandbox_id", json!("a b")),
        ("generation", json!(0)),
        ("wall_clock_unix_nanos", json!(0)),
        ("restore_id", json!("")),
        ("restore_id", json!("0A".repeat(16))),
        ("restore_id", json!("0a".repeat(15))),
        ("entropy", json!("")),
        ("entropy", json!("0F".repeat(32))),
        ("entropy", json!("0f".repeat(33))),
        ("entropy", json!("zz".repeat(32))),
    ];
    for (name, value) in changes {
        let refused = resume(&|payload| payload[name] = value.clone());
        assert!(refused.is_err(), "{name} = {value}");
    }
}
