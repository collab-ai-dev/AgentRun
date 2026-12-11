#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_guest_wire::operations::{ReclaimResult, ReclaimStep};
use agentrun_node_store::NodeState;

use crate::metrics::{METRICS, PHASES, PhaseLabel};
use crate::testing::{FakeNode, mutation};
use crate::{PauseRequest, SnapshotRequest};

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// The capture trims asked of `sandbox`'s guest so far.
fn trims(node: &FakeNode, sandbox: agentrun_identity::SandboxId) -> Vec<Vec<ReclaimStep>> {
    node.guest
        .script
        .lock()
        .reclaims
        .iter()
        .filter(|(of, key, _)| *of == sandbox && key.ends_with(":capture-trim"))
        .map(|(_, _, steps)| steps.clone())
        .collect()
}

#[test]
fn a_pause_a_snapshot_and_a_fork_source_trim_the_guest_first() {
    let node = FakeNode::new();
    let before = PHASES.phase_count(PhaseLabel::CaptureTrim);
    let snapshotted = node.create();
    node.engine()
        .snapshot(
            snapshotted,
            SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap();
    assert_eq!(trims(&node, snapshotted), vec![vec![ReclaimStep::Fstrim]]);

    let paused = node.create();
    node.engine().pause(paused, pause()).unwrap();
    assert_eq!(trims(&node, paused), vec![vec![ReclaimStep::Fstrim]]);

    let source = node.create();
    node.engine()
        .fork(
            source,
            crate::ForkRequest {
                mutation: mutation(),
                count: 1,
                hook_timeout_ms: None,
                child: node.boot_request(crate::testing::sandbox()),
            },
        )
        .unwrap();
    assert_eq!(trims(&node, source), vec![vec![ReclaimStep::Fstrim]]);
    assert!(PHASES.phase_count(PhaseLabel::CaptureTrim) >= before + 3);
}

#[test]
fn a_trim_that_does_not_run_never_fails_its_capture() {
    let node = FakeNode::new();
    node.guest
        .script
        .lock()
        .reclaim_answers
        .insert(ReclaimStep::Fstrim, ReclaimResult::Failed);
    let before = METRICS.capture_trims_unfinished_total.get(());
    let id = node.create();
    node.engine().pause(id, pause()).unwrap();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    assert!(METRICS.capture_trims_unfinished_total.get(()) > before);
}
