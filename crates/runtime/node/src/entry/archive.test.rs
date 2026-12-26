#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_node_store::NodeState;

use super::{ArchiveOwner, ArchivePlan, ArchiveStage};
use crate::entry::publish::tests::{repairs, sent_copies};
use crate::subsystems::ArchiveAnswer;
use crate::testing::{FakeNode, mutation};
use crate::{Clock, EngineError, PauseRequest};

fn archived() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: true,
    }
}

fn stage(node: &FakeNode, id: agentrun_identity::SandboxId) -> Option<ArchiveStage> {
    super::read_archive(&node.engine().core, &id)
        .unwrap()
        .map(|archive| archive.stage)
}

/// Runs the archives and the publication jobs until nothing moves.
fn settle(node: &FakeNode) {
    for _ in 0..8 {
        let engine = node.engine();
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
    }
}

#[test]
fn an_archived_pause_publishes_commits_and_keeps_its_checkpoint_as_a_copy() {
    let node = FakeNode::new();
    let id = node.create();
    let paused = node.engine().pause(id, archived()).unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    assert_eq!(stage(&node, id), Some(ArchiveStage::Due));
    let artifact = paused.checkpoint().unwrap();
    settle(&node);
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Ended);
    assert_eq!(row.end_reason(), Some("archived"));
    assert_eq!(stage(&node, id), None);
    let commits = node.archives.commits.lock().clone();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].artifact, artifact);
    assert!(
        commits[0].location.is_some(),
        "the commit names the published root"
    );
    assert!(
        commits[0].operation.is_some(),
        "an operation owns an archived pause"
    );
    let kept = node
        .engine()
        .store()
        .node()
        .read(|view| view.kept_copy(&artifact))
        .unwrap();
    assert!(kept.is_some(), "the checkpoint stays as a kept copy");
    // The kept copy goes at its age.
    node.clock.advance(301_000);
    let report = node.engine().sweep();
    assert_eq!(report.kept_copies_removed, 1);
}

#[test]
fn the_nodes_own_archive_waits_for_its_delay() {
    let node = FakeNode::new();
    let id = node.create();
    let engine = node.engine();
    let error = engine
        .pause_archived(
            id,
            PauseRequest {
                archived: false,
                ..archived()
            },
            Some(ArchivePlan {
                owner: ArchiveOwner::Node,
                delay_secs: 60,
            }),
        )
        .map(|view| view.state());
    assert_eq!(error.unwrap(), NodeState::Paused);
    assert_eq!(stage(&node, id), Some(ArchiveStage::Due));
    // The node's own archive waits for its delay.
    engine.run_archives();
    assert_eq!(stage(&node, id), Some(ArchiveStage::Due));
    node.clock.advance(60_000);
    settle(&node);
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended);
    assert!(node.archives.commits.lock()[0].operation.is_none());
}

/// Pauses `id` with an archive of the node's own, due in 60 s.
fn delayed(node: &FakeNode, id: agentrun_identity::SandboxId) {
    let request = PauseRequest {
        archived: false,
        ..archived()
    };
    let plan = ArchivePlan {
        owner: ArchiveOwner::Node,
        delay_secs: 60,
    };
    let paused = node.engine().pause_archived(id, request, Some(plan));
    assert_eq!(paused.unwrap().state(), NodeState::Paused);
}

#[test]
fn an_archived_pause_takes_over_the_archive_its_node_owes() {
    for publishing in [false, true] {
        let node = FakeNode::new();
        let id = node.create();
        delayed(&node, id);
        if publishing {
            node.clock.advance(60_000);
            node.engine().run_archives();
            assert_eq!(stage(&node, id), Some(ArchiveStage::Publishing));
        }
        let request = archived();
        let operation = request.mutation.operation_id;
        let paused = node.engine().pause(id, request).unwrap();
        assert_eq!(paused.state(), NodeState::Paused);
        // The same pause again changes nothing.
        node.engine().pause(id, request).unwrap();
        settle(&node);
        assert_eq!(
            node.engine().get(id).unwrap().end_reason(),
            Some("archived")
        );
        let commits = node.archives.commits.lock().clone();
        assert_eq!(commits.len(), 1, "{publishing}");
        assert_eq!(commits[0].operation, Some(operation), "{publishing}");
    }
}

