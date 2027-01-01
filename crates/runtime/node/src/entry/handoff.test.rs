#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agentrun_domain::ProviderName;
use agentrun_error::Disposition;
use agentrun_identity::{ArtifactId, SandboxId, Uuid};
use agentrun_launch::{RefusalCode, SandboxDemand};
use agentrun_node_store::{NodeState, WriterUse};

use crate::engine::HandoffRecord;
use crate::kp::{Crash, Point, hook};
use crate::metrics::{METRICS, RoundOffer};
use crate::subsystems::{ArchiveAnswer, TemplateHooks};
use crate::testing::{FakeNode, LIVE_PROVIDER, live_mounts, mutation, sandbox};
use crate::{EngineError, FenceReason, HandoffOutcome, InboundNeeds, KillOutcome, ToolkitImageRef};

pub(crate) fn record(running: bool) -> HandoffRecord {
    HandoffRecord {
        plan: serde_json::json!({ "migration": "test" }),
        migration: Uuid::from_bytes(u128::to_be_bytes(0x0190_f000_0000_7000_8000_0000_0000_0042)),
        running,
        stop_timeout_secs: 20,
        stopped_at_ms: 0,
        running_deadline_ms: None,
    }
}

/// Runs the archives and the publication jobs until nothing moves.
fn settle(node: &FakeNode) {
    for _ in 0..8 {
        let engine = node.engine();
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
        engine.run_chores();
    }
}

/// What the migrations were told, once what is due was sent.
fn told(node: &FakeNode) -> Vec<(SandboxId, crate::HandoffFailure)> {
    node.engine().report_failures();
    node.archives.handoff_failures.lock().clone()
}

fn state(node: &FakeNode, id: SandboxId) -> NodeState {
    node.engine().get(id).unwrap().state()
}

#[test]
fn a_running_handoff_holds_its_vm_and_ends_it_at_the_commit() {
    let node = FakeNode::new();
    let id = node.create();
    let deadline = node.engine().get(id).unwrap().deadline_ms();
    assert_eq!(node.engine().stopped_for(&id), None);
    let before = std::time::Instant::now();
    let paused = node
        .engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    let stopped = node.engine().stopped_for(&id).expect("its guest stands");
    assert!(stopped <= before.elapsed());
    assert!(node.engine().stopped_for(&id).unwrap() > stopped, "still");
    assert_eq!(paused.state(), NodeState::Paused);
    assert_eq!(paused.deadline_ms(), i64::MAX, "a paused row runs none");
    assert!(node.engine().holds_vm(&id), "the VM is held at the stop");
    assert_eq!(node.host.live_of(id).len(), 1, "the held VMM still runs");
    assert_eq!(*node.network.held_runs.lock(), [("held", id)]);
    assert!(node.engine().handoff_of(&id).unwrap().is_some());
    // A resume is refused while the handoff is undecided.
    assert!(node.engine().resume(id, mutation()).is_err());
    settle(&node);
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Ended);
    assert_eq!(row.end_reason(), Some("archived"));
    assert!(!node.engine().holds_vm(&id));
    assert_eq!(node.engine().stopped_for(&id), None);
    assert!(node.host.live_of(id).is_empty(), "the held VM ended");
    assert_eq!(
        *node.network.held_runs.lock(),
        [("held", id), ("ended", id)],
        "its network goes back with it"
    );
    let commits = node.archives.commits.lock().clone();
    assert_eq!(commits.len(), 1);
    assert!(commits[0].handoff.is_some(), "the commit is a handoff's");
    assert!(
        commits[0].handoff.as_ref().unwrap().stopped_at_ms > 0,
        "the commit names its stop"
    );
    assert_eq!(
        commits[0].handoff.as_ref().unwrap().running_deadline_ms,
        Some(deadline),
        "the commit carries the deadline the run had"
    );
    node.engine().run_chores();
    assert!(node.engine().ledger_view().committed.is_zero());
}

#[test]
fn a_stop_whose_checkpoint_is_not_kept_runs_the_guest_on_at_its_source() {
    let node = FakeNode::local();
    let id = node.create();
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    let stop = mutation();
    // The name the checkpoint takes is a file's: the placement fails after the guest stopped.
    let snapshots = node.engine().core.settings.snapshots_dir();
    std::fs::create_dir_all(&snapshots).unwrap();
    let taken = snapshots.join(format!("{backend}-{}", stop.operation_id));
    std::fs::write(&taken, b"in the way").unwrap();
    node.engine()
        .handoff_pause(id, stop, record(true))
        .unwrap_err();
    assert_eq!(state(&node, id), NodeState::Running);
    assert!(node.host.stopped().is_empty());
    assert_eq!(node.host.live(), [backend], "in the VM it had");
    assert!(!node.engine().holds_vm(&id));
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Running);
    assert!(node.archives.commits.lock().is_empty());
    // The next stop is kept, and its guest moves.
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Ended);
}

#[test]
fn a_refused_commit_is_never_a_rollback_alone() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    // The target refused the hold, then the store abandons the attempt.
    node.archives.answers.lock().extend([
        Some(ArchiveAnswer::Refused),
        None,
        Some(ArchiveAnswer::Abandoned),
    ]);
    let engine = node.engine();
    for _ in 0..4 {
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
        node.clock.advance(1_100);
        if state(&node, id) == NodeState::Running {
            break;
        }
        // Until the store's word, the guest stays stopped.
        assert!(engine.holds_vm(&id) || state(&node, id) == NodeState::Running);
    }
    settle(&node);
    assert_eq!(
        state(&node, id),
        NodeState::Running,
        "the held VM runs again"
    );
    assert_eq!(node.host.live_of(id).len(), 1);
    assert_eq!(
        *node.network.held_runs.lock(),
        [("held", id), ("runs on", id)],
        "with the network it had"
    );
    assert!(engine.handoff_of(&id).unwrap().is_none());
    let told = told(&node);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].1.outcome, HandoffOutcome::RunningOnSource);
    assert_eq!(node.archives.abandons.lock().len(), 2);
    // The run is whole again: a pause and a resume work.
    let paused = engine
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
    assert_eq!(paused.state(), NodeState::Paused);
}

#[test]
fn a_handoff_rolled_back_to_its_source_watches_its_sdk_daemon_again() {
    let node = FakeNode::new();
    let id = crate::testing::sandbox();
    let options = crate::StartOptions {
        start: Some(serde_json::json!({"envd": true})),
        ..crate::StartOptions::default()
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    // The daemon is watched from its start on.
    assert_eq!(node.guest.script.lock().envd_watches.len(), 1);
    assert!(node.engine().core.envd.due_of(&id).is_none());
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    node.archives.answers.lock().extend([
        Some(ArchiveAnswer::Refused),
        None,
        Some(ArchiveAnswer::Abandoned),
    ]);
    let engine = node.engine();
    for _ in 0..4 {
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
        node.clock.advance(1_100);
        if state(&node, id) == NodeState::Running {
            break;
        }
    }
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Running);
    let generation = engine.core.row(&id).unwrap().record.execution_generation;
    // The room the held VM kept is the run's again, by an admission the book was told of.
    let (unannounced, view) = engine
        .core
        .with_book(|book| (book.unannounced(), book.view()));
    assert_eq!(unannounced, 0);
    assert!(view.exiting.is_zero() && view.admitting.is_zero());
    // What the seal closed in the run's directory opens again, for its next capture.
    assert_eq!(*node.assembly.ran_again.lock(), [(id, generation)]);
    // The held VM's daemon, whose watch the hold may have ended, is watched again.
    let due = engine.core.envd.due_of(&id).unwrap();
    assert!(matches!(due.kind, crate::envd::DueKind::Watch), "{due:?}");
    assert_eq!(due.generation, generation);
    assert!(engine.serve_envd(Duration::from_secs(1)));
    assert_eq!(node.guest.script.lock().envd_watches.len(), 2);
}

