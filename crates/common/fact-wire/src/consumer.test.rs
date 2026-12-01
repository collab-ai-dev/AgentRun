use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use prost::Message;

use super::*;
use crate::test_support::{self, full_report, key};

fn fact(sequence: u64, payload: facts::node_fact::Payload) -> facts::NodeFact {
    facts::NodeFact {
        sequence,
        payload: Some(payload),
    }
}

fn opened(reads_roster: bool) -> FactConsumer {
    let mut consumer = FactConsumer::new(key("node-a", 1), reads_roster);
    let event = consumer
        .accept(&fact(
            1,
            facts::node_fact::Payload::Inventory(test_support::inventory("node-a", 1)),
        ))
        .unwrap();
    assert!(matches!(event, FactEvent::Inventory { opening: true, .. }));
    consumer
        .accept(&fact(
            2,
            facts::node_fact::Payload::State(full_report(1, 1, &[], &[])),
        ))
        .unwrap();
    consumer
}

#[test]
fn nothing_decodes_before_the_opening_inventory() {
    let mut consumer = FactConsumer::new(key("node-a", 1), false);
    assert!(
        consumer
            .accept(&fact(
                1,
                facts::node_fact::Payload::State(full_report(1, 1, &[], &[]))
            ))
            .is_err()
    );
    let mut consumer = FactConsumer::new(key("node-a", 1), false);
    assert!(
        consumer
            .accept(&fact(
                1,
                facts::node_fact::Payload::Inventory(test_support::inventory("node-b", 1))
            ))
            .is_err()
    );
}

#[test]
fn a_placement_channel_opens_with_an_inventory_and_a_full_report() {
    let consumer = opened(false);
    assert!(consumer.is_open());
    assert_eq!(consumer.state().state_seq(), 1);
}

#[test]
fn a_fact_stream_also_waits_for_its_roster_reset() {
    let mut consumer = opened(true);
    assert!(!consumer.is_open());
    let reset = facts::RosterDelta {
        from_seq: 0,
        to_seq: 1,
        reset: true,
        count: 0,
        digest: vec![0; 16],
        ..facts::RosterDelta::default()
    };
    let event = consumer
        .accept(&fact(3, facts::node_fact::Payload::Roster(reset.clone())))
        .unwrap();
    assert!(matches!(
        event,
        FactEvent::Roster(RosterOutcome::Reset { .. })
    ));
    assert!(consumer.is_open());
    // The placement channel carries no roster.
    let mut channel = opened(false);
    assert!(channel.apply(&FactPayload::roster(reset)).is_err());
}

#[test]
fn a_sequence_that_does_not_rise_is_refused() {
    let mut consumer = opened(false);
    let beat = facts::StateReport {
        state_seq: 2,
        base_seq: 1,
        beat_seq: 2,
        ..facts::StateReport::default()
    };
    assert!(
        consumer
            .accept(&fact(2, facts::node_fact::Payload::State(beat.clone())))
            .is_err()
    );
    assert!(
        consumer
            .accept(&fact(9, facts::node_fact::Payload::State(beat)))
            .is_ok()
    );
    assert!(
        consumer
            .accept(&facts::NodeFact {
                sequence: 10,
                payload: None
            })
            .is_err()
    );
}

#[test]
fn a_compressed_report_applies_like_a_plain_one() {
    let mut consumer = opened(false);
    let beat = facts::StateReport {
        state_seq: 2,
        base_seq: 1,
        beat_seq: 2,
        ..facts::StateReport::default()
    };
    let bytes = beat.encode_to_vec();
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(1));
    encoder.write_all(&bytes).unwrap();
    let compressed = facts::CompressedFact {
        kind: facts::FactKind::State as i32,
        uncompressed_bytes: bytes.len() as u32,
        data: encoder.finish().unwrap(),
    };
    let event = consumer
        .accept(&fact(3, facts::node_fact::Payload::Compressed(compressed)))
        .unwrap();
    assert!(matches!(event, FactEvent::State(_)));
    assert_eq!(consumer.state().state_seq(), 2);
}

#[test]
fn an_older_inventory_is_refused_and_a_new_catalog_drops_the_state() {
    let mut consumer = opened(false);
    let mut older = test_support::inventory("node-a", 1);
    older.inventory_revision = 0;
    assert!(
        consumer
            .accept(&fact(3, facts::node_fact::Payload::Inventory(older)))
            .is_err()
    );
    let mut newer = test_support::inventory("node-a", 1);
    newer.inventory_revision = 2;
    newer.catalog.as_mut().unwrap().descriptors.pop();
    let event = consumer
        .accept(&fact(4, facts::node_fact::Payload::Inventory(newer)))
        .unwrap();
    assert!(matches!(event, FactEvent::Inventory { opening: false, .. }));
    assert!(!consumer.is_open());
}

#[test]
fn a_gap_keeps_the_last_state() {
    let mut consumer = opened(false);
    let wrong_base = facts::StateReport {
        state_seq: 3,
        base_seq: 2,
        beat_seq: 3,
        ..facts::StateReport::default()
    };
    let event = consumer
        .accept(&fact(3, facts::node_fact::Payload::State(wrong_base)))
        .unwrap();
    assert!(matches!(event, FactEvent::Gap(_)));
    assert!(consumer.is_open());
    assert_eq!(consumer.state().state_seq(), 1);
    consumer.drop_state();
    assert!(!consumer.is_open());
}
