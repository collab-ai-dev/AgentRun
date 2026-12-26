use super::*;

fn deflate(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(1));
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn report() -> StateReport {
    StateReport {
        state_seq: 7,
        base_seq: 0,
        beat_seq: 3,
        ..StateReport::default()
    }
}

#[test]
fn a_compressed_report_inflates_to_its_message() {
    let inner = report().encode_to_vec();
    let compressed = CompressedFact {
        kind: FactKind::State as i32,
        uncompressed_bytes: inner.len() as u32,
        data: deflate(&inner),
    };
    assert_eq!(inflate(&compressed).unwrap(), FactPayload::state(report()));
}

#[test]
fn a_lying_size_is_refused() {
    let inner = report().encode_to_vec();
    for promised in [inner.len() as u32 - 1, inner.len() as u32 + 1, 0] {
        let compressed = CompressedFact {
            kind: FactKind::State as i32,
            uncompressed_bytes: promised,
            data: deflate(&inner),
        };
        assert!(inflate(&compressed).is_err(), "promised {promised}");
    }
}

#[test]
fn a_promise_over_8_mib_is_refused_before_inflating() {
    let compressed = CompressedFact {
        kind: FactKind::Inventory as i32,
        uncompressed_bytes: MAX_INFLATED_BYTES + 1,
        // Not even a zlib stream: the size is refused first.
        data: vec![0; 4],
    };
    assert!(inflate(&compressed).is_err());
}

#[test]
fn an_unknown_kind_and_bad_data_are_refused() {
    let compressed = CompressedFact {
        kind: 0,
        uncompressed_bytes: 0,
        data: deflate(b""),
    };
    assert!(inflate(&compressed).is_err());
    let compressed = CompressedFact {
        kind: FactKind::Roster as i32,
        uncompressed_bytes: 4,
        data: b"not zlib".to_vec(),
    };
    assert!(inflate(&compressed).is_err());
    // A valid stream of bytes that are not the named message.
    let compressed = CompressedFact {
        kind: FactKind::Roster as i32,
        uncompressed_bytes: 3,
        data: deflate(&[0xff, 0xff, 0xff]),
    };
    assert!(inflate(&compressed).is_err());
}

#[test]
fn the_vector_of_a_compressed_state_with_a_lying_size_is_refused() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/fact-plane/messages.valid.json");
    let items: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let item = items
        .iter()
        .find(|item| item["name"] == "a compressed state")
        .unwrap();
    let bytes = hex::decode(item["bytes_hex"].as_str().unwrap()).unwrap();
    let fact = crate::node::v1::NodeFact::decode(bytes.as_slice()).unwrap();
    let Some(crate::node::v1::node_fact::Payload::Compressed(compressed)) = fact.payload else {
        panic!("not a compressed fact");
    };
    assert_eq!(compressed.uncompressed_bytes, 600);
    assert!(inflate(&compressed).is_err());
}

#[test]
fn a_large_payload_is_compressed_and_a_small_one_is_not() {
    let small = FactPayload::state(report());
    assert_eq!(compress(&small).unwrap(), None);
    let mut large = report();
    large.tenant_dict = (0..64)
        .map(|ordinal| crate::node::v1::TenantDictEntry {
            ordinal,
            tenant_id: "aaaaaaaa".to_owned(),
        })
        .collect();
    let large = FactPayload::state(large);
    let compressed = compress(&large).unwrap().unwrap();
    assert_eq!(compressed.kind, FactKind::State as i32);
    assert!(compressed.data.len() < compressed.uncompressed_bytes as usize);
    assert_eq!(inflate(&compressed).unwrap(), large);
}

#[test]
fn a_payload_at_the_limit_or_that_does_not_shrink_travels_as_it_is() {
    // A report of exactly the limit, and one byte more, both of bytes that shrink well.
    let of = |bytes: usize| {
        let mut report = report();
        let entry = |tenant_id: String| crate::node::v1::TenantDictEntry {
            ordinal: 0,
            tenant_id,
        };
        report.tenant_dict = vec![entry(String::new())];
        let mut text = bytes;
        loop {
            report.tenant_dict[0].tenant_id = "a".repeat(text);
            let len = report.encoded_len();
            if len <= bytes {
                assert_eq!(len, bytes, "the lengths' own bytes stand still here");
                return FactPayload::state(report);
            }
            text -= len - bytes;
        }
    };
    assert_eq!(compress(&of(COMPRESS_OVER_BYTES)).unwrap(), None);
    assert!(compress(&of(COMPRESS_OVER_BYTES + 1)).unwrap().is_some());
    // Bytes with no pattern grow under deflate.
    let mut draw = 0x9e37_79b9_7f4a_7c15_u64;
    let noise = std::iter::repeat_with(|| {
        draw ^= draw << 13;
        draw ^= draw >> 7;
        draw ^= draw << 17;
        draw.to_le_bytes()[3]
    });
    let noise = FactPayload::roster(crate::node::v1::RosterDelta {
        digest: noise.take(4 * COMPRESS_OVER_BYTES).collect(),
        ..crate::node::v1::RosterDelta::default()
    });
    assert_eq!(compress(&noise).unwrap(), None);
}
