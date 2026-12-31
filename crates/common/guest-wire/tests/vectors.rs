//! Framed control frames against the `guest-wire/` vectors: each valid frame decodes to its
//! expected frame and encodes back to its bytes; each invalid one is refused for its reason.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_guest_wire::{
    ControlFrame, Error, GuestFrame, HostFrame, decode_control, encode_control, split_frame,
};
use serde_json::{Value, json};

fn read(file: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors")
        .join(file);
    let items: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(!items.is_empty(), "{file} holds no vector");
    items
}

/// The decode of one whole frame in the vectors' form: the frame, or why it was refused. A
/// valid frame must also encode back to the same bytes, but one that says more than this wire
/// knows (`later`).
fn decode<F: ControlFrame>(bytes: &[u8], later: bool) -> Value {
    let (payload, used) = match split_frame(bytes) {
        Ok(Some(split)) => split,
        Ok(None) if bytes.len() < 4 => return json!({"refused": "short"}),
        Ok(None) => return json!({"refused": "envelope"}),
        Err(Error::FrameLength { .. }) => return json!({"refused": "frame_length"}),
        Err(other) => panic!("{other:?}"),
    };
    if used != bytes.len() {
        return json!({"refused": "envelope"});
    }
    match decode_control::<F>(payload) {
        Ok(frame) => {
            if !later {
                assert_eq!(
                    encode_control(&frame).unwrap(),
                    bytes,
                    "the encoding differs"
                );
            }
            json!({"frame": serde_json::to_value(&frame).unwrap()})
        }
        Err(Error::Envelope { .. } | Error::NotControl { .. }) => json!({"refused": "envelope"}),
        // A control frame is one of a direction's frames: a frame that matches none of them is
        // refused at the frame itself.
        Err(Error::Schema { at, .. }) => json!({"refused": "schema", "at": at}),
        Err(Error::Control { .. }) => json!({"refused": "schema", "at": "$"}),
        Err(other) => panic!("{other:?}"),
    }
}

fn check(item: &Value) {
    let name = item["name"].as_str().unwrap();
    let bytes = hex::decode(item["bytes_hex"].as_str().unwrap()).unwrap();
    let later = item.get("later").is_some();
    let got = match item["direction"].as_str().unwrap() {
        "host" => decode::<HostFrame>(&bytes, later),
        "guest" => decode::<GuestFrame>(&bytes, later),
        other => panic!("{name}: no direction {other}"),
    };
    assert_eq!(got, item["expect"], "{name}");
}

#[test]
fn every_valid_frame_decodes_to_its_frame_and_encodes_to_its_bytes() {
    for item in read("guest-wire/frames.valid.json") {
        assert!(item["expect"].get("frame").is_some());
        check(&item);
    }
}

#[test]
fn every_invalid_frame_is_refused_for_its_reason() {
    for item in read("guest-wire/frames.invalid.json") {
        assert!(item["expect"].get("refused").is_some());
        check(&item);
    }
}