#[test]
fn an_abandon_answered_committed_ends_the_held_vm() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    node.archives
        .answers
        .lock()
        .extend([Some(ArchiveAnswer::Refused), Some(ArchiveAnswer::Committed)]);
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Ended);
    assert!(node.host.live_of(id).is_empty());
    assert!(node.archives.handoff_failures.lock().is_empty());
}

#[test]
fn a_commit_unanswered_past_the_stop_timeout_is_abandoned_with_the_guest_stopped() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    node.archives.answers.lock().extend([None, None, None]);
    let engine = node.engine();
    for _ in 0..3 {
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
        node.clock.advance(1_100);
    }
    assert!(
        engine.holds_vm(&id),
        "the guest stays stopped while unanswered"
    );
    node.clock.advance(25_000);
    node.archives
        .answers
        .lock()
        .extend([None, Some(ArchiveAnswer::Abandoned)]);
    for _ in 0..4 {
        settle(&node);
        node.clock.advance(1_100);
    }
    // Past the timeout the attempt is abandoned; the store abandons it and the guest runs.
    assert!(!node.archives.abandons.lock().is_empty());
    assert_eq!(state(&node, id), NodeState::Running);
}

/// Runs the archives `turns` times, a second apart; how many commits the store has seen.
fn turns(node: &FakeNode, turns: usize) -> usize {
    let engine = node.engine();
    for _ in 0..turns {
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
        node.clock.advance(1_100);
    }
    node.archives.commits.lock().len()
}

/// What a caller may ask of a sandbox that leaves: none of it is a second way back or on.
#[test]
fn only_the_store_s_word_moves_a_sandbox_whose_commit_is_in_doubt() {
    for (word, ends) in [
        (ArchiveAnswer::Committed, NodeState::Ended),
        (ArchiveAnswer::Refused, NodeState::Running),
    ] {
        let node = FakeNode::new();
        let id = node.create();
        let engine = node.engine();
        let plan = record(true);
        engine.handoff_pause(id, mutation(), plan.clone()).unwrap();
        // The store is asked, and does not answer.
        node.archives.answers.lock().extend([None, None, None]);
        let asked = (0..8).find(|_| turns(&node, 1) > 0);
        assert!(asked.is_some(), "the commit was sent");
        let doubt = state(&node, id);
        assert!(!matches!(doubt, NodeState::Running | NodeState::Ended));
        assert!(engine.resume(id, mutation()).is_err(), "a way back");
        let mut other = plan.clone();
        other.migration = agentrun_identity::Uuid::now_v7();
        let second = engine.handoff_pause(id, mutation(), other).unwrap_err();
        assert!(matches!(second, EngineError::Conflict { .. }), "{second}");
        // The same migration asks again after a lost answer, and learns where it stands.
        let again = engine.handoff_pause(id, mutation(), plan.clone()).unwrap();
        assert_eq!((again.state(), state(&node, id)), (doubt, doubt));
        assert!(engine.holds_vm(&id), "the guest stays stopped, and whole");
        assert!(engine.handoff_of(&id).unwrap().is_some());

        *node.archives.answers.lock() = vec![Some(word), Some(ArchiveAnswer::Abandoned)];
        let decided = turns(&node, 4);
        assert_eq!(state(&node, id), ends);
        // It was decided: the attempt is sent no more, and its plan moves nothing.
        assert_eq!(turns(&node, 4), decided);
        assert_eq!(state(&node, id), ends);
        assert!(engine.handoff_of(&id).unwrap().is_none());
        if ends == NodeState::Ended {
            assert!(engine.resume(id, mutation()).is_err(), "it runs elsewhere");
            assert!(engine.handoff_pause(id, mutation(), plan).is_err());
            assert!(node.host.live_of(id).is_empty());
        } else {
            assert_eq!(node.host.live_of(id).len(), 1);
        }
    }
}

#[test]
fn a_paused_handoff_that_does_not_commit_stays_paused() {
    let node = FakeNode::new();
    let id = node.create();
    let engine = node.engine();
    engine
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
    // A running plan of a paused sandbox is refused; a paused plan is taken.
    assert!(engine.handoff_pause(id, mutation(), record(true)).is_err());
    engine.handoff_pause(id, mutation(), record(false)).unwrap();
    // A second delivery of the same plan answers the paused row.
    engine.handoff_pause(id, mutation(), record(false)).unwrap();
    node.archives
        .answers
        .lock()
        .extend([Some(ArchiveAnswer::Superseded)]);
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Paused);
    let told = told(&node);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].1.outcome, HandoffOutcome::PausedOnSource);
    assert_eq!(told[0].1.reason, "aborted");
    // The sandbox resumes locally once the handoff is gone.
    assert_eq!(
        engine.resume(id, mutation()).unwrap().state(),
        NodeState::Running
    );
}

#[test]
fn a_paused_sandbox_that_kept_its_scratch_disks_is_not_moved_or_archived() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(crate::subsystems::TemplateHooks::default(), adapter as _);
    let id = crate::testing::sandbox();
    let options = crate::testing::mounted(vec![crate::testing::scratch_disk("cache")]);
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    let engine = node.engine();
    let pause = |archived: bool| crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived,
    };
    // A pause to memory that stays here keeps the disks.
    engine.pause(id, pause(false)).unwrap();
    assert_eq!(state(&node, id), NodeState::Paused);
    // Its checkpoint restores here alone: a move and an archive would leave the disks behind.
    let moved = engine.handoff_pause(id, mutation(), record(false));
    assert!(
        matches!(moved, Err(crate::EngineError::Unsupported { .. })),
        "{moved:?}"
    );
    let archived = engine.pause(id, pause(true));
    assert!(
        matches!(archived, Err(crate::EngineError::Unsupported { .. })),
        "{archived:?}"
    );
    // Nothing was written down: the sandbox is paused as before, and resumes with its disk.
    assert_eq!(state(&node, id), NodeState::Paused);
    assert!(told(&node).is_empty());
    assert_eq!(
        engine.resume(id, mutation()).unwrap().state(),
        NodeState::Running
    );
}

#[test]
fn a_kill_ends_a_held_vm() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    assert!(matches!(
        node.engine().kill(id, mutation()).unwrap(),
        KillOutcome::Ended(_)
    ));
    assert!(!node.engine().holds_vm(&id));
    assert!(node.host.live_of(id).is_empty());
    assert_eq!(
        *node.network.held_runs.lock(),
        [("held", id), ("ended", id)]
    );
    settle(&node);
    assert!(node.archives.commits.lock().is_empty(), "nothing commits");
}

#[test]
fn a_restart_ends_the_held_vm_and_a_rollback_restores_the_checkpoint() {
    let mut node = FakeNode::new();
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    node.restart();
    assert!(
        node.host.live_of(id).is_empty(),
        "the restart ended the held VM"
    );
    node.archives
        .answers
        .lock()
        .extend([Some(ArchiveAnswer::Abandoned)]);
    settle(&node);
    assert_eq!(
        state(&node, id),
        NodeState::Running,
        "restored from its checkpoint"
    );
    assert_eq!(node.host.live_of(id).len(), 1);
    let told = told(&node);
    assert_eq!(told[0].1.outcome, HandoffOutcome::RunningOnSource);
}