#[test]
fn the_nodes_own_pause_of_a_tenant_that_archives_at_once_is_archived() {
    let node = FakeNode::new();
    let id = crate::testing::sandbox();
    let mut request = node.boot_request(id);
    request.lifecycle.ttl_secs = Some(60);
    request.lifecycle.on_expiry = agentrun_node_store::ExpiryAction::Pause;
    let options = crate::StartOptions {
        archive_target: Some("object_storage".to_owned()),
        archive_after_secs: Some(0),
        ..crate::StartOptions::default()
    };
    node.engine().create_with_options(request, options).unwrap();
    node.clock.advance(60_000);
    node.engine().sweep();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    // Traffic has a second to wake it.
    node.engine().run_archives();
    assert_eq!(stage(&node, id), Some(ArchiveStage::Due));
    node.clock.advance(1_000);
    settle(&node);
    assert_eq!(
        node.engine().get(id).unwrap().end_reason(),
        Some("archived")
    );
    assert!(node.archives.commits.lock()[0].operation.is_none());
}

#[test]
fn a_commit_that_may_have_been_sent_is_not_taken_over() {
    let node = FakeNode::new();
    let id = node.create();
    delayed(&node, id);
    node.clock.advance(60_000);
    // The commit's answer is lost: the archive stays committing, the row archiving.
    node.archives.answers.lock().push(None);
    settle(&node);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Archiving);
    let error = node.engine().pause(id, archived()).unwrap_err();
    assert!(
        matches!(error, EngineError::ArchiveSettling { .. }),
        "{error}"
    );
}

#[test]
fn another_operations_archive_is_not_taken_over() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    let error = node.engine().pause(id, archived()).unwrap_err();
    assert!(
        matches!(error, EngineError::ArchiveSettling { .. }),
        "{error}"
    );
}

#[test]
fn a_transport_error_is_sent_again_after_a_doubling_wait() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    node.archives.answers.lock().extend([None, None]);
    settle(&node);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Archiving);
    let row = node
        .engine()
        .store()
        .node()
        .read(|view| view.archive(&id))
        .unwrap()
        .unwrap();
    assert_eq!(row.next_at_ms - node.clock.now_ms(), 2_000);
    node.clock.advance(2_000);
    settle(&node);
    let row = node
        .engine()
        .store()
        .node()
        .read(|view| view.archive(&id))
        .unwrap()
        .unwrap();
    assert_eq!(
        row.next_at_ms - node.clock.now_ms(),
        4_000,
        "the wait doubles"
    );
    node.clock.advance(4_000);
    settle(&node);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    assert_eq!(node.archives.commits.lock().len(), 3);
}

/// The row of `id`'s archive.
fn row_of(node: &FakeNode, id: agentrun_identity::SandboxId) -> agentrun_node_store::ArchiveRow {
    let row = node.engine().store().node().read(|view| view.archive(&id));
    row.unwrap().unwrap()
}

/// Takes the checkpoint `artifact` off the node's records, so its publication cannot start.
fn take_away(
    node: &FakeNode,
    artifact: agentrun_identity::ArtifactId,
) -> agentrun_node_store::ArtifactRow {
    let nodes = node.engine().store().node();
    let row = nodes.read(|view| view.artifact(&artifact));
    nodes
        .write(agentrun_node_store::WriterUse::StepRecords, |txn| {
            txn.delete_artifact(&artifact)
        })
        .unwrap();
    row.unwrap().unwrap()
}

#[test]
fn an_archive_whose_publication_does_not_start_is_tried_again_after_a_doubling_wait() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    let checkpoint = take_away(&node, row_of(&node, id).artifact_id);
    for wait in [2_000, 4_000, 8_000] {
        let report = node.engine().run_archives();
        assert_eq!((report.started, report.retried), (0, 1));
        assert_eq!(row_of(&node, id).next_at_ms - node.clock.now_ms(), wait);
        // It waits out a failure: the disk's relief does not take it for a delay to cut short.
        assert!(!super::bring_forward(&node.engine().core, &id, node.clock.now_ms()).unwrap());
        assert_eq!(node.engine().run_archives().retried, 0, "not due yet");
        node.clock.advance(wait);
    }
    // What stopped it passes within the attempt: the archive goes on.
    let store = node.engine().store().node();
    store
        .write(agentrun_node_store::WriterUse::StepRecords, |txn| {
            txn.put_artifact(&checkpoint)
        })
        .unwrap();
    settle(&node);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    assert_eq!(node.archives.commits.lock().len(), 1);
}

