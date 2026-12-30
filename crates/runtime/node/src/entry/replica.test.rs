#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};

use agentrun_identity::SandboxId;
use agentrun_node_store::{NodeState, ReplicaRow};
use agentrun_publication::{FailureClass, PublicationOutcome};
use agentrun_vmm_driver::Disposition;

use super::{ReplicaStage, outcome_of};
use crate::kp::{Crash, Point, hook};
use crate::metrics::{METRICS, ReplicaOutcome};
use crate::subsystems::ReplicaAnswer;
use crate::testing::{FakeFault, FakeNode, mutation};
use crate::{Clock, KillOutcome};

/// A protected sandbox: its start named a period of 30 s.
fn protected(node: &FakeNode) -> SandboxId {
    let id = crate::testing::sandbox();
    let options = crate::StartOptions {
        replica_period_secs: Some(30),
        ..crate::StartOptions::default()
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    id
}

fn row(node: &FakeNode, id: SandboxId) -> Option<ReplicaRow> {
    node.engine()
        .store()
        .node()
        .read(|view| view.replica(&id))
        .unwrap()
}

fn stage(node: &FakeNode, id: SandboxId) -> Option<ReplicaStage> {
    row(node, id).map(|row| super::record_of(&row).unwrap().stage)
}

/// When the last replica was committed, as the node says it of the run.
fn replicated(node: &FakeNode, id: SandboxId) -> Option<i64> {
    let engine = node.engine();
    engine.replicated_at_ms(&engine.get(id).unwrap())
}

/// Turns the replica rounds and their publications until nothing moves.
fn turn(node: &FakeNode) {
    for _ in 0..6 {
        let engine = node.engine();
        engine.run_replicas();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
        node.clock.advance(1_100);
    }
}

#[test]
fn a_protected_run_commits_a_round_each_busy_period() {
    let node = FakeNode::new();
    let id = protected(&node);
    let engine = node.engine();
    let rounds_of = |outcome| METRICS.replica_rounds_total.get(outcome);
    let (captured, committed) = (
        rounds_of(ReplicaOutcome::Captured),
        rounds_of(ReplicaOutcome::Committed),
    );
    engine.run_replicas();
    let first = row(&node, id).expect("the run's replica row");
    assert_eq!(first.round, 0);
    assert!(
        first.next_at_ms > node.clock.now_ms(),
        "the first round is one period on"
    );
    node.clock.advance(30_000);
    turn(&node);
    let after = row(&node, id).unwrap();
    assert_eq!(after.round, 1);
    assert!(after.held_artifact.is_some());
    assert!(after.committed_at_ms.is_some());
    let rounds = node.archives.rounds.lock().clone();
    assert_eq!(rounds.len(), 1);
    assert_eq!(rounds[0].round, 1);
    // Other tests count rounds at once: each count grows by at least this run's.
    assert!(rounds_of(ReplicaOutcome::Captured) > captured);
    assert!(rounds_of(ReplicaOutcome::Committed) > committed);
    assert_eq!(
        rounds[0].artifact,
        agentrun_identity::ArtifactId::archive(id, 0, rounds[0].operation),
        "the round's checkpoint is the recovery checkpoint the store derives"
    );
    assert_eq!(
        engine.get(id).unwrap().state(),
        NodeState::Running,
        "it runs on"
    );
    // A quiet guest costs no round, and its round counts as idle.
    let idle = rounds_of(ReplicaOutcome::Idle);
    node.clock.advance(30_000);
    turn(&node);
    assert!(rounds_of(ReplicaOutcome::Idle) > idle);
    assert_eq!(
        row(&node, id).unwrap().round,
        1,
        "a quiet period takes no round"
    );
    // The next round drops the checkpoint the one before held.
    let held = after.held_artifact.unwrap();
    node.host.burn_cpu(1_000_000);
    node.clock.advance(30_000);
    turn(&node);
    let next = row(&node, id).unwrap();
    assert_eq!(next.round, 2);
    assert_ne!(next.held_artifact, Some(held));
    assert!(!engine.holds_artifact(&held));
}

#[test]
fn a_protected_run_says_when_its_last_replica_was_committed() {
    let mut node = FakeNode::new();
    let id = protected(&node);
    node.engine().run_replicas();
    assert_eq!(replicated(&node, id), None, "no replica yet");
    node.clock.advance(30_000);
    turn(&node);
    let first = row(&node, id).unwrap().committed_at_ms;
    assert!(first.is_some());
    assert_eq!(replicated(&node, id), first);
    // A guest that does nothing keeps its replica, and the time of it.
    node.clock.advance(30_000);
    turn(&node);
    assert_eq!(replicated(&node, id), first);
    node.restart();
    assert_eq!(replicated(&node, id), first, "after a restart");
    // One that the cell refuses is no replica, and the anchor went on without this run.
    let refused = Some(ReplicaAnswer::Superseded);
    node.archives.replica_answers.lock().push(refused);
    node.host.burn_cpu(1_000_000);
    node.clock.advance(30_000);
    turn(&node);
    assert_eq!(stage(&node, id), Some(ReplicaStage::Stopped));
    assert_eq!(replicated(&node, id), None);
}

#[test]
fn a_run_without_protection_has_no_replica_to_tell_of() {
    let node = FakeNode::new();
    let id = crate::testing::sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    node.clock.advance(30_000);
    turn(&node);
    assert_eq!(replicated(&node, id), None);
}

#[test]
fn an_ended_run_releases_its_replica_after_its_sent_commit_is_settled() {
    let node = FakeNode::new();
    let id = protected(&node);
    node.engine().run_replicas();
    node.clock.advance(30_000);
    turn(&node);
    // A round whose commit gets no answer is in flight when the run ends.
    node.host.burn_cpu(1_000_000);
    node.clock.advance(30_000);
    node.archives
        .replica_answers
        .lock()
        .extend([None, None, Some(ReplicaAnswer::Committed)]);
    let engine = node.engine();
    for _ in 0..3 {
        engine.run_replicas();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
        node.clock.advance(1_100);
    }
    assert_eq!(stage(&node, id), Some(ReplicaStage::Committing));
    assert!(matches!(
        engine.kill(id, mutation()).unwrap(),
        KillOutcome::Ended(_)
    ));
    // The control store may start the sandbox again from the replica: the kill says so.
    assert!(
        node.engine()
            .get(id)
            .unwrap()
            .entry()
            .record
            .commit_may_land
    );
    for _ in 0..6 {
        node.clock.advance(5_000);
        engine.run_replicas();
    }
    assert!(row(&node, id).is_none(), "the row goes after the release");
    let releases = node.archives.releases.lock().clone();
    assert_eq!(releases, vec![(id, 0)]);
    // The release came after the sent commit's decoded answer.
    assert!(node.archives.rounds.lock().len() >= 3);
}

#[test]
fn a_round_that_failed_is_followed_by_one_of_another_number_that_commits() {
    let node = FakeNode::new();
    let id = protected(&node);
    node.engine().run_replicas();
    // The capture of the first round fails, and the publication of the second for good.
    node.host
        .inject(FakeFault::CaptureFails(Disposition::NotApplied));
    node.publisher
        .state
        .lock()
        .outcomes
        .push(PublicationOutcome::Failed {
            class: FailureClass::Terminal,
            reason: "an injected failure".to_owned(),
            open: Default::default(),
        });
    for failed in 1..=2 {
        node.clock.advance(30_000);
        turn(&node);
        let row = row(&node, id).unwrap();
        assert_eq!((row.round, row.flight_artifact), (0, None), "{failed}");
        assert_eq!(stage(&node, id), Some(ReplicaStage::Idle), "{failed}");
        assert!(node.archives.rounds.lock().is_empty(), "{failed}");
    }
    // The second round's capture marked the guest's CPU: it is busy again.
    node.host.burn_cpu(1_000_000);
    node.clock.advance(30_000);
    turn(&node);
    let after = row(&node, id).unwrap();
    assert_eq!(after.round, 3, "each round that was taken has its number");
    assert!(after.committed_at_ms.is_some());
    let rounds = node.archives.rounds.lock();
    assert_eq!(rounds.len(), 1);
    assert_eq!(rounds[0].round, 3);
}

#[test]
fn a_superseded_round_stops_the_rounds_of_the_tenancy() {
    let node = FakeNode::new();
    let id = protected(&node);
    node.engine().run_replicas();
    node.archives
        .replica_answers
        .lock()
        .push(Some(ReplicaAnswer::Superseded));
    node.clock.advance(30_000);
    turn(&node);
    assert_eq!(stage(&node, id), Some(ReplicaStage::Stopped));
    assert_eq!(row(&node, id).unwrap().held_artifact, None);
    // No round of the tenancy is taken again, and nothing is released.
    node.clock.advance(30_000);
    turn(&node);
    assert_eq!(node.archives.rounds.lock().len(), 1);
    assert!(node.archives.releases.lock().is_empty());
}

#[test]
fn a_paused_guest_lets_its_held_checkpoint_go() {
    let node = FakeNode::new();
    let id = protected(&node);
    node.engine().run_replicas();
    node.clock.advance(30_000);
    turn(&node);
    let held = row(&node, id).unwrap().held_artifact.unwrap();
    node.engine()
        .pause(
            id,
            crate::PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    node.clock.advance(30_000);
    turn(&node);
    let row = row(&node, id).unwrap();
    assert_eq!(row.held_artifact, None);
    assert!(!node.engine().holds_artifact(&held));
}

/// The points one round reaches, with no crash.
fn round_points() -> Vec<Point> {
    let node = FakeNode::new();
    let id = protected(&node);
    node.engine().run_replicas();
    node.clock.advance(30_000);
    let seen = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&seen);
    hook::arm(move |point, _| {
        sink.lock().push(point);
        false
    });
    turn(&node);
    hook::disarm();
    let _ = id;
    seen.lock().clone()
}

#[test]
fn a_crash_at_every_point_of_a_round_commits_it_once_or_not_at_all() {
    let points = round_points();
    assert!(points.contains(&Point::Named("RP1")));
    for (index, point) in points.iter().enumerate() {
        let label = format!("crashed at point {index} ({point:?})");
        let mut node = FakeNode::new();
        let id = protected(&node);
        node.engine().run_replicas();
        node.clock.advance(30_000);
        let mut seen = 0;
        hook::arm(move |_, _| {
            seen += 1;
            seen == index + 1
        });
        let outcome = catch_unwind(AssertUnwindSafe(|| turn(&node)));
        hook::disarm();
        if let Err(payload) = outcome {
            assert!(
                payload.downcast_ref::<Crash>().is_some(),
                "{label}: another panic"
            );
        }
        node.restart();
        node.clock.advance(30_000);
        turn(&node);
        node.clock.advance(30_000);
        turn(&node);
        let row = row(&node, id).expect(&label);
        assert!(
            row.round >= 1,
            "{label}: no round committed after the restart"
        );
        assert!(row.held_artifact.is_some(), "{label}: no replica held");
        assert!(
            node.engine().holds_artifact(&row.held_artifact.unwrap()),
            "{label}: the held replica's checkpoint is gone"
        );
        assert_eq!(
            node.engine().get(id).unwrap().state(),
            NodeState::Running,
            "{label}: the guest stopped"
        );
        assert_eq!(node.host.live_of(id).len(), 1, "{label}: VMs");
    }
}

#[test]
fn a_round_the_cell_did_not_commit_counts_as_refused() {
    assert_eq!(
        outcome_of(ReplicaAnswer::Committed),
        ReplicaOutcome::Committed
    );
    for answer in [
        ReplicaAnswer::Stale,
        ReplicaAnswer::Pending,
        ReplicaAnswer::Superseded,
        ReplicaAnswer::Deleted,
    ] {
        assert_eq!(outcome_of(answer), ReplicaOutcome::Refused);
    }
}
