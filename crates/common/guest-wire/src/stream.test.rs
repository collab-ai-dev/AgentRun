use crate::agent::v1::{FileCredit, OutputStream};

use super::*;

fn data(n: usize) -> Bytes {
    Bytes::from((0..n).map(|i| i as u8).collect::<Vec<u8>>())
}

#[test]
fn every_host_frame_is_the_encoding_s_bytes() {
    use host_envelope::Payload as P;
    for n in [0, 1, 127, 128, 70_000] {
        for (offset, eof) in [(0, false), (u64::MAX, true), (300, false)] {
            let payloads = [
                P::ControlJson(br#"{"op":"keepalive"}"#.to_vec()),
                P::ExecutionInput(ExecutionInput {
                    execution_id: 7,
                    data: data(n),
                    eof,
                    offset,
                }),
                P::SessionInput(SessionInput {
                    request_id: 1 << 40,
                    idempotency_key: "k-1".to_string(),
                    session_id: 0,
                    data: data(n),
                    eof,
                    offset,
                }),
                P::FileInput(FileInput {
                    transfer_id: 3,
                    data: data(n),
                    eof,
                    offset,
                }),
                P::FileCredit(FileCredit {
                    transfer_id: 3,
                    up_to: offset,
                }),
            ];
            for payload in payloads {
                let envelope = HostEnvelope {
                    payload: Some(payload.clone()),
                };
                let frame = StreamFrame::host(payload).unwrap();
                assert_eq!(frame.to_vec(), encode_host(&envelope).unwrap());
                assert_eq!(frame.len(), frame.to_vec().len());
                assert!(!frame.is_empty());
            }
        }
    }
}

#[test]
fn every_guest_frame_is_the_encoding_s_bytes_and_borrows_its_data() {
    use guest_envelope::Payload as P;
    for n in [0, 5, 200_000] {
        let bytes = data(n);
        let payloads = [
            P::ExecutionOutput(ExecutionOutput {
                execution_id: 9,
                stream: OutputStream::Stderr as i32,
                data: bytes.clone(),
                offset: 12,
            }),
            P::SessionOutput(SessionOutput {
                session_id: 2,
                stream: OutputStream::Pty as i32,
                data: bytes.clone(),
                offset: 0,
            }),
            P::ResponseData(ResponseData {
                request_id: 4,
                data: bytes.clone(),
                offset: 99,
            }),
            P::FileOutput(FileOutput {
                transfer_id: 1,
                data: bytes.clone(),
                offset: 1 << 33,
            }),
            P::FileCredit(FileCredit {
                transfer_id: 1,
                up_to: 0,
            }),
        ];
        for payload in payloads {
            let envelope = GuestEnvelope {
                payload: Some(payload.clone()),
            };
            let frame = StreamFrame::guest(payload).unwrap();
            assert_eq!(frame.to_vec(), encode_guest(&envelope).unwrap());
            let [_, borrowed, _] = frame.parts();
            if !borrowed.is_empty() {
                assert_eq!(borrowed.as_ptr(), bytes.as_ptr(), "the data is not copied");
            }
        }
    }
}

#[test]
fn a_frame_past_one_mebibyte_is_refused() {
    let payload = host_envelope::Payload::FileInput(FileInput {
        transfer_id: 1,
        data: data(1 << 20),
        eof: false,
        offset: 0,
    });
    assert!(StreamFrame::host(payload).is_err());
}
