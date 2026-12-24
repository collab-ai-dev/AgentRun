#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::Tenancy;
use agentrun_launch::RefusalCode;
use agentrun_node_store::{NodeState, PreparedRow, WriterUse};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::{DiscardOutcome, FenceOutcome, RestoreStatus};
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{
    ArchivedLease, Clock, EngineError, KillOutcome, PauseRequest, StartOptions, StartSource,
};

/// A sandbox of the node archived: its row ended, its checkpoint a kept copy.
fn archived(node: &FakeNode) -> (agentrun_identity::SandboxId, agentrun_identity::ArtifactId) {
    let id = node.create();
    let paused = node
        .engine()
        .pause(
            id,
            PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: true,
            },
        )
        .unwrap();
    for _ in 0..6 {
        node.clock.advance(1_000);
        node.engine().run_chores();
        node.engine().run_archives();
        for status in node.engine().owed_publications().unwrap() {
            node.engine().turn_publication(status.artifact_id).unwrap();
        }
    }
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    (id, paused.checkpoint().unwrap())
}

fn lease(node: &FakeNode, tenancy: u64) -> ArchivedLease {
    ArchivedLease {
        tenancy: Tenancy(tenancy),
        lease_until_ms: node.clock.now_ms() + 900_000,
        execution: None,
    }
}

fn restore_request(
    node: &FakeNode,
    id: agentrun_identity::SandboxId,
    artifact: agentrun_identity::ArtifactId,
) -> crate::CreateRequest {
    let mut request = node.boot_request(id);
    request.source = StartSource::Checkpoint {
        artifact_id: artifact,
    };
    request.digest = agentrun_identity::SemanticDigest::of_bytes(b"archived resume");
    request
}

#[test]
fn an_archived_sandbox_is_restored_at_its_tenancy_from_the_kept_copy() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    assert_eq!(
        node.engine().restore_status(id, Tenancy(1)).unwrap(),
        RestoreStatus::Unknown
    );
    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions::default(),
        )
        .unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(restored.sandbox.entry().record.tenancy, Tenancy(1));
    assert_eq!(
        node.engine().restore_status(id, Tenancy(1)).unwrap(),
        RestoreStatus::Running
    );
    // A fence of the tenancy finds the run restored.
    assert_eq!(
        node.engine().fence_restore(id, Tenancy(1)).unwrap(),
        FenceOutcome::Restored
    );
}

#[test]
fn a_fence_refuses_every_restore_at_its_tenancy_or_below() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    assert_eq!(
        node.engine().fence_restore(id, Tenancy(1)).unwrap(),
        FenceOutcome::Fenced
    );
    let error = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions::default(),
        )
        .unwrap_err();
    assert_eq!(
        error.refusal().unwrap().code(),
        RefusalCode::StaleGeneration
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    // A higher tenancy is not fenced.
    node.engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 2),
            None,
            StartOptions::default(),
        )
        .unwrap();
}

#[test]
fn a_lease_that_ended_or_outlasts_the_longest_is_refused() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let mut ended = lease(&node, 1);
    ended.lease_until_ms = node.clock.now_ms() - 1;
    assert!(
        node.engine()
            .restore_archived(
                restore_request(&node, id, artifact),
                ended,
                None,
                StartOptions::default()
            )
            .is_err()
    );
    let mut long = lease(&node, 1);
    long.lease_until_ms = node.clock.now_ms() + 3_700_000;
    assert!(matches!(
        node.engine().restore_archived(
            restore_request(&node, id, artifact),
            long,
            None,
            StartOptions::default()
        ),
        Err(crate::EngineError::InvalidRequest { .. })
    ));
}

#[test]
fn a_node_that_holds_no_copy_restores_from_the_publication() {
    let node = FakeNode::new();
    let remote = node.publish_remote();
    let id = sandbox();
    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, remote.artifact_id),
            lease(&node, 3),
            Some((remote, Vec::new())),
            StartOptions::default(),
        )
        .unwrap();
    assert_eq!(restored.sandbox.entry().record.tenancy, Tenancy(3));
    assert_eq!(
        node.remote
            .fetches
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
}

#[test]
fn a_kept_copy_that_goes_after_its_check_restores_from_the_publication() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let mut remote = node.publish_remote();
    remote.artifact_id = artifact;
    let fetched = || {
        node.remote
            .fetches
            .load(std::sync::atomic::Ordering::SeqCst)
    };
    let before = fetched();
    // A relief takes the kept copy just after the restore found it held, before its attempt
    // holds the sandbox.
    node.host
        .inject(crate::testing::FakeFault::FilesGoAfterDescribe);
    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 2),
            Some((remote, Vec::new())),
            StartOptions::default(),
        )
        .unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(restored.sandbox.entry().record.tenancy, Tenancy(2));
    assert_eq!(fetched(), before + 1, "the publication was fetched");
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    assert!(crate::entry::remote::is_fetched_closure(
        std::path::Path::new(&record.directory)
    ));
}

