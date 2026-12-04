use agentrun_node_channel::remote::v1 as wire;
use sha2::{Digest, Sha256};

use super::HeldIndex;
use crate::metrics::METRICS;

fn digest(seed: u8) -> Vec<u8> {
    Sha256::digest([seed]).to_vec()
}

fn entry(manifest: u8, objects: &[u8]) -> wire::HeldManifest {
    wire::HeldManifest {
        manifest: digest(manifest),
        objects: objects.iter().map(|o| digest(*o)).collect(),
        canonical_manifest: None,
    }
}

fn update(epoch: u64, seq: u64, replace: bool) -> wire::HeldManifests {
    wire::HeldManifests {
        at: Some(wire::HeldPosition { epoch, seq }),
        replace,
        learned: Vec::new(),
        forgotten: Vec::new(),
        deleted: Vec::new(),
    }
}

#[test]
fn a_whole_statement_replaces_the_index() {
    let mut index = HeldIndex::new();
    let mut whole = update(3, 10, true);
    whole.learned = vec![entry(1, &[10, 11]), entry(2, &[12])];
    let applied = index.apply(&whole);
    assert!(applied.applied);
    assert_eq!(applied.position, (3, 10));
    assert_eq!(index.len(), 2);
    let mut again = update(4, 0, true);
    again.learned = vec![entry(5, &[1])];
    index.apply(&again);
    assert_eq!(index.len(), 1);
}

#[test]
fn a_step_applies_only_one_past_the_position() {
    let mut index = HeldIndex::new();
    index.apply(&update(3, 10, true));
    let mut gap = update(3, 12, false);
    gap.learned = vec![entry(1, &[1])];
    let applied = index.apply(&gap);
    assert!(!applied.applied);
    assert_eq!(
        applied.position,
        (3, 10),
        "the position is answered either way"
    );
    assert!(index.is_empty());
    let mut other_epoch = update(4, 11, false);
    other_epoch.learned = vec![entry(1, &[1])];
    assert!(!index.apply(&other_epoch).applied);
    let mut next = update(3, 11, false);
    next.learned = vec![entry(1, &[1])];
    assert!(index.apply(&next).applied);
    assert_eq!(index.position(), (3, 11));
    assert_eq!(index.len(), 1);
}

#[test]
fn a_step_before_any_statement_is_not_applied() {
    let mut index = HeldIndex::new();
    assert!(!index.apply(&update(0, 1, false)).applied);
}

#[test]
fn deleted_objects_leave_every_entry_and_an_empty_entry_goes() {
    let mut index = HeldIndex::new();
    let mut whole = update(1, 1, true);
    whole.learned = vec![entry(1, &[10, 11]), entry(2, &[11])];
    index.apply(&whole);
    let mut step = update(1, 2, false);
    step.deleted = vec![digest(11)];
    index.apply(&step);
    assert_eq!(index.len(), 1);
    let mut step = update(1, 3, false);
    step.forgotten = vec![digest(1)];
    index.apply(&step);
    assert!(index.is_empty());
}

#[test]
fn an_entry_that_cannot_be_read_is_refused_and_the_rest_applies() {
    let before = METRICS.held_manifests_refused_total.value();
    let mut index = HeldIndex::new();
    let mut whole = update(1, 1, true);
    let mut forged = entry(1, &[10]);
    forged.canonical_manifest = Some(b"{\"not\":\"the manifest\"}".to_vec());
    let mut short = entry(2, &[10]);
    short.manifest.truncate(31);
    whole.learned = vec![forged, short, entry(3, &[10])];
    let applied = index.apply(&whole);
    assert!(applied.applied);
    assert_eq!(applied.refused, 2);
    assert_eq!(index.len(), 1);
    assert!(METRICS.held_manifests_refused_total.value() >= before + 2);
}