#[test]
fn inbound_holds_charge_the_ledger_until_released_or_their_ceiling() {
    let node = FakeNode::new();
    let engine = node.engine();
    let demand = needs(sandbox(), Vec::new());
    let migration = Uuid::from_bytes(u128::to_be_bytes(7));
    let before = engine.ledger_view();
    assert!(
        !engine
            .hold_inbound(migration, &demand, Duration::from_secs(60))
            .unwrap()
    );
    assert!(
        engine
            .hold_inbound(migration, &demand, Duration::from_secs(60))
            .unwrap()
    );
    assert_ne!(engine.ledger_view(), before, "the hold charges the ledger");
    assert!(engine.release_inbound(migration));
    assert!(!engine.release_inbound(migration));
    assert_eq!(engine.ledger_view(), before);
    // A hold past its ceiling ends at the sweep.
    engine
        .hold_inbound(migration, &demand, Duration::from_millis(1))
        .unwrap();
    std::thread::sleep(Duration::from_millis(5));
    engine.sweep();
    assert_eq!(engine.inbound_holds(), 0);
    assert_eq!(engine.ledger_view(), before);
    // A draining node refuses.
    engine.fence().close(FenceReason::Drain);
    assert!(
        engine
            .hold_inbound(migration, &demand, Duration::from_secs(60))
            .is_err()
    );
}

fn needs(sandbox: SandboxId, mounts: Vec<ProviderName>) -> InboundNeeds {
    InboundNeeds {
        sandbox,
        size: SandboxDemand {
            vcpus: 1,
            memory_mib: 256,
            disk_mib: 1_024,
            scratch_mib: 0,
            native_network: false,
        },
        mounts,
        toolkits: Vec::new(),
    }
}

/// Else the guest is stopped for nothing: its restore would be refused here.
#[test]
fn a_node_that_cannot_serve_a_guest_s_mounts_does_not_hold_it_room() {
    let minute = Duration::from_secs(60);
    let migration = |n| Uuid::from_bytes(u128::to_be_bytes(n));
    let provider = |name: &str| ProviderName::parse(name).unwrap();
    let none = FakeNode::new();
    let before = none.engine().ledger_view();
    let mounted = needs(sandbox(), vec![provider(LIVE_PROVIDER)]);
    let refused = none.engine().hold_inbound(migration(1), &mounted, minute);
    let refused = refused.unwrap_err();
    assert_eq!(
        refused.refusal().unwrap().code(),
        RefusalCode::NodeInfeasible
    );
    // A toolkit's mount needs the gateway of a native network.
    none.network
        .no_gateway
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let toolkits = InboundNeeds {
        toolkits: vec![ToolkitImageRef {
            digest: format!("sha256:{}", "a".repeat(64)),
            size_bytes: 1,
            copy: None,
        }],
        ..needs(sandbox(), Vec::new())
    };
    let refused = none.engine().hold_inbound(migration(1), &toolkits, minute);
    assert!(refused.is_err());
    assert_eq!(none.engine().ledger_view(), before);

    let dir = tempfile::tempdir().unwrap();
    let mounts = live_mounts(dir.path(), 1);
    let node = FakeNode::with_mounts(TemplateHooks::default(), mounts.clone() as _);
    let engine = node.engine();
    let room = mounts.plane().room();
    assert!(!engine.hold_inbound(migration(1), &mounted, minute).unwrap());
    assert_eq!(room.held(&provider(LIVE_PROVIDER)), 1);
    let other = needs(sandbox(), vec![provider(LIVE_PROVIDER)]);
    let refused = engine.hold_inbound(migration(2), &other, minute);
    let refused = refused.unwrap_err();
    assert_eq!(
        refused.refusal().unwrap().code(),
        RefusalCode::CapacityUnavailable
    );
    assert_eq!(engine.inbound_holds(), 1);
    // The place goes back with the room, whoever ends the hold.
    assert!(engine.release_inbound(migration(1)));
    assert!(
        !engine
            .hold_inbound(migration(2), &other, Duration::from_millis(1))
            .unwrap()
    );
    std::thread::sleep(Duration::from_millis(5));
    engine.sweep();
    assert_eq!(room.held(&provider(LIVE_PROVIDER)), 0);
}

/// The target's servers read the stores alone. A store that lacks what the guest wrote would show
/// it older files there, so the move ends and the guest runs on where its servers hold them.
#[test]
fn a_move_whose_stores_lack_a_change_ends_with_the_guest_running_here() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(crate::testing::FakeLiveProvider::default());
    let mounts = crate::testing::live_mounts_of(dir.path(), 1, Arc::clone(&provider));
    let node = FakeNode::with_mounts(TemplateHooks::default(), mounts as _);
    let id = sandbox();
    let mut options =
        crate::testing::mounted(vec![crate::testing::live_mount("data", "/data", "vol-a")]);
    options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    provider.owed.store(1, std::sync::atomic::Ordering::SeqCst);
    let error = node
        .engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap_err();
    assert!(error.to_string().contains("live_fs_not_stored"), "{error}");
    assert_eq!(state(&node, id), NodeState::Running);
    assert!(!node.engine().holds_vm(&id));
    assert!(node.guest.script.lock().held.is_empty());
    // A move that did not commit gives the held guest back running.
    provider.owed.store(0, std::sync::atomic::Ordering::SeqCst);
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    assert!(node.guest.script.lock().held.contains(&id));
    node.archives
        .answers
        .lock()
        .extend([Some(ArchiveAnswer::Abandoned)]);
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Running);
    assert!(node.guest.script.lock().held.is_empty());
}

// ---------------------------------------------------------------- a crash at every point

/// The points a running handoff reaches, pause and commit, with no crash.
fn handoff_points(answers: &[Option<ArchiveAnswer>]) -> Vec<Point> {
    let node = FakeNode::new();
    let id = node.create();
    node.archives.answers.lock().extend(answers.iter().cloned());
    let mut points = Vec::new();
    let seen = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&seen);
    hook::arm(move |point, _| {
        sink.lock().push(point);
        false
    });
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    for _ in 0..6 {
        node.engine().run_archives();
        for status in node.engine().owed_publications().unwrap() {
            node.engine().turn_publication(status.artifact_id).unwrap();
        }
    }
    hook::disarm();
    points.extend(seen.lock().iter().copied());
    points
}

/// A crash at every point of a running handoff, then a restart and the archives settled: the
/// sandbox is in one place: ended with its commit decided `committed`, or running again where
/// the store abandoned the attempt; never both, and at most one VM.
fn crash_handoff(answers: &[Option<ArchiveAnswer>], committed_ends: bool) {
    let points = handoff_points(answers);
    assert!(points.contains(&Point::AfterCommit));
    for (index, point) in points.iter().enumerate() {
        let label = format!("crashed at point {index} ({point:?})");
        let mut node = FakeNode::new();
        let id = node.create();
        node.archives.answers.lock().extend(answers.iter().cloned());
        let mut seen = 0;
        hook::arm(move |_, _| {
            seen += 1;
            seen == index + 1
        });
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            node.engine()
                .handoff_pause(id, mutation(), record(true))
                .unwrap();
            for _ in 0..6 {
                node.engine().run_archives();
                for status in node.engine().owed_publications().unwrap() {
                    node.engine().turn_publication(status.artifact_id).unwrap();
                }
            }
        }));
        hook::disarm();
        if let Err(payload) = outcome {
            assert!(
                payload.downcast_ref::<Crash>().is_some(),
                "{label}: another panic"
            );
        }
        node.restart();
        // The store answers a resent commit by its attempt: the same decision.
        node.archives.answers.lock().clear();
        node.archives
            .answers
            .lock()
            .extend(answers.iter().filter(|answer| answer.is_some()).cloned());
        for _ in 0..4 {
            settle(&node);
            node.clock.advance(1_100);
        }
        let row = node.engine().get(id).unwrap();
        let live = node.host.live_of(id).len();
        assert!(live <= 1, "{label}: {live} VMs");
        match row.state() {
            NodeState::Ended => {
                assert!(committed_ends, "{label}: ended though the store abandoned");
                assert_eq!(live, 0, "{label}: an ended run holds a VM");
            }
            NodeState::Running => {
                assert!(
                    !committed_ends || node.archives.commits.lock().is_empty(),
                    "{label}: runs though the store committed"
                );
                assert_eq!(live, 1, "{label}: a running row without its VM");
            }
            NodeState::Paused => {
                // A crash before the seal leaves the pause to recovery: no commit was sent.
                assert_eq!(live, 0, "{label}: a paused row holds a VM");
            }
            other => panic!("{label}: the row is {other:?}"),
        }
        assert!(
            node.engine().handoff_of(&id).unwrap().is_none(),
            "{label}: the handoff is undecided"
        );
    }
}

