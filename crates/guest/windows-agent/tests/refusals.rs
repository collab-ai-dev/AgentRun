//! Every operation the Windows profile does not run is refused before anything starts.

#![allow(clippy::unwrap_used, clippy::expect_used)]
// The stand-in platform runs Unix processes.
#![cfg(unix)]

mod support;

use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::agent::v1::{SessionInput, host_envelope};
use agentrun_guest_wire::operations::GuestFrame;
use bytes::Bytes;
use serde_json::json;
use support::{Received, ready, request};

#[test]
fn each_refused_operation_is_unsupported() {
    let (_agent, mut client) = ready();
    let refused = [
        json!({"operation": "get_metrics"}),
        json!({"operation": "get_application"}),
        json!({"operation": "set_environment", "payload": {"env": {}, "mode": "merge"}}),
        json!({"operation": "create_session", "payload": {"argv": ["/bin/sh"], "kind": "pty"}}),
        json!({"operation": "create_session", "payload": {"argv": ["/bin/sh"], "kind": "shell"}}),
        json!({"operation": "close_session", "payload": {"session_id": 1}}),
        json!({"operation": "watch_files", "payload": {"path": "/tmp"}}),
        json!({"operation": "serve_metadata", "payload": {"document": "{}"}}),
        json!({"operation": "run_hook", "payload": {"point": "after_restore", "reason": "restored", "wait_ms": 10}}),
        json!({"operation": "thaw_guest", "payload": {"generation": 1}}),
        json!({"operation": "set_online_vcpus", "payload": {"count": 2}}),
        json!({"operation": "delete_workspace", "payload": {"workspace_id": "w"}}),
        json!({"operation": "execute", "payload": {"argv": ["/bin/true"], "run_as": {"kind": "user", "name": "u"}}}),
        json!({"operation": "execute", "payload": {"argv": ["/bin/true"], "confinement": {"kind": "hardened"}}}),
        json!({"operation": "attach", "payload": {"kind": "session", "id": 1}}),
    ];
    for json in refused {
        let answer = client.call("refused", request(json.clone()));
        let error = answer.unwrap_err();
        assert_eq!(error.code, AgentErrorCode::Unsupported, "{json}: {error:?}");
    }
}

#[test]
fn session_input_is_refused_under_its_request() {
    let (_agent, mut client) = ready();
    client.send_binary(host_envelope::Payload::SessionInput(SessionInput {
        request_id: 77,
        idempotency_key: "k".to_string(),
        session_id: 1,
        data: Bytes::from_static(b"x"),
        eof: false,
        offset: 0,
    }));
    let Some(Received::Control(GuestFrame::Error(error))) = client.next() else {
        panic!("no refusal");
    };
    assert_eq!(error.request_id, Some(77));
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
}