#[test]
fn an_archive_whose_publication_never_starts_ends_or_starts_afresh_at_the_attempts_deadline() {
    for (owner, ends) in [(ArchiveOwner::Operation, true), (ArchiveOwner::Node, false)] {
        let node = FakeNode::new();
        let id = node.create();
        let request = PauseRequest {
            archived: ends,
            ..archived()
        };
        let plan = ArchivePlan {
            owner,
            delay_secs: 0,
        };
        let paused = node.engine().pause_archived(id, request, Some(plan));
        paused.unwrap();
        take_away(&node, row_of(&node, id).artifact_id);
        assert_eq!(node.engine().run_archives().retried, 1);
        let deadline = node.engine().core.settings.publication_deadline;
        node.clock
            .advance(i64::try_from(deadline.as_millis()).unwrap());
        node.engine().run_archives();
        assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
        assert_eq!(node.archives.failures.lock().len(), usize::from(ends));
        if ends {
            assert_eq!(stage(&node, id), None, "the operation's archive ended");
        } else {
            let row = row_of(&node, id);
            assert_eq!(
                (stage(&node, id), row.attempt),
                (Some(ArchiveStage::Due), 2)
            );
            // The second failure in a row waits twice the first's.
            assert_eq!(row.next_at_ms - node.clock.now_ms(), 4_000);
        }
    }
}

#[test]
fn a_commit_that_runs_to_its_timeout_waits_from_its_failure() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    // Each commit runs 5 s before its transport fails.
    *node.archives.slow.lock() = Some((node.clock.clone(), 5_000));
    node.archives.answers.lock().extend([None, None]);
    settle(&node);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Archiving);
    let next = |node: &FakeNode| {
        node.engine()
            .store()
            .node()
            .read(|view| view.archive(&id))
            .unwrap()
            .unwrap()
            .next_at_ms
            - node.clock.now_ms()
    };
    assert_eq!(next(&node), 2_000, "the wait counts from the failure");
    let sent = node.archives.commits.lock().len();
    settle(&node);
    assert_eq!(
        node.archives.commits.lock().len(),
        sent,
        "sent again at once"
    );
    node.clock.advance(2_000);
    settle(&node);
    assert_eq!(next(&node), 4_000, "the wait doubles from the failure");
}

/// The first commit finds a copy a condemnation took, and the publication stores another: the
/// same attempt commits it, and until then nothing else of the archive runs.
#[test]
fn a_commit_refused_for_taken_copies_commits_again_once_new_ones_are_stored() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    let name = sent_copies(&[b"taken"])[0].name;
    let stale = ArchiveAnswer::StaleCopies(vec![name]);
    let engine = node.engine();
    let turn = || {
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
    };
    engine.run_archives();
    turn();
    node.archives.answers.lock().push(Some(stale));
    engine.run_archives();
    assert_eq!(node.archives.commits.lock().len(), 1);
    assert_eq!(stage(&node, id), Some(ArchiveStage::Committing));
    // The copies are not stored yet: no commit names the refused root again.
    engine.run_archives();
    assert_eq!(node.archives.commits.lock().len(), 1);
    assert!(node.archives.abandons.lock().is_empty());
    turn();
    assert_eq!(
        repairs(&node).last().unwrap().as_ref().unwrap().stale,
        [name]
    );
    // The end of the send wakes the archive: it waits for no look of its own.
    let report = engine.run_archives();
    assert_eq!(report.committed, 1);
    let commits = node.archives.commits.lock().clone();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].attempt, commits[1].attempt);
    assert_eq!(engine.get(id).unwrap().end_reason(), Some("archived"));
}