#[test]
fn a_crash_at_every_point_of_a_committed_handoff() {
    crash_handoff(&[Some(ArchiveAnswer::Committed)], true);
}

/// The store finds a copy a condemnation took at the first commit.
#[test]
fn a_crash_at_every_point_of_a_handoff_whose_copies_are_stored_again() {
    crash_handoff(
        &[
            Some(ArchiveAnswer::StaleCopies(Vec::new())),
            Some(ArchiveAnswer::Committed),
        ],
        true,
    );
}

#[test]
fn a_crash_at_every_point_of_an_abandoned_handoff() {
    crash_handoff(
        &[Some(ArchiveAnswer::Refused), Some(ArchiveAnswer::Abandoned)],
        false,
    );
}

// ---- the rounds of a running handoff

pub(crate) fn rounds_record(max_rounds: u32, on_timeout: &str) -> HandoffRecord {
    HandoffRecord {
        plan: serde_json::json!({
            "migration": "test",
            "mode": {
                "kind": "running",
                "stop_timeout_secs": 20,
                "rounds": {
                    "max_rounds": max_rounds,
                    "residual_mib": 1,
                    "residual_ms": 60000,
                    "budget_secs": 30,
                    "on_timeout": on_timeout
                }
            }
        }),
        ..record(true)
    }
}

/// A node whose publisher carries rounds and whose closure goes to its peers; its VMs take
/// rounds that copy `pages`.
fn rounds_node(pages: &[u64]) -> FakeNode {
    taking_rounds(FakeNode::new(), pages)
}

fn taking_rounds(node: FakeNode, pages: &[u64]) -> FakeNode {
    node.publisher.state.lock().encodes_rounds = true;
    node.archives
        .peers
        .store(true, std::sync::atomic::Ordering::SeqCst);
    node.host.take_rounds(pages);
    node
}

fn calls(node: &FakeNode, name: &str) -> usize {
    node.host.calls().iter().filter(|c| **c == name).count()
}

#[test]
fn converged_rounds_stand_and_the_held_capture_is_the_rest_of_them() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let paused = node
        .engine()
        .handoff_pause(id, mutation(), rounds_record(8, "abort"))
        .unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    assert!(node.engine().holds_vm(&id));
    assert_eq!(calls(&node, "take_round"), 2, "the second round converged");
    assert_eq!(calls(&node, "give_back_rounds"), 0);
    assert_eq!(calls(&node, "cut_root"), 2, "each round cuts the root");
    let (backend, _) = node.host.live_of(id)[0];
    assert_eq!(
        node.host.journal(backend),
        2,
        "the held VM keeps its rounds"
    );
    let relayed = node.archives.handoff_rounds.lock().clone();
    assert_eq!(
        relayed.iter().map(|r| r.round).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert!(relayed.iter().all(|r| r.sandbox == id));
    let encodes = node.publisher.state.lock().round_encodes.clone();
    assert_eq!(encodes.len(), 2);
    assert_eq!(encodes[0].2, None, "the first round stands on no round");
    assert_eq!(
        encodes[1].2,
        Some(relayed[0].memory_chain),
        "each round is a generation over the round before"
    );
    assert!(encodes.iter().all(|e| e.3), "each round names its cut");
    assert_eq!(relayed[0].artifact, encodes[0].0);
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Ended);
}

/// The first stop's encode still stands in its row, which its move left and only a pass of the
/// reconcile takes away: the second stop must not meet it as a refusal, which would end the run.
#[test]
fn a_guest_moves_again_before_the_record_of_its_last_stop_is_gone() {
    let node = rounds_node(&[50_000, 20, 50_000, 20]);
    let id = node.create();
    let engine = node.engine();
    let pause = || engine.handoff_pause(id, mutation(), rounds_record(8, "abort"));
    let first = pause().unwrap().checkpoint().unwrap();
    let store = engine.store().node();
    let row = store.read(|view| view.memory_encode(&first)).unwrap();
    node.archives
        .answers
        .lock()
        .extend([Some(ArchiveAnswer::Refused), Some(ArchiveAnswer::Abandoned)]);
    for _ in 0..8 {
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
        node.clock.advance(1_100);
        if state(&node, id) == NodeState::Running {
            break;
        }
    }
    assert_eq!(state(&node, id), NodeState::Running, "the move was undone");
    // As a move that is undone before anybody encoded leaves it.
    store
        .write(agentrun_node_store::WriterUse::StepRecords, |txn| {
            txn.put_memory_encode(row.as_ref().unwrap())
        })
        .unwrap();
    let owed = |artifact| engine.pending_parent(artifact).unwrap().is_some();
    assert!(owed(first), "the row of the first stop is still there");
    let second = pause().unwrap();
    assert_eq!(second.state(), NodeState::Paused);
    assert!(owed(second.checkpoint().unwrap()));
    assert!(!owed(first), "a sandbox has one pause at a time");
}

/// The reconcile runs beside every step. It falls on any point of a stop, and the encode that the
/// stop owes is there all the same: without it only the last pages of the guest would be sent.
#[test]
fn a_reconcile_at_any_point_of_a_stop_leaves_the_encode_it_owes() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let core = std::sync::Arc::clone(&node.engine().core);
    hook::arm(move |_, _| {
        core.store.reconcile().unwrap();
        false
    });
    let paused = node
        .engine()
        .handoff_pause(id, mutation(), rounds_record(8, "abort"));
    hook::disarm();
    let artifact = paused.unwrap().checkpoint().unwrap();
    node.engine().store().reconcile().unwrap();
    assert!(node.engine().pending_parent(artifact).unwrap().is_some());
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Ended, "the sandbox moved");
}

/// A target can restore nothing from the last pages alone, so they are not sent: the guest, whose
/// VM is still held, runs on here.
#[test]
fn a_stop_whose_encode_is_lost_is_not_sent_and_the_guest_runs_on() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let engine = node.engine();
    let paused = engine.handoff_pause(id, mutation(), rounds_record(8, "abort"));
    let artifact = paused.unwrap().checkpoint().unwrap();
    engine
        .store()
        .node()
        .write(WriterUse::StepRecords, |txn| {
            txn.delete_memory_encode(&artifact)
        })
        .unwrap();
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Running);
    let told = told(&node);
    assert_eq!(told.len(), 1, "the migration hears of it");
    assert_eq!(told[0].1.reason, "source_failed");
    assert_eq!(told[0].1.outcome, HandoffOutcome::RunningOnSource);
    assert!(node.archives.commits.lock().is_empty());
}