#[test]
fn a_live_row_is_a_conflict() {
    let node = FakeNode::new();
    let id = node.create();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    assert!(
        node.engine()
            .restore_archived(
                restore_request(&node, id, artifact),
                lease(&node, 1),
                None,
                StartOptions::default(),
            )
            .is_err()
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
}

#[test]
fn a_discard_ends_exactly_the_superseded_run_and_refuses_its_tenancy() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let restored = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions::default(),
        )
        .unwrap();
    let execution = restored.sandbox.execution_id().unwrap();
    // Another run's discard is stale and ends nothing.
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(1), agentrun_identity::ExecutionId::new_v7())
            .unwrap(),
        crate::DiscardOutcome::Stale
    );
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(2), execution)
            .unwrap(),
        crate::DiscardOutcome::Stale
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    // The exact run is ended, and its tenancy refused.
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(1), execution)
            .unwrap(),
        crate::DiscardOutcome::Discarded
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    assert!(node.host.live().is_empty());
    // A repeat answers as the first did.
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(1), execution)
            .unwrap(),
        crate::DiscardOutcome::Discarded
    );
    let error = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            None,
            StartOptions::default(),
        )
        .unwrap_err();
    assert_eq!(
        error.refusal().unwrap().code(),
        RefusalCode::StaleGeneration
    );
}

#[test]
fn a_discard_of_a_sandbox_the_node_does_not_run_has_ended_already() {
    let node = FakeNode::new();
    let (id, _) = archived(&node);
    assert_eq!(
        node.engine()
            .discard_superseded_run(id, Tenancy(1), agentrun_identity::ExecutionId::new_v7())
            .unwrap(),
        crate::DiscardOutcome::AlreadyEnded
    );
    assert_eq!(
        node.engine()
            .discard_superseded_run(
                sandbox(),
                Tenancy(1),
                agentrun_identity::ExecutionId::new_v7()
            )
            .unwrap(),
        crate::DiscardOutcome::AlreadyEnded
    );
}

/// The row of `id` as it stands, in `state` at `tenancy`.
fn put_state(node: &FakeNode, id: agentrun_identity::SandboxId, state: NodeState, tenancy: u64) {
    let store = &node.engine().core.store;
    let mut draft = store.row_any(&id).unwrap().unwrap().to_draft();
    draft.state = state;
    draft.record.tenancy = Tenancy(tenancy);
    draft.record.ended_here = (state == NodeState::Ended).then_some(true);
    let row = PreparedRow::new(draft).unwrap();
    store
        .shard_for(&id)
        .write(WriterUse::Step, |txn| txn.put_row(row))
        .unwrap();
}

fn refusal(node: &FakeNode, id: agentrun_identity::SandboxId) -> Option<Tenancy> {
    let shard = node.engine().core.store.shard_for(&id);
    shard
        .read(|view| view.restore_refusal(&id))
        .unwrap()
        .map(|refusal| refusal.tenancy)
}

fn wait_until(what: &str, mut holds: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !holds() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn status_and_fence_say_what_each_state_of_the_run_means() {
    for state in NodeState::ALL.iter().copied() {
        let node = FakeNode::new();
        let id = node.create();
        put_state(&node, id, state, 4);
        let (status, fence) = match state {
            NodeState::Running
            | NodeState::Paused
            | NodeState::Pausing
            | NodeState::Snapshotting
            | NodeState::Forking
            | NodeState::RollingBack
            | NodeState::Archiving => (RestoreStatus::Running, FenceOutcome::Restored),
            NodeState::Creating
            | NodeState::Restoring
            | NodeState::Resuming
            | NodeState::Killing
            | NodeState::Quarantined
            | NodeState::Warm => (RestoreStatus::Restoring, FenceOutcome::Restoring),
            NodeState::Ended => (RestoreStatus::Failed, FenceOutcome::Failed),
        };
        let engine = node.engine();
        assert_eq!(engine.restore_status(id, Tenancy(4)).unwrap(), status);
        assert_eq!(engine.fence_restore(id, Tenancy(4)).unwrap(), fence);
        // Nothing is refused where a run of the tenancy may live.
        let refused = (state == NodeState::Ended).then_some(Tenancy(4));
        assert_eq!(refusal(&node, id), refused, "{state}");
        // A run of another tenancy says nothing about this one.
        assert_eq!(
            engine.restore_status(id, Tenancy(5)).unwrap(),
            RestoreStatus::Unknown
        );
        assert_eq!(
            engine.fence_restore(id, Tenancy(5)).unwrap(),
            FenceOutcome::Fenced
        );
        assert_eq!(refusal(&node, id), Some(Tenancy(5)));
        assert_eq!(
            engine.restore_status(id, Tenancy(5)).unwrap(),
            RestoreStatus::Failed,
            "a fenced restore never runs"
        );
    }
}

#[test]
fn a_restore_is_restoring_while_its_checkpoint_is_resolved() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    let engine = node.engine();
    let restored = engine
        .restore_archived_from(
            restore_request(&node, id, artifact),
            lease(&node, 1),
            StartOptions::default(),
            |_| {
                assert_eq!(
                    engine.restore_status(id, Tenancy(1))?,
                    RestoreStatus::Restoring
                );
                assert_eq!(
                    engine.fence_restore(id, Tenancy(1))?,
                    FenceOutcome::Restoring
                );
                assert_eq!(refusal(&node, id), None);
                Ok::<_, EngineError>(None)
            },
        )
        .unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(
        engine.fence_restore(id, Tenancy(1)).unwrap(),
        FenceOutcome::Restored
    );
}

