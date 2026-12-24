#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_identity::{SandboxId, Uuid};
use agentrun_node_store::{ArchiveClass, NodeState};
use parking_lot::Mutex;

use super::{ArchiveTasks, Claimed};
use crate::engine::HandoffRecord;
use crate::testing::{FakeNode, OnCommit, mutation};
use crate::{ArchiveOwner, ArchivePlan, PauseRequest};

/// Far below the loop's longest sleep and the publication schedule's tick: what is done by then
/// was woken, not found by a timer.
const AT_ONCE: Duration = Duration::from_millis(800);

fn handoff() -> HandoffRecord {
    HandoffRecord {
        plan: serde_json::json!({ "migration": "test" }),
        migration: Uuid::from_bytes(u128::to_be_bytes(0x0190_f000_0000_7000_8000_0000_0000_0042)),
        running: true,
        stop_timeout_secs: 20,
        stopped_at_ms: 0,
        running_deadline_ms: None,
    }
}

fn archived() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: true,
    }
}

fn sandbox(index: u128) -> SandboxId {
    SandboxId::new(
        crate::testing::tenant(),
        index,
        agentrun_identity::NodeTag::from_value(5).unwrap(),
    )
}

/// A node whose other loops stay out of the way.
fn node() -> FakeNode {
    FakeNode::with(Default::default(), |settings| {
        settings.sweep_interval = Duration::from_secs(3_600);
        settings.agent_probe_period = Duration::from_secs(3_600);
    })
}

fn until(what: &str, bound: Duration, done: impl Fn() -> bool) -> Duration {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < bound, "{what} within {bound:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
    began.elapsed()
}

fn ended(node: &FakeNode, id: SandboxId) -> bool {
    node.engine().get(id).unwrap().state() == NodeState::Ended
}

#[test]
fn a_seal_wakes_the_loop() {
    let node = node();
    let (moved, archived_one) = (node.create(), node.create());
    let background = node.engine().start_background().unwrap();
    // The loops sleep: whatever they had at their start is done.
    std::thread::sleep(Duration::from_millis(50));
    node.engine()
        .handoff_pause(moved, mutation(), handoff())
        .unwrap();
    until("a handoff's commit", AT_ONCE, || ended(&node, moved));
    node.engine().pause(archived_one, archived()).unwrap();
    until("an archive's commit", AT_ONCE, || {
        ended(&node, archived_one)
    });
    background.stop();
    assert_eq!(node.archives.commits.lock().len(), 2);
}

#[test]
fn a_loop_that_starts_takes_up_what_is_under_way() {
    let node = node();
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), handoff())
        .unwrap();
    // The process ended with the closure being published: its row looks again in a minute.
    node.engine().run_archives();
    let background = node.engine().start_background().unwrap();
    until("the commit", AT_ONCE, || ended(&node, id));
    background.stop();
}

