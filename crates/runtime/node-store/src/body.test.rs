use sha2::{Digest, Sha256};

use super::{BodyCodec, JsonBody, MAX_BODY_BYTES, SHARD_DICTIONARY, ShardBody};
use crate::examples::{self, DICTIONARY_BYTES, Draw};
use crate::record::{OperationRecord, SandboxRecord};

const TRAIN: &str = "AGENTRUN_TRAIN_SHARD_DICTIONARY";

#[test]
fn the_shipped_dictionary_is_what_the_example_rows_train() {
    let samples = examples::sample_bodies();
    let trained = zstd::dict::from_samples(&samples, DICTIONARY_BYTES).unwrap();
    if std::env::var_os(TRAIN).is_some() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/body/shard.dict");
        std::fs::write(path, &trained).unwrap();
        return;
    }
    assert_eq!(
        hex::encode(Sha256::digest(&trained)),
        hex::encode(Sha256::digest(SHARD_DICTIONARY)),
        "the shipped dictionary is not what the example rows train: run this test with {TRAIN}=1 \
         and move the shard layout number"
    );
}

#[test]
fn a_shard_body_round_trips_and_is_smaller_than_its_json() {
    let mut draw = Draw::new(7);
    let mut json_bytes = 0;
    let mut stored_bytes = 0;
    for _ in 0..64 {
        let row = examples::row(&mut draw);
        let body = BodyCodec::shard("sandboxes", &row.record).unwrap();
        let back: SandboxRecord = body.decode("sandboxes").unwrap();
        assert_eq!(back, row.record);
        json_bytes += serde_json::to_vec(&row.record).unwrap().len();
        stored_bytes += body.as_bytes().len();
    }
    // The dictionary carries the field names: a body is a fraction of its JSON.
    assert!(
        stored_bytes * 2 < json_bytes,
        "{stored_bytes} bytes stored for {json_bytes} bytes of JSON"
    );
}

#[test]
fn an_operation_body_round_trips() {
    let mut draw = Draw::new(8);
    for _ in 0..32 {
        let sandbox = examples::sandbox(&mut draw);
        let op = examples::operation(&mut draw, sandbox);
        let body = BodyCodec::shard("operations", &op.record).unwrap();
        let back: OperationRecord = BodyCodec::Shard
            .decode("operations", body.as_bytes())
            .unwrap();
        assert_eq!(back, op.record);
    }
}

#[test]
fn a_body_of_another_shape_fails_to_decode() {
    let mut draw = Draw::new(9);
    let row = examples::row(&mut draw);
    let mut value = serde_json::to_value(&row.record).unwrap();
    // A field no record has.
    value["unknown_field"] = serde_json::json!(1);
    let body = BodyCodec::shard("sandboxes", &value).unwrap();
    assert!(body.decode::<SandboxRecord>("sandboxes").is_err());
    // A missing field no encoder leaves out.
    let mut value = serde_json::to_value(&row.record).unwrap();
    value.as_object_mut().unwrap().remove("lifecycle");
    let body = BodyCodec::shard("sandboxes", &value).unwrap();
    assert!(body.decode::<SandboxRecord>("sandboxes").is_err());
    // A field the encoder leaves out where it is empty reads back empty.
    let mut record = row.record.clone();
    record.labels.clear();
    record.snapshot = None;
    let value = serde_json::to_value(&record).unwrap();
    assert!(value.get("labels").is_none());
    assert!(value.get("snapshot").is_none());
    let body = BodyCodec::shard("sandboxes", &value).unwrap();
    assert_eq!(body.decode::<SandboxRecord>("sandboxes").unwrap(), record);
}

#[test]
fn a_damaged_or_oversized_body_is_refused() {
    let body = BodyCodec::shard("sandboxes", &serde_json::json!({"a": 1})).unwrap();
    let mut damaged = body.as_bytes().to_vec();
    let last = damaged.len() - 1;
    damaged[last] ^= 0xff;
    damaged.truncate(last);
    assert!(
        BodyCodec::Shard
            .decode::<serde_json::Value>("sandboxes", &damaged)
            .is_err()
    );
    assert!(
        BodyCodec::Shard
            .decode::<serde_json::Value>("sandboxes", b"not zstd")
            .is_err()
    );

    // A frame that declares more than the bound is refused before it is decompressed.
    let big = vec![b' '; MAX_BODY_BYTES + 1];
    let mut compressed = zstd::bulk::compress(&big, 1).unwrap();
    let error = BodyCodec::Shard
        .decode::<serde_json::Value>("sandboxes", &compressed)
        .unwrap_err();
    assert!(error.to_string().contains("above the bound"), "{error}");
    compressed.clear();
    assert!(
        ShardBody::from_stored(compressed)
            .decode::<serde_json::Value>("x")
            .is_err()
    );
}

#[test]
fn a_node_body_is_plain_json() {
    let body = BodyCodec::json("artifacts", &serde_json::json!({"kind": "checkpoint"})).unwrap();
    assert_eq!(body.as_bytes(), br#"{"kind":"checkpoint"}"#);
    let back: serde_json::Value = body.decode("artifacts").unwrap();
    assert_eq!(back["kind"], "checkpoint");
    assert_eq!(JsonBody::empty().as_bytes(), b"{}");
    assert!(
        BodyCodec::Node
            .decode::<serde_json::Value>("artifacts", b"{")
            .is_err()
    );
}

#[test]
fn bodies_encode_on_any_thread() {
    let threads: Vec<_> = (0..4)
        .map(|seed| {
            std::thread::spawn(move || {
                let mut draw = Draw::new(100 + seed);
                for _ in 0..16 {
                    let row = examples::row(&mut draw);
                    let body = BodyCodec::shard("sandboxes", &row.record).unwrap();
                    assert_eq!(
                        body.decode::<SandboxRecord>("sandboxes").unwrap(),
                        row.record
                    );
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}