#[test]
fn a_fence_that_arrives_first_starts_no_fetch() {
    let node = FakeNode::new();
    let remote = node.publish_remote();
    let id = sandbox();
    let engine = node.engine();
    assert_eq!(
        engine.fence_restore(id, Tenancy(2)).unwrap(),
        FenceOutcome::Fenced
    );
    let refused = engine
        .restore_archived_from(
            restore_request(&node, id, remote.artifact_id),
            lease(&node, 2),
            StartOptions::default(),
            |_| -> crate::Result<_> { panic!("a fenced restore resolves nothing") },
        )
        .unwrap_err();
    assert_eq!(
        refused.refusal().unwrap().code(),
        RefusalCode::StaleGeneration
    );
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
    assert_eq!(
        engine.restore_status(id, Tenancy(2)).unwrap(),
        RestoreStatus::Failed
    );
}

#[test]
fn a_fence_and_an_acceptance_exclude_each_other() {
    let node = FakeNode::new();
    let id = sandbox();
    let engine = node.engine();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    let (mut fenced_first, mut accepted_first) = (0, 0);
    for tenancy in 1..=1_000 {
        let start = std::sync::Barrier::new(2);
        let lease = lease(&node, tenancy);
        let request = restore_request(&node, id, artifact);
        let (accepted, fence) = std::thread::scope(|scope| {
            let accept = scope.spawn(|| {
                start.wait();
                engine.accept_restore(&request, lease).is_ok()
            });
            start.wait();
            let fence = engine.fence_restore(id, Tenancy(tenancy)).unwrap();
            (accept.join().unwrap(), fence)
        });
        match fence {
            FenceOutcome::Restoring => {
                assert!(accepted);
                accepted_first += 1;
            }
            // `failed` where the refused acceptance recorded its end before the fence read it.
            FenceOutcome::Fenced | FenceOutcome::Failed => {
                assert!(!accepted, "tenancy {tenancy} was fenced and taken on");
                fenced_first += 1;
            }
            FenceOutcome::Restored => panic!("nothing ran"),
        }
    }
    assert_eq!(fenced_first + accepted_first, 1_000);
}

#[test]
fn two_deliveries_of_a_restore_fetch_once() {
    let node = FakeNode::new();
    let remote = node.publish_remote();
    *node.remote.delay.lock() = Duration::from_millis(100);
    let id = sandbox();
    let deliver = || {
        node.engine()
            .restore_archived(
                restore_request(&node, id, remote.artifact_id),
                lease(&node, 3),
                Some((remote.clone(), Vec::new())),
                StartOptions::default(),
            )
            .unwrap()
    };
    let (first, second) = std::thread::scope(|scope| {
        let first = scope.spawn(deliver);
        let second = scope.spawn(deliver);
        (first.join().unwrap(), second.join().unwrap())
    });
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    assert_eq!(first.sandbox.execution_id(), second.sandbox.execution_id());
    assert_ne!(first.replayed, second.replayed, "one of them is a replay");
}

#[test]
fn a_restart_during_the_fetch_fails_the_restore() {
    let mut node = FakeNode::new();
    let id = sandbox();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    let request = restore_request(&node, id, artifact);
    let lease_of = lease(&node, 2);
    assert!(node.engine().accept_restore(&request, lease_of).unwrap());
    node.restart();
    node.engine().start().unwrap();
    let engine = node.engine();
    assert_eq!(
        engine.restore_status(id, Tenancy(2)).unwrap(),
        RestoreStatus::Failed
    );
    // A late delivery of the same restore hears the same end; the next tenancy is welcome.
    let late = engine.accept_restore(&request, lease_of).unwrap_err();
    assert!(late.to_string().contains("restarted"), "{late}");
    assert!(engine.accept_restore(&request, lease(&node, 3)).unwrap());
}

