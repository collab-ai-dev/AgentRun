use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::HostFrame;
use serde_json::{Value, json};

use super::*;
use crate::frames::{HostMessage, decode_host};

/// A request of `operation` with `payload`, as the core reads it: through the schema's check,
/// then the core's own.
fn read(operation: &str, payload: Option<Value>) -> Result<AgentRequest, AgentError> {
    use agentrun_guest_wire::agent::v1::{HostEnvelope, host_envelope};
    use prost::Message;

    let mut request = json!({"operation": operation});
    if let Some(payload) = payload {
        request["payload"] = payload;
    }
    let frame =
        json!({"op": "request", "request_id": 1, "idempotency_key": "k", "request": request});
    let envelope = HostEnvelope {
        payload: Some(host_envelope::Payload::ControlJson(
            serde_json::to_vec(&frame).unwrap(),
        )),
    };
    match decode_host(bytes::Bytes::from(envelope.encode_to_vec())).unwrap() {
        HostMessage::Control(HostFrame::Request(request)) => {
            check(&request.request).map(|()| request.request)
        }
        HostMessage::Refused { error, .. } => Err(error),
        other => panic!("{other:?}"),
    }
}

fn invalid_code(operation: &str, payload: Value) -> AgentErrorCode {
    read(operation, Some(payload.clone()))
        .map(|request| panic!("{payload} reads as {request:?}"))
        .unwrap_err()
        .code
}

#[test]
fn an_execute_reads_with_its_identity_and_confinement() {
    let request = read(
        "execute",
        Some(json!({
            "argv": ["sh", "-c", "echo ok"],
            "env": {"A": "b"},
            "cwd": "/root",
            "run_as": {"kind": "user", "name": "1000"},
            "confinement": {"kind": "sandbox", "network": "private", "timeout_ms": 1000, "workspace_id": "w-1"},
            "name": "app",
            "oom_score_adj": -900,
        })),
    )
    .unwrap();
    let AgentRequest::Execute(exec) = request else {
        panic!("{request:?}")
    };
    assert_eq!(exec.argv, vec!["sh", "-c", "echo ok"]);
    assert!(matches!(exec.run_as, Some(RunAs::User(ref user)) if user.name == "1000"));
    assert_eq!(exec.oom_score_adj, Some(-900));
}

#[test]
fn an_execute_out_of_its_bounds_is_invalid() {
    for payload in [
        json!({"argv": []}),
        json!({"argv": ["a\u{0}b"]}),
        json!({"argv": ["x"], "cwd": ""}),
        json!({"argv": ["x"], "cwd": "/a\u{0}"}),
        json!({"argv": ["x"], "oom_score_adj": 1001}),
        json!({"argv": ["x"], "name": ""}),
        json!({"argv": ["x"], "name": "n".repeat(129)}),
        json!({"argv": ["x"], "run_as": {"kind": "user", "name": ""}}),
        json!({"argv": ["x"], "run_as": {"kind": "nobody"}}),
        json!({"argv": ["x"], "confinement": {"kind": "sandbox", "network": "private", "timeout_ms": 0}}),
        json!({"argv": ["x"], "confinement": {"kind": "sandbox", "network": "shared", "timeout_ms": 3600001}}),
        json!({"argv": ["x"], "confinement": {"kind": "sandbox", "network": "shared", "timeout_ms": 1, "workspace_id": ".hidden"}}),
        json!({"argv": ["x"], "env": {"A=B": "c"}}),
        json!({"argv": ["x"], "extra": 1}),
        json!({"argv": ["x"], "supervision": {"restart": "always"}}),
    ] {
        assert_eq!(
            invalid_code("execute", payload.clone()),
            AgentErrorCode::InvalidRequest,
            "{payload}"
        );
    }
    assert_eq!(
        read("execute", None).unwrap_err().code,
        AgentErrorCode::InvalidRequest
    );
    // A supervision with a name reads; a liveness of a process off the guest's network does not.
    read(
        "execute",
        Some(json!({"argv": ["x"], "name": "n", "supervision": {"restart": "always"}})),
    )
    .unwrap();
    let liveness = json!({"probe": {"kind": "tcp", "port": 80}, "period_ms": 1000, "timeout_ms": 100, "failure_threshold": 1});
    read(
        "execute",
        Some(
            json!({"argv": ["x"], "name": "n", "supervision": {"liveness": liveness},
            "confinement": {"kind": "sandbox", "network": "shared", "timeout_ms": 1000}}),
        ),
    )
    .unwrap();
    assert_eq!(
        invalid_code(
            "execute",
            json!({"argv": ["x"], "name": "n", "supervision": {"liveness": liveness},
                "confinement": {"kind": "sandbox", "network": "private", "timeout_ms": 1000}})
        ),
        AgentErrorCode::InvalidRequest
    );
}