#[test]
fn rounds_that_do_not_converge_abort_the_move_and_the_guest_runs_on() {
    let node = rounds_node(&[50_000, 50_000]);
    let id = node.create();
    let error = node
        .engine()
        .handoff_pause(id, mutation(), rounds_record(2, "abort"))
        .unwrap_err();
    assert!(error.to_string().contains("most_rounds"), "{error}");
    assert_eq!(state(&node, id), NodeState::Running);
    assert!(!node.engine().holds_vm(&id));
    let (backend, _) = node.host.live_of(id)[0];
    assert_eq!(node.host.journal(backend), 0, "the rounds went back");
    assert_eq!(
        calls(&node, "checkpoint_held"),
        0,
        "the guest never stopped"
    );
    let told = told(&node);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].1.reason, "not_converging");
    assert_eq!(told[0].1.outcome, HandoffOutcome::RunningOnSource);
    // The run is whole: a pause works.
    let paused = node
        .engine()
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
    assert_eq!(paused.state(), NodeState::Paused);
}

#[test]
fn rounds_that_do_not_converge_stop_the_guest_all_the_same_where_the_plan_forces() {
    let node = rounds_node(&[50_000, 50_000]);
    let id = node.create();
    let paused = node
        .engine()
        .handoff_pause(id, mutation(), rounds_record(2, "force_complete"))
        .unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    let (backend, _) = node.host.live_of(id)[0];
    assert_eq!(node.host.journal(backend), 2);
}

#[test]
fn a_round_that_the_target_missed_comes_with_the_next_one() {
    let node = rounds_node(&[50_000, 20]);
    node.archives
        .round_refusals
        .store(1, std::sync::atomic::Ordering::SeqCst);
    let missed = || METRICS.handoff_rounds_total.get(RoundOffer::Missed);
    let before = missed();
    let id = node.create();
    let paused = node
        .engine()
        .handoff_pause(id, mutation(), rounds_record(8, "abort"))
        .unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    assert!(missed() > before);
    assert_eq!(calls(&node, "take_round"), 2, "the second round converged");
    assert_eq!(calls(&node, "give_back_rounds"), 0);
    let (backend, _) = node.host.live_of(id)[0];
    assert_eq!(
        node.host.journal(backend),
        2,
        "the stop is the rest of both"
    );
    let offered: Vec<u32> = (node.archives.handoff_rounds.lock().iter())
        .map(|round| round.round)
        .collect();
    assert_eq!(offered, [1, 2]);
}

#[test]
fn a_move_whose_target_misses_the_last_round_ends_and_its_guest_never_stopped() {
    for on_timeout in ["abort", "force_complete"] {
        let node = rounds_node(&[50_000, 20]);
        node.archives
            .round_refusals
            .store(2, std::sync::atomic::Ordering::SeqCst);
        let id = node.create();
        let error = node
            .engine()
            .handoff_pause(id, mutation(), rounds_record(2, on_timeout))
            .unwrap_err();
        assert!(error.to_string().contains("target"), "{error}");
        assert_eq!(state(&node, id), NodeState::Running);
        assert_eq!(calls(&node, "take_round"), 2);
        assert_eq!(calls(&node, "checkpoint_held"), 0);
        let (backend, _) = node.host.live_of(id)[0];
        assert_eq!(node.host.journal(backend), 0, "the rounds went back");
        let told = told(&node);
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].1.reason, "target_failed");
        assert_eq!(told[0].1.outcome, HandoffOutcome::RunningOnSource);
    }
}

/// A slow link is no failed target: the policy decides, and a stop that comes lies over the
/// rounds.
#[test]
fn a_target_still_at_work_when_the_time_is_over_leaves_the_end_to_the_plan() {
    for on_timeout in ["abort", "force_complete"] {
        let node = rounds_node(&[50_000, 50_000]);
        let budget = Duration::from_secs(1);
        *node.archives.round_lasts.lock() = Some(budget);
        let id = node.create();
        let mut handoff = rounds_record(8, on_timeout);
        handoff.plan["mode"]["rounds"]["budget_secs"] = budget.as_secs().into();
        let paused = node.engine().handoff_pause(id, mutation(), handoff);
        assert_eq!(calls(&node, "take_round"), 1);
        let (backend, _) = node.host.live_of(id)[0];
        if on_timeout == "abort" {
            assert!(paused.unwrap_err().to_string().contains("out_of_time"));
            assert_eq!(told(&node)[0].1.reason, "not_converging");
            assert_eq!(node.host.journal(backend), 0);
        } else {
            assert_eq!(paused.unwrap().state(), NodeState::Paused);
            assert_eq!(node.host.journal(backend), 1);
        }
    }
}

#[test]
fn a_failed_round_or_encode_gives_every_round_back_and_only_a_forced_move_stops_for_all() {
    for (encode_fails, on_timeout) in [
        (false, "abort"),
        (true, "abort"),
        (false, "force_complete"),
        (true, "force_complete"),
    ] {
        let node = rounds_node(&[50_000, 50_000, 50_000]);
        if encode_fails {
            node.publisher.state.lock().round_encode_fails = 1;
        } else {
            node.host.inject(crate::testing::FakeFault::RoundFails(
                Disposition::NotApplied,
            ));
        }
        let id = node.create();
        let paused = node
            .engine()
            .handoff_pause(id, mutation(), rounds_record(8, on_timeout));
        if on_timeout == "abort" {
            paused.unwrap_err();
            assert_eq!(state(&node, id), NodeState::Running);
            assert_eq!(calls(&node, "checkpoint_held"), 0);
            assert_eq!(told(&node)[0].1.reason, "source_failed");
        } else {
            assert_eq!(paused.unwrap().state(), NodeState::Paused);
        }
        assert_eq!(calls(&node, "give_back_rounds"), 1);
        let (backend, _) = node.host.live_of(id)[0];
        assert_eq!(node.host.journal(backend), 0);
    }
}

#[test]
fn rounds_that_cannot_go_back_refuse_the_capture() {
    let node = rounds_node(&[50_000, 50_000]);
    node.archives
        .round_refusals
        .store(2, std::sync::atomic::Ordering::SeqCst);
    node.host.inject(crate::testing::FakeFault::GiveBackFails);
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), rounds_record(2, "abort"))
        .unwrap_err();
    assert_eq!(state(&node, id), NodeState::Running);
    assert_eq!(calls(&node, "checkpoint_held"), 0);
    let told = told(&node);
    assert_eq!(told[0].1.outcome, HandoffOutcome::RunningOnSource);
}

#[test]
fn a_guest_takes_no_round_where_the_publisher_carries_none() {
    let node = rounds_node(&[50_000]);
    node.publisher.state.lock().encodes_rounds = false;
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), rounds_record(8, "abort"))
        .unwrap();
    assert_eq!(calls(&node, "take_round"), 0);
    assert!(node.archives.handoff_rounds.lock().is_empty());
}

#[test]
fn a_crash_in_a_round_ends_the_delivery_and_recovery_runs_the_guest_on() {
    let mut node = rounds_node(&[50_000, 50_000, 50_000]);
    let id = node.create();
    hook::arm(|point, _| point == Point::Named("H2"));
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        node.engine()
            .handoff_pause(id, mutation(), rounds_record(8, "abort"))
            .unwrap();
    }));
    hook::disarm();
    assert!(outcome.unwrap_err().downcast_ref::<Crash>().is_some());
    node.restart();
    settle(&node);
    // The record shows a round in flight: the capture is refused and the guest runs on.
    assert_eq!(state(&node, id), NodeState::Running);
    assert_eq!(node.host.live_of(id).len(), 1);
    assert_eq!(calls(&node, "checkpoint_held"), 0);
    let told = told(&node);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].1.outcome, HandoffOutcome::RunningOnSource);
}

// ---- what a guest's first round lies over