#[test]
fn sixteen_moves_do_not_wait_for_each_other() {
    let node = node();
    let moves: Vec<SandboxId> = (0..16).map(|_| node.create()).collect();
    let (at_once, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    *node.archives.on_commit.lock() = Some(OnCommit(Arc::new({
        let (at_once, most) = (Arc::clone(&at_once), Arc::clone(&most));
        move |_| {
            let now = at_once.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            // The target's import.
            std::thread::sleep(Duration::from_millis(500));
            at_once.fetch_sub(1, Ordering::SeqCst);
        }
    })));
    let background = node.engine().start_background().unwrap();
    let began = Instant::now();
    for id in &moves {
        node.engine()
            .handoff_pause(*id, mutation(), handoff())
            .unwrap();
    }
    // One after another they take 8 s.
    until("every commit", Duration::from_secs(4), || {
        moves.iter().all(|id| ended(&node, *id))
    });
    assert!(began.elapsed() < Duration::from_secs(4));
    assert!(most.load(Ordering::SeqCst) > 8, "the calls overlap");
    background.stop();
}

#[test]
fn a_hanging_archive_does_not_hold_a_handoff() {
    let node = node();
    let archives: Vec<SandboxId> = (0..8).map(|_| node.create()).collect();
    let moved = node.create();
    let (release, hang) = std::sync::mpsc::channel::<()>();
    let hang = Mutex::new(hang);
    let hanging = Arc::new(AtomicUsize::new(0));
    *node.archives.on_commit.lock() = Some(OnCommit(Arc::new({
        let hanging = Arc::clone(&hanging);
        move |attempt| {
            if attempt.handoff.is_none() {
                hanging.fetch_add(1, Ordering::SeqCst);
                // Ends once the test lets go of the sender.
                let _ = hang.lock().recv();
            }
        }
    })));
    let background = node.engine().start_background().unwrap();
    for id in &archives {
        node.engine().pause(*id, archived()).unwrap();
    }
    until("the archives' calls", Duration::from_secs(5), || {
        hanging.load(Ordering::SeqCst) == 4
    });
    node.engine()
        .handoff_pause(moved, mutation(), handoff())
        .unwrap();
    until("the handoff's commit", AT_ONCE, || ended(&node, moved));
    assert_eq!(
        hanging.load(Ordering::SeqCst),
        4,
        "a store that hangs holds no more threads"
    );
    drop(release);
    until("the archives", Duration::from_secs(10), || {
        archives.iter().all(|id| ended(&node, *id))
    });
    background.stop();
}

#[test]
fn one_task_steps_a_sandbox_and_a_wake_meanwhile_steps_it_again() {
    let tasks = ArchiveTasks::new();
    let sandbox = sandbox(0);
    assert_eq!(
        tasks.claim(sandbox, ArchiveClass::Handoff, true),
        Claimed::Taken
    );
    // The row stays due while it is stepped: that is no work of its own.
    assert_eq!(
        tasks.claim(sandbox, ArchiveClass::Handoff, false),
        Claimed::Stepping
    );
    tasks.stepped(sandbox, false, None);
    assert!(tasks.wake.take().is_empty());
    tasks.claim(sandbox, ArchiveClass::Handoff, true);
    assert_eq!(
        tasks.claim(sandbox, ArchiveClass::Handoff, true),
        Claimed::Stepping
    );
    tasks.stepped(sandbox, false, None);
    assert_eq!(tasks.wake.take(), [sandbox].into_iter().collect());
}

#[test]
fn an_archive_that_rests_is_let_be_and_its_class_s_threads_are_bounded() {
    let tasks = ArchiveTasks::new();
    let resting = sandbox(0);
    tasks.claim(resting, ArchiveClass::Archive, false);
    tasks.stepped(resting, false, Some(Duration::from_millis(30)));
    assert_eq!(
        tasks.claim(resting, ArchiveClass::Archive, true),
        Claimed::Later
    );
    assert!(
        tasks.held().1.is_some(),
        "the loop wakes when its rest ends"
    );
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(tasks.held(), (0, None));
    for index in 1..5 {
        let sandbox = sandbox(index);
        assert_eq!(
            tasks.claim(sandbox, ArchiveClass::Archive, false),
            Claimed::Taken
        );
    }
    assert_eq!(
        tasks.claim(resting, ArchiveClass::Archive, false),
        Claimed::Later
    );
    assert_eq!(
        tasks.claim(resting, ArchiveClass::Handoff, false),
        Claimed::Taken,
        "a handoff has threads of its own"
    );
}

#[test]
fn a_kill_ends_the_archive_under_way_at_once() {
    let node = node();
    let id = node.create();
    let engine = node.engine();
    engine
        .pause_archived(
            id,
            PauseRequest {
                archived: false,
                ..archived()
            },
            Some(ArchivePlan {
                owner: ArchiveOwner::Node,
                delay_secs: 600,
            }),
        )
        .unwrap();
    let background = engine.start_background().unwrap();
    engine.kill(id, mutation()).unwrap();
    until("the archive's end", AT_ONCE, || {
        engine.archive_stage(&id).unwrap().is_none()
    });
    background.stop();
}
