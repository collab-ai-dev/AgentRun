use agentrun_guest_wire::agent::v1::{ExecutionInput, ExecutionOutput, FileCredit};
use agentrun_guest_wire::operations::{AgentRequest, AgentResponse};
use agentrun_guest_wire::split_frame;
use bytes::Bytes;
use serde_json::json;

use super::*;

#[test]
fn a_client_s_requests_are_the_wire_s_operations() {
    let exec = ExecRequest {
        run_as: Some(RunAs::Root),
        oom_score_adj: Some(-500),
        ..ExecRequest::new(["true"])
    };
    assert_eq!(
        serde_json::to_value(AgentRequest::Execute(exec.to_wire().unwrap())).unwrap(),
        json!({"operation": "execute", "payload":
            {"argv": ["true"], "run_as": {"kind": "root"}, "oom_score_adj": -500}})
    );
    let mut user = ExecRequest::new(["id"]);
    user.run_as = Some(RunAs::User {
        name: "app".to_string(),
    });
    user.env.insert("A".to_string(), "b".to_string());
    assert_eq!(
        serde_json::to_value(user.to_wire().unwrap()).unwrap(),
        json!({"argv": ["id"], "env": {"A": "b"}, "run_as": {"kind": "user", "name": "app"}})
    );
    let mut out_of_range = ExecRequest::new(["true"]);
    out_of_range.oom_score_adj = Some(1001);
    assert!(out_of_range.to_wire().is_err());
    assert_eq!(
        serde_json::to_value(SessionRequest::pty(["sh"], 24, 80).to_wire()).unwrap(),
        json!({"argv": ["sh"], "kind": "pty", "rows": 24, "columns": 80})
    );
}

#[test]
fn an_exec_carries_its_supervision_and_one_with_no_name_is_refused_before_it_is_sent() {
    let supervision = Supervision {
        liveness: Some(Liveness {
            probe: LivenessProbe::Tcp(TcpLivenessProbe { port: 8080 }),
            period_ms: 1_000,
            timeout_ms: 500,
            failure_threshold: 3,
            initial_delay_ms: None,
        }),
        restart: Some(RestartPolicy::OnFailure),
    };
    let supervised = ExecRequest {
        name: Some("web".to_string()),
        supervision: Some(supervision.clone()),
        ..ExecRequest::new(["server"])
    };
    let wired = supervised.to_wire().unwrap();
    assert_eq!(wired.supervision, Some(supervision.clone()));
    let value = serde_json::to_value(&wired).unwrap();
    assert_eq!(value["supervision"]["restart"], "on_failure");
    assert_eq!(value["supervision"]["liveness"]["probe"]["kind"], "tcp");

    let unnamed = ExecRequest {
        supervision: Some(supervision),
        ..ExecRequest::new(["server"])
    };
    assert!(unnamed.to_wire().is_err());
    // An exec with no supervision sends none.
    assert!(
        ExecRequest::new(["true"])
            .to_wire()
            .unwrap()
            .supervision
            .is_none()
    );
}

#[test]
fn a_transfer_s_options_open_it_on_the_wire() {
    let upload = UploadOptions {
        commit: TransferCommit::InPlace,
        mode: Some(0o600),
        sha256: true,
        ..UploadOptions::default()
    };
    assert_eq!(
        serde_json::to_value(upload.open("/x")).unwrap(),
        json!({"path": "/x", "digest": "sha256",
            "direction": {"kind": "upload", "commit": "in_place", "mode": 384}})
    );
    let download = DownloadOptions {
        offset: 4,
        window: 1024,
        ..DownloadOptions::default()
    };
    assert_eq!(
        serde_json::to_value(download.open("/y")).unwrap(),
        json!({"path": "/y", "direction": {"kind": "download", "offset": 4, "window": 1024}})
    );
}

fn guest(payload: guest_envelope::Payload) -> Vec<u8> {
    GuestEnvelope {
        payload: Some(payload),
    }
    .encode_to_vec()
}

fn control(value: serde_json::Value) -> Vec<u8> {
    guest(guest_envelope::Payload::ControlJson(
        serde_json::to_vec(&value).unwrap(),
    ))
}

