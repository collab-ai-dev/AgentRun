use agentrun_guest_wire::agent::v1::{HostEnvelope, SessionInput};
use agentrun_guest_wire::{HostFrame, encode_host};
use serde_json::json;

use super::*;

fn payload(envelope: &HostEnvelope) -> Bytes {
    let frame = encode_host(envelope).unwrap();
    Bytes::from(frame[4..].to_vec())
}

fn control_json(value: serde_json::Value) -> Bytes {
    payload(&HostEnvelope {
        payload: Some(host_envelope::Payload::ControlJson(
            serde_json::to_vec(&value).unwrap(),
        )),
    })
}

#[test]
fn a_hello_decodes() {
    let message = decode_host(control_json(json!({"op": "hello", "wire": "1.3"}))).unwrap();
    assert!(matches!(message, HostMessage::Control(HostFrame::Hello(_))));
}

#[test]
fn a_request_the_schema_refuses_is_answered_under_its_id() {
    let message = decode_host(control_json(json!({
        "op": "request",
        "request_id": 9,
        "idempotency_key": "k",
        "request": {"operation": "execute", "payload": {"argv": []}}
    })))
    .unwrap();
    let HostMessage::Refused { request_id, error } = message else {
        panic!("not refused: {message:?}");
    };
    assert_eq!(request_id, 9);
    assert_eq!(
        error.code,
        agentrun_guest_wire::AgentErrorCode::InvalidRequest
    );
}

#[test]
fn other_broken_frames_end_the_connection() {
    assert!(decode_host(control_json(json!({"op": "nope"}))).is_err());
    assert!(decode_host(Bytes::from_static(&[0xff, 0xff])).is_err());
    assert!(decode_host(Bytes::new()).is_err());
}

#[test]
fn binary_input_is_a_slice_of_the_frame() {
    let message = decode_host(payload(&HostEnvelope {
        payload: Some(host_envelope::Payload::ExecutionInput(pb::ExecutionInput {
            execution_id: 3,
            data: Bytes::from_static(b"input"),
            eof: true,
            offset: 10,
        })),
    }))
    .unwrap();
    assert_eq!(
        message,
        HostMessage::ExecutionInput {
            execution_id: 3,
            offset: 10,
            data: Bytes::from_static(b"input"),
            eof: true,
        }
    );
    let session = decode_host(payload(&HostEnvelope {
        payload: Some(host_envelope::Payload::SessionInput(SessionInput {
            request_id: 4,
            idempotency_key: "k".to_string(),
            session_id: 1,
            data: Bytes::new(),
            eof: false,
            offset: 0,
        })),
    }))
    .unwrap();
    assert_eq!(session, HostMessage::SessionInput { request_id: 4 });
}

#[test]
fn output_frames_decode_as_the_wire_writes_them() {
    let Some(Frame::Split(frame)) =
        execution_output(5, OutputStream::Stderr, 7, Bytes::from_static(b"err"))
    else {
        panic!("no frame");
    };
    let bytes = frame.to_vec();
    let envelope = agentrun_guest_wire::decode_guest(Bytes::from(bytes[4..].to_vec())).unwrap();
    assert_eq!(
        envelope.payload,
        Some(guest_envelope::Payload::ExecutionOutput(
            pb::ExecutionOutput {
                execution_id: 5,
                stream: pb::OutputStream::Stderr as i32,
                data: Bytes::from_static(b"err"),
                offset: 7,
            }
        ))
    );
    assert!(matches!(file_credit(1, 2), Some(Frame::Whole(_))));
    assert!(matches!(
        file_output(1, 0, Bytes::from_static(b"x")),
        Some(Frame::Split(_))
    ));
}
