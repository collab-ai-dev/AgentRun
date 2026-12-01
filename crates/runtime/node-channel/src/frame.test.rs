use prost::Message;

use super::{MAX_FRAME_BYTES, encode_frame, frame_length};
use crate::net::v1::{ToNet, Unroute, Version, to_net};

#[test]
fn a_frame_is_its_length_then_its_message() {
    let message = ToNet {
        version: Some(Version { major: 1, minor: 0 }),
        message: Some(to_net::Message::Unroute(Unroute {
            sandbox_id: "s".to_string(),
        })),
    };
    let frame = encode_frame(&message).unwrap();
    let length = frame_length(frame[..4].try_into().unwrap()).unwrap();
    assert_eq!(length, frame.len() - 4);
    assert_eq!(ToNet::decode(&frame[4..]).unwrap(), message);
}

#[test]
fn a_length_over_the_bound_is_refused_before_reading() {
    assert_eq!(
        frame_length(MAX_FRAME_BYTES.to_be_bytes()).unwrap(),
        64 << 20
    );
    assert!(frame_length((MAX_FRAME_BYTES + 1).to_be_bytes()).is_err());
    assert!(frame_length([0xff; 4]).is_err());
}