#[test]
fn a_kill_during_the_fetch_stops_it_and_starts_nothing() {
    let node = FakeNode::new();
    // The node the sandbox left: the ended row of its earlier run is still here.
    let (id, artifact) = archived(&node);
    let mut remote = node.publish_remote();
    remote.artifact_id = artifact;
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    std::fs::remove_dir_all(&record.directory).unwrap();
    *node.remote.delay.lock() = Duration::from_secs(60);
    let engine = node.engine();
    let before = node.host.live().len();
    let asked = Instant::now();
    std::thread::scope(|scope| {
        let restore = scope.spawn(|| {
            engine.restore_archived(
                restore_request(&node, id, artifact),
                lease(&node, 1),
                Some((remote.clone(), Vec::new())),
                StartOptions::default(),
            )
        });
        wait_until("the fetch began", || {
            node.remote.fetches.load(Ordering::SeqCst) > 0
        });
        // The answer is about the restore, not the record of the run before it.
        let killed = engine.kill(id, mutation()).unwrap_err();
        assert!(matches!(killed, EngineError::NotHeld { .. }), "{killed}");
        let ended = restore.join().unwrap().unwrap_err();
        assert!(matches!(ended, EngineError::Cancelled { .. }), "{ended}");
    });
    assert!(asked.elapsed() < Duration::from_secs(20));
    assert_eq!(node.remote.given_up.load(Ordering::SeqCst), 1);
    assert_eq!(node.host.live().len(), before);
    assert_eq!(
        engine.restore_status(id, Tenancy(1)).unwrap(),
        RestoreStatus::Failed
    );
    assert_eq!(
        engine.fence_restore(id, Tenancy(1)).unwrap(),
        FenceOutcome::Failed
    );
}

#[test]
fn a_kill_of_a_start_answers_the_record_of_that_start() {
    let node = FakeNode::new();
    let (id, artifact) = archived(&node);
    node.host.inject(crate::testing::FakeFault::GuestSilent);
    let engine = node.engine();
    std::thread::scope(|scope| {
        let restore = scope.spawn(|| {
            engine.restore_archived(
                restore_request(&node, id, artifact),
                lease(&node, 1),
                None,
                StartOptions::default(),
            )
        });
        wait_until("the VM starts", || !node.host.live().is_empty());
        assert_eq!(
            engine.fence_restore(id, Tenancy(1)).unwrap(),
            FenceOutcome::Restoring
        );
        let KillOutcome::Ended(view) = engine.kill(id, mutation()).unwrap() else {
            panic!("the kill is recorded");
        };
        assert_eq!(view.entry().record.tenancy, Tenancy(1));
        assert!(restore.join().unwrap().is_err());
    });
    assert!(node.host.live().is_empty());
}

#[test]
fn a_discard_during_the_fetch_ends_the_restore() {
    let node = FakeNode::new();
    let remote = node.publish_remote();
    *node.remote.delay.lock() = Duration::from_secs(60);
    let id = sandbox();
    let engine = node.engine();
    let before = node.host.live().len();
    std::thread::scope(|scope| {
        let restore = scope.spawn(|| {
            engine.restore_archived(
                restore_request(&node, id, remote.artifact_id),
                lease(&node, 2),
                Some((remote.clone(), Vec::new())),
                StartOptions::default(),
            )
        });
        wait_until("the fetch began", || {
            node.remote.fetches.load(Ordering::SeqCst) > 0
        });
        let any = agentrun_identity::ExecutionId::new_v7();
        assert_eq!(
            engine.discard_superseded_run(id, Tenancy(2), any).unwrap(),
            DiscardOutcome::Discarded
        );
        assert!(restore.join().unwrap().is_err());
    });
    assert_eq!(node.host.live().len(), before);
}

#[test]
fn a_restore_over_a_superseded_run_is_refused_for_good() {
    let node = FakeNode::new();
    let id = node.create();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    let engine = node.engine();
    let refused = engine
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 2),
            None,
            StartOptions::default(),
        )
        .unwrap_err();
    assert!(!agentrun_error::ErrorExt::is_retryable(&refused));
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    assert_eq!(
        engine.restore_status(id, Tenancy(2)).unwrap(),
        RestoreStatus::Failed
    );
    assert_eq!(
        engine.restore_status(id, Tenancy(0)).unwrap(),
        RestoreStatus::Running
    );
}

#[test]
fn a_restore_an_archive_ended_does_not_start_again_at_its_tenancy() {
    let node = FakeNode::new();
    let id = node.create();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    put_state(&node, id, NodeState::Ended, 3);
    let late = node
        .engine()
        .restore_archived(
            restore_request(&node, id, artifact),
            lease(&node, 3),
            None,
            StartOptions::default(),
        )
        .unwrap_err();
    assert_eq!(late.refusal().unwrap().code(), RefusalCode::StaleGeneration);
}