/// An earlier copy of the refused commit may still land, so an archive whose publication can
/// store no new copies ends by the store's word alone.
#[test]
fn a_refused_commit_whose_copies_are_never_stored_is_abandoned() {
    for expires in [false, true] {
        let node = FakeNode::new();
        let id = node.create();
        let engine = node.engine();
        engine.pause(id, archived()).unwrap();
        node.archives.answers.lock().extend([
            Some(ArchiveAnswer::StaleCopies(Vec::new())),
            Some(ArchiveAnswer::Abandoned),
        ]);
        engine.run_archives();
        let artifact = row_of(&node, id).artifact_id;
        engine.turn_publication(artifact).unwrap();
        engine.run_archives();
        assert_eq!(stage(&node, id), Some(ArchiveStage::Committing));
        if expires {
            let deadline = engine.core.settings.publication_deadline;
            node.clock
                .advance(i64::try_from(deadline.as_millis()).unwrap() + 1);
        } else {
            engine.cancel_publication(artifact).unwrap();
        }
        engine.run_archives();
        assert_eq!(node.archives.commits.lock().len(), 1);
        assert_eq!(node.archives.abandons.lock().len(), 1);
        assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
        assert_eq!(stage(&node, id), None, "expires: {expires}");
    }
}

#[test]
fn a_resume_while_new_copies_are_stored_abandons_the_attempt_first() {
    let node = FakeNode::new();
    let id = node.create();
    let engine = node.engine();
    engine.pause(id, archived()).unwrap();
    node.archives.answers.lock().extend([
        Some(ArchiveAnswer::StaleCopies(Vec::new())),
        Some(ArchiveAnswer::Abandoned),
    ]);
    engine.run_archives();
    let artifact = row_of(&node, id).artifact_id;
    engine.turn_publication(artifact).unwrap();
    engine.run_archives();
    let resumed = engine.resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_eq!(node.archives.abandons.lock().len(), 1);
    let job = engine.publication_status(artifact).unwrap().unwrap();
    assert_eq!(job.phase, crate::JobPhase::Cancelled);
}

#[test]
fn a_superseded_archive_ends_with_the_sandbox_paused() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    node.archives
        .answers
        .lock()
        .push(Some(ArchiveAnswer::Superseded));
    settle(&node);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    assert_eq!(stage(&node, id), None);
}

#[test]
fn an_abandoned_operations_archive_ends_and_the_nodes_own_arms_a_fresh_attempt() {
    let node = FakeNode::new();
    let operation_owned = node.create();
    node.engine().pause(operation_owned, archived()).unwrap();
    node.archives
        .answers
        .lock()
        .push(Some(ArchiveAnswer::Abandoned));
    settle(&node);
    assert_eq!(
        node.engine().get(operation_owned).unwrap().state(),
        NodeState::Paused
    );
    assert_eq!(stage(&node, operation_owned), None);
    assert_eq!(node.archives.failures.lock().len(), 1);

    let node_owned = node.create();
    node.engine()
        .pause_archived(
            node_owned,
            PauseRequest {
                archived: false,
                ..archived()
            },
            Some(ArchivePlan {
                owner: ArchiveOwner::Node,
                delay_secs: 0,
            }),
        )
        .unwrap();
    node.archives
        .answers
        .lock()
        .push(Some(ArchiveAnswer::Abandoned));
    settle(&node);
    let archive = super::read_archive(&node.engine().core, &node_owned)
        .unwrap()
        .unwrap();
    assert_eq!(archive.stage, ArchiveStage::Due);
    assert_eq!(archive.attempt, 2, "a fresh attempt");
    node.clock.advance(10_000);
    settle(&node);
    assert_eq!(
        node.engine().get(node_owned).unwrap().state(),
        NodeState::Ended
    );
}