#[test]
fn every_agent_frame_the_client_reads_decodes() {
    let frames = [
        json!({"op": "hello_ack", "wire": "1.3", "agent": "a"}),
        json!({"op": "ready", "boot": {"agent_start_uptime_us": 1, "ready_uptime_us": 2},
            "rootfs": {"transport": "block", "device": "vda", "source": "/dev/vda",
                "filesystem": "ext4", "read_only": false, "dax": false},
            "restored": "m"}),
        json!({"op": "response", "request_id": 1,
            "response": {"operation": "exec_accepted", "payload": {"execution_id": 2, "started": true}}}),
        json!({"op": "response", "request_id": 1, "response": {"operation": "alive"}}),
        json!({"op": "exit", "result": {"execution_id": 2, "exit_code": -1, "setup_error": "no"}}),
        json!({"op": "session_exit", "session_id": 3, "exit_code": 0, "oom_killed": true}),
        json!({"op": "error", "request_id": 1,
            "error": {"code": "conflict", "message": "m", "retryable": false}}),
        json!({"op": "error", "error": {"code": "internal", "message": "m", "retryable": false}}),
        json!({"op": "input_refused", "execution_id": 2, "accepted": 10}),
        json!({"op": "transfer_ended", "transfer_id": 5, "result": {"bytes": 9,
            "sha256": "00".repeat(32)}}),
        json!({"op": "transfer_failed", "transfer_id": 5,
            "error": {"code": "permission_denied", "message": "m", "retryable": false}}),
        json!({"op": "keepalive"}),
    ];
    for frame in frames {
        let decoded = decode(&control(frame.clone()));
        assert!(
            matches!(decoded, Ok(Incoming::Control(_))),
            "{frame}: {decoded:?}"
        );
    }
    let Ok(Incoming::Control(frame)) = decode(&control(json!({"op": "response",
        "request_id": 9, "response": {"operation": "file_stat",
        "payload": {"path": "/p", "kind": "directory", "size": 0, "mode": null,
        "modified_unix_nanos": 1}}})))
    else {
        panic!("a response");
    };
    let GuestFrame::Response(response) = *frame else {
        panic!("a response");
    };
    assert_eq!(response.request_id, 9);
    let AgentResponse::FileStat(stat) = response.response else {
        panic!("a stat");
    };
    assert_eq!(stat.kind, FileKind::Directory);
    assert_eq!(stat.mode, None);
}

#[test]
fn stream_bytes_arrive_in_their_protobuf_variants() {
    let output = guest(guest_envelope::Payload::ExecutionOutput(ExecutionOutput {
        execution_id: 2,
        stream: envelope::OutputStream::Stderr as i32,
        data: Bytes::from_static(b"err"),
        offset: 5,
    }));
    let Ok(Incoming::Output(guest_envelope::Payload::ExecutionOutput(output))) = decode(&output)
    else {
        panic!("process output");
    };
    assert_eq!(output_stream(output.stream), Some(OutputStream::Stderr));
    assert_eq!(output.offset, 5);
    assert_eq!(
        output_stream(envelope::OutputStream::Pty as i32),
        Some(OutputStream::Pty)
    );
    assert_eq!(output_stream(0), None);
    assert_eq!(output_stream(99), None);
}

#[test]
fn what_is_not_a_frame_is_refused() {
    assert_eq!(decode(&[0xff, 0xff]), Err(DecodeError::Envelope));
    assert_eq!(decode(&[]), Err(DecodeError::Empty));
    for frame in [
        json!({"op": "unknown"}),
        json!({"op": "hello_ack", "wire": "1.3", "agent": "a", "x": 1}),
        json!({"op": "ready", "boot": {}, "rootfs": {}}),
    ] {
        assert!(
            matches!(
                decode(&control(frame.clone())),
                Err(DecodeError::Control(_))
            ),
            "{frame}"
        );
    }
    assert!(DecodeError::Envelope.to_string().contains("envelope"));
}

#[test]
fn a_binary_frame_is_a_length_and_an_envelope() {
    let bytes = encode_binary(host_envelope::Payload::ExecutionInput(ExecutionInput {
        execution_id: 3,
        data: Bytes::from_static(b"input"),
        eof: true,
        offset: 11,
    }))
    .unwrap();
    let (payload, used) = split_frame(&bytes).unwrap().unwrap();
    assert_eq!(used, bytes.len());
    let envelope = HostEnvelope::decode(payload).unwrap();
    let Some(host_envelope::Payload::ExecutionInput(input)) = envelope.payload else {
        panic!("execution input");
    };
    assert_eq!(input.execution_id, 3);
    assert_eq!(input.data.as_ref(), b"input");
    assert!(input.eof);
    assert_eq!(input.offset, 11);
    let credit = encode_binary(host_envelope::Payload::FileCredit(FileCredit {
        transfer_id: 1,
        up_to: 2,
    }))
    .unwrap();
    assert!(matches!(
        HostEnvelope::decode(&credit[4..]).unwrap().payload,
        Some(host_envelope::Payload::FileCredit(_))
    ));
    let too_big = encode_binary(host_envelope::Payload::ExecutionInput(ExecutionInput {
        execution_id: 1,
        data: Bytes::from(vec![0u8; 2 << 20]),
        eof: false,
        offset: 0,
    }));
    assert!(too_big.is_err());
}

#[test]
fn defaults_of_the_transfer_options() {
    let download = DownloadOptions::default();
    assert_eq!(download.window, 4 << 20);
    assert_eq!(download.offset, 0);
    assert_eq!(UploadOptions::default().commit, TransferCommit::Atomic);
}
