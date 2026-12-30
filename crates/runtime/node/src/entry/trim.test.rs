#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_node_store::{ExpiryAction, NodeState};

use super::*;
use crate::subsystems::TemplateHooks;
use crate::testing::{FakeNode, mutation, sandbox};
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
fn trims(node: &FakeNode, sandbox: SandboxId) -> Vec<Vec<ReclaimStep>> {
    node.guest
        .script
        .lock()
        .reclaims
        .iter()
        .filter(|(of, key, _)| *of == sandbox && key.contains(":capture-trim"))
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
    node.engine().resume(paused, mutation()).unwrap();
    assert_eq!(trims(&node, paused).len(), 1, "a resume asks for none");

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

#[test]
fn a_repeated_request_has_its_guest_trim_nothing() {
    let node = FakeNode::new();
    let id = node.create();
    let request = SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let first = node.engine().snapshot(id, request).unwrap();
    let again = node.engine().snapshot(id, request).unwrap();
    assert_eq!(again.artifact_id, first.artifact_id);
    let cut = mutation();
    let accepted = node.engine().checkpoint_rootfs(id, cut).unwrap();
    let replayed = node.engine().checkpoint_rootfs(id, cut).unwrap();
    assert_eq!(replayed.blocks, accepted.blocks);
    assert_eq!(trims(&node, id).len(), 2, "one for each capture");
}

#[test]
fn the_nodes_own_pauses_trim_the_guest_first() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.default_idle_secs = 60;
    });
    let engine = node.engine();
    let idle = node.create();
    let mut request = node.boot_request(sandbox());
    let expiring = request.sandbox_id;
    request.lifecycle.on_expiry = ExpiryAction::Pause;
    request.lifecycle.ttl_secs = Some(60);
    request.lifecycle.idle_timeout_secs = Some(0);
    engine.create(request).unwrap();
    let mut request = node.boot_request(sandbox());
    let ending = request.sandbox_id;
    request.lifecycle.ttl_secs = Some(60);
    request.lifecycle.idle_timeout_secs = Some(0);
    engine.create(request).unwrap();
    engine.sweep();
    assert_eq!(trims(&node, idle).len(), 0, "not idle yet");

    node.clock.advance(61_000);
    assert_eq!(engine.sweep().own_pauses, 2);
    for paused in [idle, expiring] {
        assert_eq!(engine.get(paused).unwrap().state(), NodeState::Paused);
        assert_eq!(trims(&node, paused), vec![vec![ReclaimStep::Fstrim]]);
    }
    assert_eq!(
        trims(&node, ending).len(),
        0,
        "one that ends is not captured"
    );
}

#[test]
fn a_trim_that_comes_while_one_runs_takes_that_one_for_its_own() {
    let trims = Trims::default();
    let (one, other) = (sandbox(), sandbox());
    let long = Duration::from_secs(60);
    std::thread::scope(|scope| {
        let (begun, begins) = std::sync::mpsc::channel();
        let (end, ends) = std::sync::mpsc::channel::<()>();
        let trims = &trims;
        let first = scope.spawn(move || {
            trims.run(one, long, || {
                begun.send(()).unwrap();
                ends.recv().unwrap();
                1
            })
        });
        begins.recv().unwrap();
        // Another guest's waits for nobody, and nobody waits past its own bound.
        assert_eq!(trims.run(other, long, || 2), Some(2));
        assert_eq!(trims.run(one, Duration::from_millis(5), || 3), None);
        let second = scope.spawn(move || trims.run(one, long, || 4));
        end.send(()).unwrap();
        assert_eq!(first.join().unwrap(), Some(1));
        // It joined the first, or came when that one had ended.
        assert!(matches!(second.join().unwrap(), None | Some(4)));
    });
    assert!(trims.running.lock().is_empty());
    assert_eq!(trims.run(one, long, || 5), Some(5));
}

#[test]
fn a_round_goes_on_until_the_guest_swept_every_range() {
    let node = FakeNode::new();
    let id = node.create();
    let core = &node.engine().core;
    trim_whole_before_capture(core, id, OperationId::new_create());
    assert_eq!(trims(&node, id).len(), 1);

    let answers = |answer| {
        let mut script = node.guest.script.lock();
        script.reclaim_answers.insert(ReclaimStep::Fstrim, answer);
    };
    answers(ReclaimResult::Failed);
    trim_whole_before_capture(core, id, OperationId::new_create());
    assert_eq!(trims(&node, id).len(), 2, "a failed one is not asked again");

    answers(ReclaimResult::TimedOut);
    let round = OperationId::new_create();
    std::thread::scope(|scope| {
        scope.spawn(|| trim_whole_before_capture(core, id, round));
        while trims(&node, id).len() < 4 {
            std::thread::yield_now();
        }
        answers(ReclaimResult::Ran);
    });
    let keys: Vec<String> = {
        let script = node.guest.script.lock();
        let of_round = |key: &&String| key.starts_with(&round.to_string());
        let keys = script.reclaims.iter().map(|(_, key, _)| key);
        keys.filter(of_round).cloned().collect()
    };
    let mut apart = keys.clone();
    apart.dedup();
    assert!(keys.len() >= 2 && apart == keys, "{keys:?}");
}