#[test]
fn a_kill_says_whether_the_store_may_hold_an_archive_of_the_run() {
    // A run that was never archived, and one whose publication had begun: no commit was sent.
    let node = FakeNode::new();
    let plain = node.create();
    let publishing = node.create();
    node.engine().pause(publishing, archived()).unwrap();
    node.engine().run_archives();
    // One whose commit was sent and not answered.
    let sent = node.create();
    node.engine().pause(sent, archived()).unwrap();
    node.archives.answers.lock().push(None);
    for status in node.engine().owed_publications().unwrap() {
        node.engine().turn_publication(status.artifact_id).unwrap();
    }
    for (id, may_land) in [(plain, false), (publishing, false), (sent, true)] {
        if may_land {
            node.archives.answers.lock().push(None);
            settle(&node);
        }
        let ask = mutation();
        node.engine().kill(id, ask).unwrap();
        // The row says it, and so does the replay of the kill.
        for _ in 0..2 {
            let view = node.engine().get(id).unwrap();
            assert_eq!(view.entry().record.ended_here, Some(true));
            assert_eq!(view.entry().record.commit_may_land, may_land, "{id}");
            node.engine().kill(id, ask).unwrap();
        }
        let other = node.engine().kill(id, mutation()).unwrap_err();
        assert!(matches!(other, EngineError::Ended { .. }), "{other}");
    }
}

#[test]
fn the_operation_of_an_ended_sandbox_s_archive_is_told() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    node.engine().kill(id, mutation()).unwrap();
    node.engine().run_archives();
    let told = node.archives.failures.lock().clone();
    assert_eq!(told, [(id, "sandbox_ended".to_owned())]);
    assert_eq!(stage(&node, id), None);
}

#[test]
fn a_deleted_answer_kills_the_sandbox() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    node.archives
        .answers
        .lock()
        .push(Some(ArchiveAnswer::Deleted));
    settle(&node);
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Ended);
    assert_eq!(row.end_reason(), Some("deleted"));
}

#[test]
fn a_resume_clears_a_due_archive_and_goes_on() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    node.engine().run_chores();
    let resumed = node.engine().resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_eq!(stage(&node, id), None);
    // The operation the archive was for is told, or it would wait for its deadline; the resume
    // itself does not wait for the control plane to hear it.
    assert!(node.archives.failures.lock().is_empty());
    assert_eq!(node.engine().report_failures(), 1);
    let told = node.archives.failures.lock().clone();
    assert_eq!(told, [(id, "resumed".to_owned())]);
}

#[test]
fn a_resume_of_a_committing_archive_abandons_it_first() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    node.engine().run_chores();
    // The commit's answer is lost: the archive stays committing, the row archiving.
    node.archives.answers.lock().push(None);
    settle(&node);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Archiving);
    // The abandon answers `abandoned`: the resume goes on.
    node.archives
        .answers
        .lock()
        .push(Some(ArchiveAnswer::Abandoned));
    let resumed = node.engine().resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_eq!(node.archives.abandons.lock().len(), 1);
    // The abandon ended the attempt; its operation is told that no other comes.
    assert_eq!(node.engine().report_failures(), 1);
    let told = node.archives.failures.lock().clone();
    assert_eq!(told, [(id, "resumed".to_owned())]);
}

#[test]
fn a_resume_whose_abandon_finds_the_archive_committed_is_refused() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    node.engine().run_chores();
    node.archives.answers.lock().push(None);
    settle(&node);
    node.archives
        .answers
        .lock()
        .push(Some(ArchiveAnswer::Committed));
    let error = node.engine().resume(id, mutation()).unwrap_err();
    assert!(matches!(error, EngineError::Archived { .. }), "{error}");
    let code = agentrun_error::ErrorExt::status_code(&error);
    let explicit = agentrun_error::PublicCode::ExplicitResumeRequired;
    assert_eq!(code, agentrun_error::StatusCode::Public(explicit.answer()));
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
}

#[test]
fn a_resume_with_no_answer_is_refused_as_settling() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, archived()).unwrap();
    node.engine().run_chores();
    node.archives.answers.lock().extend([None, None]);
    settle(&node);
    let error = node.engine().resume(id, mutation()).unwrap_err();
    assert!(
        matches!(error, EngineError::ArchiveSettling { .. }),
        "{error}"
    );
    assert!(agentrun_error::ErrorExt::is_retryable(&error));
}

#[test]
fn a_node_with_no_control_store_refuses_an_archived_pause() {
    let node = FakeNode::new();
    node.archives
        .unavailable
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let id = node.create();
    let error = node.engine().pause(id, archived()).unwrap_err();
    assert!(matches!(error, EngineError::Unsupported { .. }), "{error}");
}
