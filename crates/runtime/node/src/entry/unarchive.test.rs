#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::Tenancy;
use agentrun_launch::RefusalCode;
use agentrun_node_store::NodeState;

use super::{FenceOutcome, RestoreStatus};
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{ArchivedLease, Clock, PauseRequest, StartOptions, StartSource};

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
