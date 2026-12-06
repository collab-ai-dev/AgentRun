#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::Ordering;

use agentrun_identity::{ArtifactId, ChainIdentity};

use super::*;
use crate::testing::{FakeNode, memory_chain, tenant};

/// A node that lays parts and holds the image of the chain of one generation of fill 7.
fn imaged() -> FakeNode {
    let node = FakeNode::layered();
    node.remote.serves_flattens.store(true, Ordering::SeqCst);
    let engine = node.engine();
    let base = memory_chain(&node, true, &[7]);
    engine.core.flat_builds.note(base, tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    node
}

/// Places the round whose chain is `chain` as the prefetch does, on this thread.
fn round(node: &FakeNode, artifact: ArtifactId, chain: ChainIdentity) {
    let core = &node.engine().core;
    let (manifest, document) = core.chain_document(chain).unwrap();
    place_round(core, artifact, chain, &manifest, &document);
}

fn last_job(node: &FakeNode) -> FlattenJob {
    node.remote.flattens.lock().last().cloned().unwrap()
}

fn staging_files(node: &FakeNode) -> usize {
    let staging = node
        .engine()
        .core
        .parts
        .root()
        .join(crate::flat::STAGING_DIR);
    std::fs::read_dir(staging).map_or(0, |entries| entries.count())
}

#[test]
fn rounds_fill_a_layer_over_the_image_and_the_restore_seals_it_as_the_part() {
    let node = imaged();
    let core = &node.engine().core;
    let artifact = ArtifactId::new_v7(false, tenant());
    let first = memory_chain(&node, true, &[7, 9]);
    round(&node, artifact, first);
    assert_eq!(core.round_parts.staged(), 1);
    let job = last_job(&node);
    assert_eq!(job.onto.as_ref().unwrap().generations, vec![1]);
    assert!(
        job.keep_writable,
        "a step that does not seal leaves the layer writable"
    );
    let into = job.into.as_ref().unwrap();
    assert_eq!(into.chain, first.to_string());
    assert_eq!(
        into.steps,
        Some(LayerSteps {
            first: 1,
            seal: false
        })
    );
    // The second round places only what it adds.
    let second = memory_chain(&node, true, &[7, 9, 11]);
    round(&node, artifact, second);
    let job = last_job(&node);
    assert_eq!(job.onto.as_ref().unwrap().generations, vec![2]);
    assert_eq!(
        job.into.as_ref().unwrap().payload,
        into.payload,
        "the same layer"
    );
    // The restore places the stop's generation, seals and installs the part, then maps it.
    let stopped = memory_chain(&node, true, &[7, 9, 11, 13]);
    assert!(
        core.plan_flat(Some(stopped)).is_none(),
        "no part before the restore's seal"
    );
    finish(core, artifact, stopped);
    let job = last_job(&node);
    assert_eq!(job.onto.as_ref().unwrap().generations, vec![3]);
    assert!(!job.keep_writable);
    assert_eq!(
        job.into.as_ref().unwrap().steps,
        Some(LayerSteps {
            first: 1,
            seal: true
        })
    );
    assert_eq!(core.round_parts.staged(), 0);
    assert_eq!(staging_files(&node), 0);
    let offer = core
        .plan_flat(Some(stopped))
        .expect("the image and the rounds' part");
    assert_eq!(offer.generations, 1);
    let part = offer.part.unwrap();
    assert_eq!((part.chain, part.first, part.last), (stopped, 1, 3));
}

#[test]
fn a_chain_over_no_image_stages_nothing_and_its_restore_finds_no_part() {
    let node = FakeNode::layered();
    node.remote.serves_flattens.store(true, Ordering::SeqCst);
    let core = &node.engine().core;
    let artifact = ArtifactId::new_v7(false, tenant());
    round(&node, artifact, memory_chain(&node, true, &[5, 9]));
    assert_eq!(core.round_parts.staged(), 0);
    assert!(node.remote.flattens.lock().is_empty());
    let stopped = memory_chain(&node, true, &[5, 9, 13]);
    finish(core, artifact, stopped);
    assert!(
        node.remote.flattens.lock().is_empty(),
        "no whole placement holds the restore"
    );
    assert!(core.parts.find(stopped, 1, 2).is_none());
}

#[test]
fn a_failed_placement_removes_the_layer_and_a_later_round_starts_again() {
    let node = imaged();
    let core = &node.engine().core;
    let artifact = ArtifactId::new_v7(false, tenant());
    let first = memory_chain(&node, true, &[7, 9]);
    // A bitmap the decode reads is gone: the flatten fails.
    let (_, document) = core.chain_document(first).unwrap();
    let state = node
        .settings
        .data_dir
        .join("published")
        .join("objects")
        .join(document.generations[1].zero.name.to_string());
    let held = std::fs::read(&state).unwrap();
    std::fs::remove_file(&state).unwrap();
    round(&node, artifact, first);
    assert_eq!(core.round_parts.staged(), 0);
    assert_eq!(staging_files(&node), 0);
    // The next round makes a layer again and places every generation above the image.
    std::fs::write(&state, held).unwrap();
    round(&node, artifact, memory_chain(&node, true, &[7, 9, 11]));
    assert_eq!(core.round_parts.staged(), 1);
    assert_eq!(last_job(&node).onto.unwrap().generations, vec![1, 2]);
}

#[test]
fn a_restore_waits_a_second_for_a_placement_still_running_then_takes_its_own_memory() {
    let node = imaged();
    let core = &node.engine().core;
    let artifact = ArtifactId::new_v7(false, tenant());
    round(&node, artifact, memory_chain(&node, true, &[7, 9]));
    let stopped = memory_chain(&node, true, &[7, 9, 11]);
    let slot = core.round_parts.existing(artifact).unwrap();
    let placing = slot.lock();
    let started = Instant::now();
    finish(core, artifact, stopped);
    assert!(started.elapsed() >= FINISH_WAIT);
    drop(placing);
    assert!(core.parts.find(stopped, 1, 2).is_none());
    assert_eq!(
        core.round_parts.staged(),
        1,
        "the layer is left to the sweep"
    );
}

#[test]
fn a_layer_no_round_or_restore_touched_is_swept() {
    let node = imaged();
    let core = &node.engine().core;
    let artifact = ArtifactId::new_v7(false, tenant());
    round(&node, artifact, memory_chain(&node, true, &[7, 9]));
    sweep(core);
    assert_eq!(core.round_parts.staged(), 1, "a fresh layer stays");
    {
        let slot = core.round_parts.existing(artifact).unwrap();
        let mut staged = slot.lock();
        let layer = staged.as_mut().unwrap();
        layer.touched = Instant::now()
            .checked_sub(STAGED_MOST + Duration::from_secs(1))
            .unwrap();
    }
    sweep(core);
    assert_eq!(core.round_parts.staged(), 0);
    assert_eq!(staging_files(&node), 0);
    assert!(core.round_parts.existing(artifact).is_none());
}
