use agentrun_guest_wire::agent::v1::{ExecutionInput, ExecutionOutput, FileOutput, SessionOutput};
use agentrun_guest_wire::operations::{AgentRequest, Keepalive};
use agentrun_guest_wire::{AgentErrorCode, GuestWireVersion, Hello};

use super::*;

fn prost_frame(payload: guest_envelope::Payload) -> Vec<u8> {
    let envelope = GuestEnvelope {
        payload: Some(payload),
    };
    let mut out = (envelope.encoded_len() as u32).to_be_bytes().to_vec();
    envelope.encode(&mut out).unwrap();
    out
}

fn control(json: &[u8]) -> Result<HostMessage, Error> {
    let envelope = HostEnvelope {
        payload: Some(host_envelope::Payload::ControlJson(json.to_vec())),
    };
    decode_host(Bytes::from(envelope.encode_to_vec()))
}

#[test]
fn an_output_frame_is_the_frame_prost_writes() {
    let data = Bytes::from_static(b"hello world");
    let frame = execution_output(7, OutputStream::Stderr, 300, data.clone()).unwrap();
    assert_eq!(frame.parts()[1], b"hello world");
    let want = prost_frame(guest_envelope::Payload::ExecutionOutput(ExecutionOutput {
        execution_id: 7,
        stream: 2,
        data,
        offset: 300,
    }));
    assert_eq!(frame.to_vec(), want);
    let big = Bytes::from(vec![9u8; 70_000]);
    let session = session_output(1, OutputStream::Pty, 0, big.clone()).unwrap();
    assert_eq!(
        session.to_vec(),
        prost_frame(guest_envelope::Payload::SessionOutput(SessionOutput {
            session_id: 1,
            stream: 3,
            data: big.clone(),
            offset: 0,
        }))
    );
    let file = file_output(0, 5, big.clone()).unwrap();
    assert_eq!(
        file.to_vec(),
        prost_frame(guest_envelope::Payload::FileOutput(FileOutput {
            transfer_id: 0,
            data: big,
            offset: 5,
        }))
    );
    let big = Bytes::from(vec![0u8; 1 << 20]);
    assert!(execution_output(1, OutputStream::Stdout, 0, big).is_err());
}

#[test]
fn a_credit_frame_decodes() {
    let frame = credit_frame(CreditOf::Upload(3), 4096).unwrap();
    assert_eq!(
        frame,
        prost_frame(guest_envelope::Payload::FileCredit(FileCredit {
            transfer_id: 3,
            up_to: 4096
        }))
    );
}

#[test]
fn host_frames_decode_by_variant() {
    let hello = encode_control(&HostFrame::Hello(Hello::fresh())).unwrap();
    assert!(matches!(
        decode_host(Bytes::copy_from_slice(&hello[4..])).unwrap(),
        HostMessage::Control(HostFrame::Hello(Hello {
            wire: GuestWireVersion::CURRENT,
            ..
        }))
    ));
    let input = HostEnvelope {
        payload: Some(host_envelope::Payload::ExecutionInput(ExecutionInput {
            execution_id: 4,
            data: Bytes::from_static(b"abc"),
            eof: true,
            offset: 9,
        })),
    };
    assert_eq!(
        decode_host(Bytes::from(input.encode_to_vec())).unwrap(),
        HostMessage::ExecutionInput {
            execution_id: 4,
            offset: 9,
            data: Bytes::from_static(b"abc"),
            eof: true,
        }
    );
    let credit = HostEnvelope {
        payload: Some(host_envelope::Payload::FileCredit(FileCredit {
            transfer_id: 1,
            up_to: 2,
        })),
    };
    assert!(matches!(
        decode_host(Bytes::from(credit.encode_to_vec())).unwrap(),
        HostMessage::FileCredit(_)
    ));
    assert_eq!(
        control(br#"{"op":"keepalive"}"#).unwrap(),
        HostMessage::Control(HostFrame::Keepalive(Keepalive {}))
    );
    let HostMessage::Control(HostFrame::Request(request)) = control(
        br#"{"op":"request","request_id":1,"idempotency_key":"k","request":{"operation":"probe"}}"#,
    )
    .unwrap() else {
        panic!("a request");
    };
    assert_eq!(request.request, AgentRequest::Probe);
}

#[test]
fn a_request_the_schema_refuses_is_answered_under_its_id() {
    for json in [
        &br#"{"op":"request","request_id":7,"idempotency_key":"k","request":{"operation":"reboot"}}"#[..],
        br#"{"op":"request","request_id":7,"idempotency_key":"k","request":{"operation":"probe","payload":null}}"#,
        br#"{"op":"request","request_id":7,"idempotency_key":"k","request":{"operation":"execute","payload":{"argv":[]}}}"#,
        br#"{"op":"request","request_id":7,"idempotency_key":"","request":{"operation":"probe"}}"#,
        br#"{"op":"request","request_id":7,"idempotency_key":"k","request":{"operation":"probe"},"extra":1}"#,
    ] {
        match control(json).unwrap() {
            HostMessage::Refused { request_id, error } => {
                assert_eq!(request_id, 7);
                assert_eq!(error.code, AgentErrorCode::InvalidRequest);
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_malformed_host_frame_is_refused() {
    assert!(matches!(
        decode_host(Bytes::from_static(&[0xff, 0xff])),
        Err(Error::Envelope { .. })
    ));
    assert!(matches!(
        decode_host(Bytes::new()),
        Err(Error::NoPayload { .. })
    ));
    assert!(matches!(control(b"{"), Err(Error::Frame { .. })));
    assert!(matches!(
        control(br#"{"op":"reboot"}"#),
        Err(Error::Wire { .. })
    ));
    assert!(matches!(
        control(br#"{"op":"keepalive","extra":1}"#),
        Err(Error::Wire { .. })
    ));
}
