use std::path::PathBuf;

use agentrun_artifact_format::ObjectName;
use prost::Message;

use super::{RangeAnswer, RangePriority, RangeRead, ReadStatus, admits};

fn vectors(name: &str) -> serde_json::Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/peer-transport")
        .join(name);
    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap()
}

fn bytes(value: &serde_json::Value) -> Vec<u8> {
    hex::decode(value.as_str().unwrap()).unwrap()
}

#[test]
fn the_valid_vectors_decode_to_their_values_and_encode_back() {
    for vector in vectors("messages.valid.json").as_array().unwrap() {
        let encoded = bytes(&vector["bytes_hex"]);
        let value = &vector["value"];
        match vector["message"].as_str().unwrap() {
            "agentrun.peer.v1.RangeRead" => {
                let read = RangeRead::decode(encoded.as_slice()).unwrap();
                assert!(admits(read.version.as_ref()));
                assert_eq!(read.request_id, bytes(&value["request_id"]));
                // What a reader cannot name, or is 0, is not in the message.
                let number = |name: &str| value[name].as_u64().unwrap_or_default();
                assert_eq!(
                    read.artifact_id,
                    value["artifact_id"].as_str().unwrap_or_default()
                );
                assert_eq!(read.manifest_digest, bytes(&value["manifest_digest"]));
                assert_eq!(read.blob, value["blob"].as_str().unwrap());
                assert_eq!(read.object, value["object"].as_str().unwrap());
                assert!(ObjectName::parse(&read.object).is_ok(), "{}", read.object);
                assert_eq!(read.object_size, value["object_size"].as_u64().unwrap());
                assert_eq!(read.first_chunk, number("first_chunk"));
                assert_eq!(read.chunk_count, value["chunk_count"].as_u64().unwrap());
                assert_eq!(read.offset, number("offset"));
                assert_eq!(read.length, value["length"].as_u64().unwrap());
                assert_eq!(read.tenant_id, value["tenant_id"].as_str().unwrap());
                assert_eq!(
                    read.max_returned_bytes,
                    value["max_returned_bytes"].as_u64().unwrap()
                );
                assert_eq!(read.deadline_ms, value["deadline_ms"].as_u64().unwrap());
                assert_eq!(read.priority, RangePriority::Foreground as i32);
                assert_eq!(read.encode_to_vec(), encoded);
            }
            "agentrun.peer.v1.RangeAnswer" => {
                let answer = RangeAnswer::decode(encoded.as_slice()).unwrap();
                assert_eq!(answer.request_id, bytes(&value["request_id"]));
                let (status, retryable) = match value["status"].as_str().unwrap() {
                    "READ_STATUS_BUSY" => (ReadStatus::Busy, true),
                    "READ_STATUS_NOT_HELD" => (ReadStatus::NotHeld, false),
                    other => panic!("a status {other}"),
                };
                assert_eq!(answer.status, status as i32);
                assert_eq!(answer.retryable, retryable);
                assert_eq!(answer.encode_to_vec(), encoded);
            }
            other => panic!("a vector of {other}"),
        }
    }
}

#[test]
fn the_invalid_vectors_are_refused_by_the_decoder() {
    for vector in vectors("messages.invalid.json").as_array().unwrap() {
        let encoded = bytes(&vector["bytes_hex"]);
        let refused = match vector["message"].as_str().unwrap() {
            "agentrun.peer.v1.RangeRead" => RangeRead::decode(encoded.as_slice()).is_err(),
            "agentrun.peer.v1.RangeAnswer" => RangeAnswer::decode(encoded.as_slice()).is_err(),
            other => panic!("a vector of {other}"),
        };
        assert!(refused, "{}", vector["name"]);
    }
}
