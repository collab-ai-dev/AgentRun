#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

use agentrun_identity::{ChainIdentity, SandboxId};

use super::*;
use crate::engine::Access;
use crate::entry::owners::{Except, object_path};
use crate::metrics::Holder;
use crate::testing::{FakeNode, mutation, rounds_chain};

/// A paused sandbox whose checkpoint is a held capture's diff that owes its encode over `parent`.
pub(crate) fn owed_over(node: &FakeNode, parent: ChainIdentity) -> (SandboxId, ArtifactId) {
    let id = node.create();
    let pause = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    let paused = node.engine().pause(id, pause).unwrap();
    let artifact = paused.checkpoint().unwrap();
    node.owe_over_rounds(id, artifact, parent);
    (id, artifact)
}

fn pass(node: &FakeNode) -> OwedEncodes {
    node.engine().settle_owed_encodes(&|| false)
}

fn encoded(node: &FakeNode) -> Vec<ChainIdentity> {
    node.publisher.state.lock().stop_chains.clone()
}

/// Whether an owed encode, or the checkpoint it made, keeps the pages of `chain`.
fn keeps(node: &FakeNode, chain: ChainIdentity) -> bool {
    let object = crate::entry::memory_bases::tests::data_of(node, chain);
    let name = agentrun_artifact_format::ObjectName::parse(&object).unwrap();
    let holders = node.engine().core.holders(Except::Nothing).unwrap().named;
    holders.iter().any(|named| {
        named.holder == Holder::MemoryEncode && named.paths.contains(&object_path(&name))
    })
}

#[test]
fn a_capture_that_nobody_asks_for_is_encoded_after_the_node_s_start() {
    let mut node = FakeNode::new();
    let parent = rounds_chain(&node);
    let (id, artifact) = owed_over(&node, parent);
    assert!(keeps(&node, parent), "its encode reads that chain");
    node.restart();
    let report = pass(&node);
    assert_eq!((report.settled, report.pending), (1, 0), "{report:?}");
    assert_eq!(report.next, None);
    assert_eq!(
        node.publisher.state.lock().stop_encodes,
        [(artifact, parent)]
    );
    let chain = encoded(&node)[0];
    let engine = node.engine();
    assert_eq!(
        engine.installed_memory_chain(artifact).unwrap(),
        Some(chain)
    );
    assert_eq!(engine.sandbox_memory_chain(id), Some(chain));
    assert!(engine.pending_memory_encodes().unwrap().is_empty());
    assert!(keeps(&node, chain), "the checkpoint's memory is that chain");
    assert!(!keeps(&node, parent));
}

#[test]
fn the_node_s_loop_encodes_what_its_start_finds() {
    let node = FakeNode::new();
    let (_, artifact) = owed_over(&node, rounds_chain(&node));
    let engine = node.engine();
    let background = engine.start_background().unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while engine.installed_memory_chain(artifact).unwrap().is_none() {
        assert!(Instant::now() < until, "nothing encoded it");
        std::thread::sleep(Duration::from_millis(5));
    }
    background.stop();
    assert_eq!(encoded(&node).len(), 1);
}

#[test]
fn an_encode_that_fails_is_tried_later_each_time_and_then_waits_for_a_caller() {
    let node = FakeNode::new();
    let (_, artifact) = owed_over(&node, rounds_chain(&node));
    let engine = node.engine();
    node.publisher.state.lock().stop_encode_fails = RETRIES + 2;
    let mut waits = Vec::new();
    loop {
        let report = pass(&node);
        assert_eq!((report.failed, report.pending), (1, 1), "{report:?}");
        let Some(next) = report.next else {
            assert_eq!(report.given_up, 1);
            break;
        };
        assert_eq!(report.given_up, 0);
        waits.push(next.as_secs());
        node.clock.advance(millis(next) - 1);
        assert_eq!(pass(&node).failed, 0, "not before it is due");
        node.clock.advance(1);
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 32]);
    node.clock.advance(3_600_000);
    let report = pass(&node);
    assert_eq!((report.failed, report.given_up), (0, 1), "{report:?}");
    assert_eq!(report.oldest, Duration::from_secs(3_600 + 63));

    // A caller tries at once, as often as it asks.
    assert!(engine.chain_over_rounds(artifact).is_err());
    assert!(encoded(&node).is_empty());
    let chain = engine.chain_over_rounds(artifact).unwrap();
    assert_eq!(chain, Some(encoded(&node)[0]));
    assert_eq!(pass(&node), OwedEncodes::default());
}

#[test]
fn an_encode_never_waits_for_a_sandbox_that_another_call_holds() {
    let node = FakeNode::new();
    let (id, artifact) = owed_over(&node, rounds_chain(&node));
    let engine = node.engine();
    let held = engine.core.lock(id, Access::Recovery).unwrap();
    let report = pass(&node);
    assert_eq!((report.settled, report.failed), (0, 0), "{report:?}");
    assert_eq!((report.pending, report.given_up), (1, 0), "{report:?}");
    assert_eq!(report.next, Some(Duration::from_secs(1)));
    // Who holds the sandbox has the chain that was selected.
    let chain = encoded(&node)[0];
    assert!(keeps(&node, chain));
    assert_eq!(engine.chain_over_rounds(artifact).unwrap(), Some(chain));
    assert_eq!(engine.sandbox_memory_chain(id), None);
    drop(held);
    assert_eq!(pass(&node).settled, 1);
    assert_eq!(engine.sandbox_memory_chain(id), Some(chain));
    assert_eq!(encoded(&node).len(), 1, "it is encoded once");
}

#[test]
fn an_encode_that_names_no_chain_is_left_to_who_owed_it() {
    let node = FakeNode::new();
    let id = node.create();
    let engine = node.engine();
    let (_, artifact) = owed_over(&node, rounds_chain(&node));
    engine.chain_over_rounds(artifact).unwrap();
    engine
        .owe_memory_encode(artifact, id, agentrun_node_store::EncodeOwner::Pause)
        .unwrap();
    let report = pass(&node);
    assert_eq!((report.pending, report.given_up), (1, 1), "{report:?}");
    assert_eq!((report.failed, report.next), (0, None), "{report:?}");
    assert_eq!(encoded(&node).len(), 1);
}

#[test]
fn a_pause_that_ends_takes_its_encode_with_it() {
    let node = FakeNode::new();
    let (id, _) = owed_over(&node, rounds_chain(&node));
    node.engine().kill(id, mutation()).unwrap();
    assert_eq!(pass(&node), OwedEncodes::default());
    assert!(encoded(&node).is_empty());
}