/// Changes the record of the checkpoint `artifact` by `change`.
fn rewrite_record(
    node: &FakeNode,
    artifact: agentrun_identity::ArtifactId,
    change: impl Fn(&mut crate::engine::CheckpointRecord),
) {
    node.engine()
        .core
        .store
        .node()
        .write(agentrun_node_store::WriterUse::StepRecords, |txn| {
            let mut row = txn.artifact(&artifact)?.unwrap();
            let mut record: crate::engine::CheckpointRecord = row.body.decode("artifacts")?;
            change(&mut record);
            row.body = agentrun_node_store::BodyCodec::json("artifacts", &record)?;
            txn.put_artifact(&row)
        })
        .unwrap();
}

/// Names `chain` as the memory chain an encode installed on `artifact`'s row, and, where `held`,
/// as one the publisher's store holds whole.
fn install_chain(
    node: &FakeNode,
    artifact: agentrun_identity::ArtifactId,
    held: bool,
) -> agentrun_identity::ChainIdentity {
    let chain = agentrun_identity::ChainIdentity::of_bytes(artifact.to_string().as_bytes());
    rewrite_record(node, artifact, |record| {
        record.memory_chain = Some(serde_json::json!({ "document": chain.to_string() }));
    });
    if held {
        node.publisher.state.lock().held_chains.push(chain);
    }
    chain
}

fn digest(chain: agentrun_identity::ChainIdentity) -> agentrun_identity::ContentDigest {
    agentrun_identity::ContentDigest::from_bytes(*chain.as_bytes())
}

/// Pauses `id` and resumes it: a guest restored from its pause's checkpoint, which answers.
fn paused_and_resumed(node: &FakeNode, id: SandboxId) -> agentrun_identity::ArtifactId {
    let engine = node.engine();
    engine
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
    let checkpoint = engine
        .core
        .row(&id)
        .unwrap()
        .record
        .snapshot
        .as_ref()
        .unwrap()
        .artifact_id;
    assert_eq!(
        engine.resume(id, mutation()).unwrap().state(),
        NodeState::Running
    );
    checkpoint
}

#[test]
fn a_restored_guest_lays_its_first_round_over_the_chain_it_was_restored_from() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let checkpoint = paused_and_resumed(&node, id);
    let chain = install_chain(&node, checkpoint, true);
    let paused = node
        .engine()
        .handoff_pause(id, mutation(), rounds_record(8, "abort"))
        .unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    assert_eq!(calls(&node, "take_round"), 2);
    let encodes = node.publisher.state.lock().round_encodes.clone();
    assert_eq!(encodes.len(), 2);
    assert_eq!(encodes[0].2, Some(digest(chain)), "over the restored chain");
    assert!(encodes[0].4, "another checkpoint's chain, as the lineage");
    let relayed = node.archives.handoff_rounds.lock().clone();
    assert_eq!(encodes[1].2, Some(relayed[0].memory_chain));
    assert!(!encodes[1].4, "the second round lies over the first");
}

/// Longer than anything that is cut short takes, on a loaded host too.
const ENDLESS: Duration = Duration::from_secs(20);

/// Runs a move of `id` whose target takes [`ENDLESS`] for its first round, and `meanwhile` once
/// the target was asked; answers how the move's pause ended.
fn asked_for_ever(node: &FakeNode, id: SandboxId, meanwhile: impl FnOnce()) -> EngineError {
    *node.archives.round_lasts.lock() = Some(ENDLESS);
    std::thread::scope(|scope| {
        let paused = scope.spawn(|| {
            node.engine()
                .handoff_pause(id, mutation(), rounds_record(8, "force_complete"))
        });
        while node.archives.handoff_rounds.lock().is_empty() {
            assert!(!paused.is_finished(), "the target was not asked");
            std::thread::yield_now();
        }
        meanwhile();
        paused.join().unwrap().unwrap_err()
    })
}

#[test]
fn a_kill_waits_for_no_round_of_a_move() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let began = std::time::Instant::now();
    let refused = asked_for_ever(&node, id, || {
        let killed = node.engine().kill(id, mutation()).unwrap();
        assert!(matches!(killed, KillOutcome::Ended(_)));
    });
    assert!(began.elapsed() < ENDLESS / 2, "{:?}", began.elapsed());
    assert!(matches!(refused, EngineError::NotCapturable { .. }));
    assert_eq!(calls(&node, "give_back_rounds"), 1);
    assert_eq!(calls(&node, "take_round"), 1);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
}

/// A move's rounds last for minutes: the deadline and the labels of its sandbox change meanwhile,
/// and its guest is measured and probed, for the node files its VM.
#[test]
fn what_changes_the_row_alone_waits_for_no_round_and_is_in_the_row_of_the_stop() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let engine = node.engine();
    *node.archives.round_lasts.lock() = Some(Duration::from_secs(3));
    let labels = std::collections::BTreeMap::from([("stage".to_owned(), "moves".to_owned())]);
    let paused = std::thread::scope(|scope| {
        let paused =
            scope.spawn(|| engine.handoff_pause(id, mutation(), rounds_record(8, "abort")));
        while node.archives.handoff_rounds.lock().is_empty() {
            assert!(!paused.is_finished(), "the target was not asked");
            std::thread::yield_now();
        }
        engine.touch(id, mutation()).unwrap();
        let patch = crate::PatchRequest {
            mutation: mutation(),
            labels: Some(labels.clone()),
            lifecycle: None,
        };
        engine.patch(id, patch).unwrap();
        assert!(engine.core.live.filed(&id).is_some());
        assert_eq!(calls(&node, "take_round"), 1, "the first round still runs");
        // The next round is taken at once.
        *node.archives.round_lasts.lock() = None;
        paused.join().unwrap().unwrap()
    });
    assert_eq!(paused.state(), NodeState::Paused);
    assert_eq!(paused.entry().record.labels, labels);
    assert_eq!(calls(&node, "take_round"), 2);
    settle(&node);
    assert_eq!(state(&node, id), NodeState::Ended, "the sandbox moved");
}

/// An application that flushes and holds its writes for its hook stands still from then on: the
/// rounds come before it, and one that cannot be moved after them is not asked at all.
#[test]
fn the_guest_prepares_for_the_stop_of_a_move_after_its_rounds() {
    use crate::subsystems::HookPoint;
    let hooks = TemplateHooks {
        before_checkpoint: true,
        after_restore: false,
    };
    let asked = |node: &FakeNode| -> Vec<HookPoint> {
        let script = node.guest.script.lock();
        script.hooks.iter().map(|(_, point, _)| *point).collect()
    };
    // Rounds that do not converge end the move before anyone is asked.
    let node = taking_rounds(FakeNode::with(hooks, |_| {}), &[50_000, 50_000]);
    let id = node.create();
    let engine = node.engine();
    let refused = engine.handoff_pause(id, mutation(), rounds_record(2, "abort"));
    assert!(refused.is_err());
    assert_eq!(asked(&node), []);

    // A guest that aborts runs on with its rounds given back, is told so, and so is the cell.
    let node = taking_rounds(FakeNode::with(hooks, |_| {}), &[50_000, 20, 50_000, 20]);
    let id = node.create();
    let engine = node.engine();
    node.guest.script.lock().abort_before_checkpoint.push(id);
    let aborted = engine.handoff_pause(id, mutation(), rounds_record(8, "abort"));
    assert!(matches!(aborted, Err(EngineError::HookAborted { .. })));
    node.heard(id);
    assert_eq!(calls(&node, "take_round"), 2, "both rounds came before it");
    assert_eq!(calls(&node, "give_back_rounds"), 1);
    assert_eq!(calls(&node, "checkpoint_held"), 0);
    assert_eq!(
        asked(&node),
        [HookPoint::BeforeCheckpoint, HookPoint::SourceResumed]
    );
    assert_eq!(state(&node, id), NodeState::Running);
    let told = told(&node);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].1.outcome, HandoffOutcome::RunningOnSource);

    // The next move is taken, and stops the guest once it prepared.
    node.guest.script.lock().abort_before_checkpoint.clear();
    let paused = engine.handoff_pause(id, mutation(), rounds_record(8, "abort"));
    assert_eq!(paused.unwrap().state(), NodeState::Paused);
    assert_eq!(calls(&node, "take_round"), 4);
    assert_eq!(asked(&node).last(), Some(&HookPoint::BeforeCheckpoint));
}

