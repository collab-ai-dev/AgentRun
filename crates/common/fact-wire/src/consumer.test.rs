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
fn a_roster_opens_no_stream_and_a_compressed_one_applies_like_a_plain_one() {
    let tag = agentrun_identity::NodeTag::parse("node0001").unwrap();
    let mut roster = test_support::Roster::new(tag);
    let rows: Vec<_> = (0..200)
        .map(|n| test_support::Row {
            sandbox: agentrun_identity::SandboxId::new(test_support::tenant(0), n, tag),
            state: 3,
            tenancy: 1,
            seq: 1,
        })
        .collect();
    roster.change(&rows, &[]);
    let facts::node_fact::Payload::Roster(reset) = roster.reset() else {
        panic!("not a roster");
    };
    let mut early = FactConsumer::new(key("node-a", 1), true);
    let first = facts::node_fact::Payload::Roster(reset.clone());
    assert!(early.accept(&fact(1, first)).is_err());
    let compressed = crate::codec::compress(&FactPayload::roster(reset))
        .unwrap()
        .unwrap();
    let mut consumer = opened(true);
    consumer
        .accept(&fact(3, facts::node_fact::Payload::Compressed(compressed)))
        .unwrap();
    assert!(consumer.is_open());
    assert_eq!(consumer.roster().unwrap().len(), 200);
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
    assert!(matches!(event, FactEvent::Gap { first: true, .. }));
    assert!(consumer.is_open());
    assert_eq!(consumer.state().state_seq(), 1);
}

/// The reports of a consumer that lost one, as changes at `beats`: what each made of it.
fn after_a_gap(consumer: &mut FactConsumer, beats: impl IntoIterator<Item = u64>) -> Vec<String> {
    let events = beats.into_iter().enumerate().map(|(index, beat)| {
        let seq = consumer.last_sequence.unwrap() + 1;
        let report = facts::StateReport {
            state_seq: 10 + index as u64,
            base_seq: 9 + index as u64,
            beat_seq: beat,
            ..facts::StateReport::default()
        };
        match consumer.accept(&fact(seq, facts::node_fact::Payload::State(report))) {
            Ok(FactEvent::Gap { first, .. }) => if first { "asks" } else { "waits" }.to_owned(),
            Ok(other) => format!("{other:?}"),
            Err(error) => error.to_string(),
        }
    });
    events.collect()
}

#[test]
fn a_node_that_never_sends_the_full_report_is_refused_at_its_third_beat() {
    let mut consumer = opened(false);
    let seen = after_a_gap(&mut consumer, [2, 2, 3, 4, 4, 5]);
    assert_eq!(seen[..5], ["asks", "waits", "waits", "waits", "waits"]);
    assert_eq!(
        seen[5],
        "the node sent no full report within 3 beats of a gap (the base is not the state held)"
    );
}

#[test]
fn a_full_report_in_time_ends_the_wait_and_the_next_gap_is_asked_for_again() {
    let mut consumer = opened(false);
    assert_eq!(after_a_gap(&mut consumer, [2, 4]), ["asks", "waits"]);
    let late = full_report(20, 4, &[], &[]);
    let event = consumer
        .accept(&fact(
            consumer.last_sequence.unwrap() + 1,
            facts::node_fact::Payload::State(late),
        ))
        .unwrap();
    assert!(matches!(event, FactEvent::State(changes) if changes.full));
    assert_eq!(after_a_gap(&mut consumer, [5, 7]), ["asks", "waits"]);
}

/// One stream with every payload as it is, and one with every payload that can be compressed
/// compressed: both tell the same.
#[test]
fn an_inventory_and_a_roster_that_travel_compressed_say_what_the_plain_ones_say() {
    let tag = agentrun_identity::NodeTag::parse("node0001").unwrap();
    let row = |n: u128| test_support::Row {
        sandbox: agentrun_identity::SandboxId::new(test_support::tenant(0), n, tag),
        state: 3,
        tenancy: 1,
        seq: 1,
    };
    let mut roster = test_support::Roster::new(tag);
    roster.change(&(0..40).map(row).collect::<Vec<_>>(), &[]);
    let mut inventory = test_support::inventory("node-a", 1);
    inventory.origins = (0..200).map(|n| format!("origin-{n:04}")).collect();
    inventory.origins.truncate(crate::limits::ORIGINS);
    let deflated = |kind: facts::FactKind, bytes: Vec<u8>| {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(6));
        encoder.write_all(&bytes).unwrap();
        facts::node_fact::Payload::Compressed(facts::CompressedFact {
            kind: kind as i32,
            uncompressed_bytes: u32::try_from(bytes.len()).unwrap(),
            data: encoder.finish().unwrap(),
        })
    };
    let facts::node_fact::Payload::Roster(reset) = roster.reset() else {
        panic!("not a roster");
    };
    let state = full_report(1, 1, &[], &[]);
    let compressed = [
        deflated(facts::FactKind::Inventory, inventory.encode_to_vec()),
        deflated(facts::FactKind::State, state.encode_to_vec()),
        deflated(facts::FactKind::Roster, reset.encode_to_vec()),
    ];
    let plain = [
        facts::node_fact::Payload::Inventory(inventory),
        facts::node_fact::Payload::State(state),
        facts::node_fact::Payload::Roster(reset),
    ];
    let mut one = FactConsumer::new(key("node-a", 1), true);
    let mut two = FactConsumer::new(key("node-a", 1), true);
    for (n, (plain, compressed)) in plain.into_iter().zip(compressed).enumerate() {
        let sequence = 1 + n as u64;
        let a = one.accept(&fact(sequence, plain)).unwrap();
        let b = two.accept(&fact(sequence, compressed)).unwrap();
        assert_eq!(format!("{a:?}"), format!("{b:?}"));
    }
    assert!(one.is_open() && two.is_open());
    assert_eq!(one.roster().unwrap().len(), 40);
    assert_eq!(one.roster(), two.roster());
    assert_eq!(one.state(), two.state());
}