#[test]
fn sessions_and_their_requests_read() {
    let AgentRequest::CreateSession(session) = read(
        "create_session",
        Some(json!({"argv": ["bash"], "kind": "pty", "rows": 24, "columns": 80})),
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(
        session.kind,
        agentrun_guest_wire::operations::SessionKind::Pty
    );
    for bad in [
        json!({"argv": ["bash"], "kind": "pty", "rows": 0}),
        json!({"argv": ["bash"]}),
        json!({"argv": ["bash"], "kind": "shell", "env": {"": "x"}}),
    ] {
        assert!(read("create_session", Some(bad.clone())).is_err(), "{bad}");
    }
    assert!(
        read(
            "resize_pty",
            Some(json!({"session_id": 1, "request": {"rows": 2, "columns": 3}}))
        )
        .is_ok()
    );
    assert!(
        read(
            "resize_pty",
            Some(json!({"session_id": 1, "request": {"rows": 70000, "columns": 3}}))
        )
        .is_err()
    );
    // Input has no JSON form: it comes in frames of its own.
    assert!(read("session_input", Some(json!({"session_id": 1}))).is_err());
    assert!(read("close_session", Some(json!({"session_id": 1}))).is_ok());
}

#[test]
fn attaches_name_at_most_three_streams() {
    assert!(
        read(
            "attach",
            Some(
                json!({"kind": "execution", "id": 1, "output": [{"stream": "stdout", "offset": 3}]})
            )
        )
        .is_ok()
    );
    let four = json!({"kind": "execution", "id": 1, "output": [
        {"stream": "stdout", "offset": 0}, {"stream": "stderr", "offset": 0},
        {"stream": "pty", "offset": 0}, {"stream": "stdout", "offset": 0},
    ]});
    assert!(read("attach", Some(four)).is_err());
    assert!(read("attach", Some(json!({"kind": "execution", "id": 0}))).is_err());
}

#[test]
fn transfers_read_by_direction() {
    let AgentRequest::OpenTransfer(upload) = read(
        "open_transfer",
        Some(json!({"path": "/f", "direction": {"kind": "upload", "commit": "atomic", "mode": 420}, "digest": "sha256"})),
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(
        upload.digest,
        Some(agentrun_guest_wire::operations::TransferDigest::Sha256)
    );
    assert!(matches!(
        upload.direction,
        TransferDirection::Upload(ref open)
            if open.commit == TransferCommit::Atomic && open.mode == Some(420)
    ));
    for bad in [
        json!({"path": "", "direction": {"kind": "upload", "commit": "atomic"}}),
        json!({"path": "/f\u{0}", "direction": {"kind": "upload", "commit": "atomic"}}),
        json!({"path": "/f", "direction": {"kind": "upload", "commit": "atomic", "truncate": false}}),
        json!({"path": "/f", "direction": {"kind": "upload", "commit": "atomic", "mode": 4096}}),
        json!({"path": "/f", "direction": {"kind": "download", "window": 0}}),
        json!({"path": "/f", "direction": {"kind": "download", "window": 1, "length": 0}}),
        json!({"path": "/f", "direction": {"kind": "sideways"}}),
    ] {
        assert!(read("open_transfer", Some(bad.clone())).is_err(), "{bad}");
    }
    assert!(read("stat_file", Some(json!({"path": "/"}))).is_ok());
    assert!(read("stat_file", Some(json!({"path": ""}))).is_err());
}

#[test]
fn every_other_operation_reaches_the_platform_as_the_wire_reads_it() {
    let request = read("set_memory_guard", Some(json!({"early_kill": false}))).unwrap();
    assert!(matches!(
        request,
        AgentRequest::SetMemoryGuard(ref guard) if !guard.early_kill
    ));
    assert_eq!(read("probe", None).unwrap(), AgentRequest::Probe);
    assert_eq!(
        read("no_such", None).unwrap_err().code,
        AgentErrorCode::InvalidRequest
    );
}