#[test]
fn the_end_of_a_vmm_waits_for_no_round_of_its_move() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let backend = node.engine().core.row(&id).unwrap().record.backend_id;
    let began = std::time::Instant::now();
    asked_for_ever(&node, id, || {
        node.host.crash(backend.unwrap(), false);
        node.engine().run_chores();
    });
    node.engine().run_chores();
    assert!(began.elapsed() < ENDLESS / 2, "{:?}", began.elapsed());
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
}

#[test]
fn a_guest_from_another_tenants_checkpoint_takes_rounds_too() {
    use agentrun_identity::{NodeTag, Uuid};
    let node = rounds_node(&[50_000, 20]);
    let owner = SandboxId::from_uuid(
        crate::testing::other_tenant(),
        Uuid::now_v7(),
        NodeTag::from_value(42).unwrap(),
    );
    let engine = node.engine();
    engine.create(node.boot_request(owner)).unwrap();
    let snapshot = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let checkpoint = engine.snapshot(owner, snapshot).unwrap().artifact_id;
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: checkpoint,
    };
    engine.create(request).unwrap();
    let chain = install_chain(&node, checkpoint, true);
    let paused = engine
        .handoff_pause(id, mutation(), rounds_record(8, "abort"))
        .unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    assert_eq!(calls(&node, "take_round"), 2);
    let encodes = node.publisher.state.lock().round_encodes.clone();
    assert_eq!(encodes[0].2, Some(digest(chain)));
    assert!(encodes[0].4, "another checkpoint's chain, as the lineage");
}

#[test]
fn a_restored_guest_takes_no_round_where_its_chain_is_not_held_whole() {
    for installed in [false, true] {
        let node = rounds_node(&[50_000, 20]);
        let id = node.create();
        let checkpoint = paused_and_resumed(&node, id);
        if installed {
            install_chain(&node, checkpoint, false);
        }
        let paused = node
            .engine()
            .handoff_pause(id, mutation(), rounds_record(8, "abort"))
            .unwrap();
        assert_eq!(
            paused.state(),
            NodeState::Paused,
            "the stop captures every page"
        );
        assert_eq!(calls(&node, "take_round"), 0);
    }
}

#[test]
fn a_sealed_running_capture_is_what_the_first_round_lies_over() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let snapshot = node
        .engine()
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let chain = install_chain(&node, snapshot, true);
    node.engine()
        .handoff_pause(id, mutation(), rounds_record(8, "abort"))
        .unwrap();
    let encodes = node.publisher.state.lock().round_encodes.clone();
    assert_eq!(
        encodes[0].2,
        Some(digest(chain)),
        "the capture started the record again"
    );
    assert!(encodes[0].4);
}

#[test]
fn a_capture_that_never_sealed_leaves_the_guest_without_rounds() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    node.host.inject(crate::testing::FakeFault::CaptureFails(
        Disposition::StillRunning,
    ));
    node.engine()
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap_err();
    assert_eq!(state(&node, id), NodeState::Running);
    node.engine()
        .handoff_pause(id, mutation(), rounds_record(8, "abort"))
        .unwrap();
    assert_eq!(
        calls(&node, "take_round"),
        0,
        "what the memory lies over is not known"
    );
}

#[test]
fn a_guest_restored_from_a_checkpoint_the_node_published_lays_its_first_round_over_that_chain() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let checkpoint = paused_and_resumed(&node, id);
    // The node's own publication of the checkpoint encoded its memory as a chain the store
    // holds; the checkpoint's record names none.
    let chain = agentrun_identity::ChainIdentity::of_bytes(b"the published chain");
    {
        let mut state = node.publisher.state.lock();
        state.held_chains.push(chain);
        state
            .outcomes
            .push(agentrun_publication::PublicationOutcome::Encoded {
                content: agentrun_publication::EncodedContent {
                    manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"root"),
                    manifest: "{}".to_owned(),
                    memory_chain: Some(chain),
                    rootfs_chain: None,
                    objects: 1,
                    bytes: 1,
                },
            });
    }
    let engine = node.engine();
    engine
        .ensure_publication(crate::entry::publish::tests::order(
            checkpoint,
            agentrun_identity::OperationId::new_create(),
        ))
        .unwrap();
    engine.turn_publication(checkpoint).unwrap();
    let paused = engine
        .handoff_pause(id, mutation(), rounds_record(8, "abort"))
        .unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    assert_eq!(calls(&node, "take_round"), 2);
    let encodes = node.publisher.state.lock().round_encodes.clone();
    assert_eq!(
        encodes[0].2,
        Some(digest(chain)),
        "over the published chain"
    );
    assert!(encodes[0].4, "another checkpoint's chain, as the lineage");
}

/// A layered node that carries rounds, encoded into its publication store, and a running guest
/// whose last capture lies over a served closure: the guest, the checkpoint, and the document of
/// the chain the closure serves.
#[cfg(target_os = "linux")]
fn guest_over_a_served_closure() -> (
    FakeNode,
    SandboxId,
    agentrun_identity::ArtifactId,
    agentrun_artifact_format::Frozen<agentrun_artifact_format::MemoryChainDocument>,
) {
    let node = FakeNode::layered();
    {
        let mut state = node.publisher.state.lock();
        state.encodes_rounds = true;
        state.round_encoder = Some(crate::subsystems::RoundEncoder::of(&node.settings));
    }
    node.archives
        .peers
        .store(true, std::sync::atomic::Ordering::SeqCst);
    node.host.take_rounds(&[20]);
    let (checkpoint, served) = crate::entry::publish::tests::served_layers(&node, None);
    let id = crate::entry::create::load_checkpoint(&node.engine().core, &checkpoint)
        .unwrap()
        .sandbox_id;
    (node, id, checkpoint, served)
}

/// Hands the guest `id` off and answers the chain its first round lay over.
#[cfg(target_os = "linux")]
fn first_round_over(node: &FakeNode, id: SandboxId) -> agentrun_identity::ChainIdentity {
    node.engine()
        .handoff_pause(id, mutation(), rounds_record(8, "abort"))
        .unwrap();
    assert!(calls(node, "take_round") > 0, "the guest takes rounds");
    let encodes = node.publisher.state.lock().round_encodes.clone();
    assert!(encodes[0].4, "another checkpoint's chain, as the lineage");
    agentrun_identity::ChainIdentity::from_bytes(*encodes[0].2.unwrap().as_bytes())
}

/// Asserts that `chain` is the served chain with the checkpoint's memory layers as one more
/// generation, held whole.
#[cfg(target_os = "linux")]
fn assert_holds_the_layers(
    node: &FakeNode,
    chain: agentrun_identity::ChainIdentity,
    checkpoint: agentrun_identity::ArtifactId,
    served: &agentrun_artifact_format::MemoryChainDocument,
) {
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let encoded = agentrun_publication::memory::sealed_chain(&store, chain, checkpoint).unwrap();
    let generations = &encoded.document.document().generations;
    let below = served.generations.len();
    assert_eq!(generations.len(), below + 1, "the layers are a generation");
    assert_eq!(generations[..below], served.generations[..]);
    assert!(agentrun_publication::memory::holds_whole(&store, chain).unwrap());
}

/// Only Linux: the pages that a guest wrote into a layer of its memory are those that the layer's
/// file has blocks for, which no other system tells page by page.
#[cfg(target_os = "linux")]
#[test]
fn a_guest_over_unpublished_layers_of_a_served_closure_lays_its_first_round_over_the_layers() {
    let (node, id, checkpoint, served) = guest_over_a_served_closure();
    // A round takes no page the VMM maps from a layer: over the served chain alone the target
    // would run without them.
    let chain = first_round_over(&node, id);
    assert_ne!(chain, served.identity());
    assert_holds_the_layers(&node, chain, checkpoint, served.document());
}

/// Only Linux: the pages that a guest wrote into a layer of its memory are those that the layer's
/// file has blocks for, which no other system tells page by page.
#[cfg(target_os = "linux")]
#[test]
fn a_guest_over_layers_whose_publication_ended_lays_its_first_round_over_the_published_chain() {
    let (node, id, checkpoint, served) = guest_over_a_served_closure();
    let engine = node.engine();
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    engine
        .ensure_publication(crate::entry::publish::tests::order(
            checkpoint,
            agentrun_identity::OperationId::new_create(),
        ))
        .unwrap();
    // The chain the publication's encode names: one of its own, told from the layers' encode.
    let layers = crate::entry::publish::sealed_chain(&engine.core, &checkpoint).unwrap();
    let published = agentrun_publication::memory::with_prefetch(
        &store,
        layers,
        vec![agentrun_artifact_format::PageRun {
            first_page: 0,
            pages: 1,
        }],
    )
    .unwrap()
    .identity();
    assert_ne!(published, layers);
    node.publisher
        .state
        .lock()
        .outcomes
        .push(agentrun_publication::PublicationOutcome::Encoded {
            content: agentrun_publication::EncodedContent {
                manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"root"),
                manifest: "{}".to_owned(),
                memory_chain: Some(published),
                rootfs_chain: None,
                objects: 1,
                bytes: 1,
            },
        });
    while engine
        .publication_status(checkpoint)
        .unwrap()
        .is_none_or(|status| status.phase != crate::entry::publish::JobPhase::Published)
    {
        engine.turn_publication(checkpoint).unwrap();
    }
    engine.publication_readied(checkpoint).unwrap();
    let chain = first_round_over(&node, id);
    assert_eq!(chain, published, "the job ended and its chain is held");
    assert_holds_the_layers(&node, chain, checkpoint, served.document());
}

/// Only Linux: the pages that a guest wrote into a layer of its memory are those that the layer's
/// file has blocks for, which no other system tells page by page.
#[cfg(target_os = "linux")]
#[test]
fn a_guest_restored_from_a_fetched_closure_lays_its_first_round_over_the_served_chain() {
    let (node, id, checkpoint, served) = guest_over_a_served_closure();
    let engine = node.engine();
    // The checkpoint is the closure itself, as a fetch lays it out: what it serves is the
    // checkpoint's whole memory.
    let record = crate::entry::create::load_checkpoint(&engine.core, &checkpoint).unwrap();
    let captured = std::path::PathBuf::from(&record.directory);
    let fetched = captured.with_file_name(format!(
        "{}{checkpoint}",
        crate::entry::remote::FETCHED_CLOSURE
    ));
    std::fs::rename(&captured, &fetched).unwrap();
    rewrite_record(&node, checkpoint, |record| {
        record.directory = fetched.to_string_lossy().into_owned();
    });
    assert_eq!(first_round_over(&node, id), served.identity());
}

/// Writes into the checkpoint `artifact` a served record the node cannot hold: the closure of a
/// chain whose document it cannot read.
fn serve_unheld(node: &FakeNode, artifact: agentrun_identity::ArtifactId) {
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    let closure = crate::subsystems::ServedClosure {
        source: "sha256:0123".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: Some(crate::subsystems::ServedChain {
            document: agentrun_identity::ObjectDigest::of_bytes(b"a chain"),
            manifest: "{}".to_owned(),
        }),
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    };
    std::fs::write(
        std::path::Path::new(&record.directory).join(crate::subsystems::SERVED_CLOSURE),
        serde_json::to_vec(&closure).unwrap(),
    )
    .unwrap();
}

#[test]
fn a_guest_over_a_closure_the_node_cannot_send_refuses_the_move_before_the_stop() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let checkpoint = paused_and_resumed(&node, id);
    serve_unheld(&node, checkpoint);
    let refused = node
        .engine()
        .handoff_pause(id, mutation(), rounds_record(8, "force_complete"));
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(
        state(&node, id),
        NodeState::Running,
        "the guest never stopped"
    );
    assert_eq!(calls(&node, "take_round"), 0);
    assert!(!node.engine().holds_vm(&id), "no stop holds a VM");
    let told = told(&node);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].1.reason, "source_failed");
    assert_eq!(told[0].1.outcome, HandoffOutcome::RunningOnSource);
}

#[test]
fn a_handoff_whose_publication_cannot_start_rolls_back_at_once() {
    let node = FakeNode::new();
    let id = node.create();
    let engine = node.engine();
    engine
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
    let row = engine.core.row(&id).unwrap();
    serve_unheld(&node, row.record.snapshot.as_ref().unwrap().artifact_id);
    engine.handoff_pause(id, mutation(), record(false)).unwrap();
    settle(&node);
    let told = told(&node);
    assert_eq!(told.len(), 1, "the migration hears of it");
    assert_eq!(told[0].1.reason, "source_failed");
    assert_eq!(told[0].1.outcome, HandoffOutcome::PausedOnSource);
    assert!(
        engine.handoff_of(&id).unwrap().is_none(),
        "the handoff ended"
    );
    assert_eq!(state(&node, id), NodeState::Paused);
    assert!(node.archives.commits.lock().is_empty());
}

/// A node that handed its sandbox over: the sandbox and the files of its checkpoint.
fn handed_over(node: &FakeNode) -> (SandboxId, ArtifactId, PathBuf) {
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), record(true))
        .unwrap();
    let artifact = node.engine().get(id).unwrap().checkpoint().unwrap();
    settle(node);
    assert_eq!(state(node, id), NodeState::Ended);
    let kept = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    (id, artifact, PathBuf::from(kept.directory))
}

#[test]
fn a_checkpoint_handed_over_outlives_its_age_and_a_full_disk() {
    let node = FakeNode::new();
    let (_, _, files) = handed_over(&node);
    let size = 1 << 40;
    node.disk.set(size, size / 100);
    for needed in [None, Some(true)] {
        *node.archives.copies_needed.lock() = needed;
        node.clock.advance(7_200_000);
        let report = node.engine().sweep();
        assert_eq!(report.kept_copies_removed, 0);
        assert_eq!(report.unneeded_copies_removed, 0);
        assert_eq!(report.relief.kept_evicted, 0);
        assert!(files.is_dir(), "the next target reads it from here");
    }
}

#[test]
fn a_checkpoint_handed_over_goes_once_the_control_plane_names_it_no_more() {
    let node = FakeNode::new();
    let (_, _, files) = handed_over(&node);
    *node.archives.copies_needed.lock() = Some(false);
    node.clock.advance(299_000);
    node.engine().sweep();
    assert!(
        files.is_dir(),
        "it is not asked about while its move goes on"
    );
    node.clock.advance(1_001);
    assert_eq!(node.engine().sweep().unneeded_copies_removed, 1);
    assert!(!files.exists());

    let (_, artifact, files) = handed_over(&node);
    *node.archives.copies_needed.lock() = None;
    // The notice of the store, which it owes as the sandbox runs elsewhere, comes at any time.
    let released = node.engine().release_artifact(artifact.tenant(), artifact);
    assert!(released.unwrap());
    node.engine().sweep();
    assert!(!files.exists());
}
