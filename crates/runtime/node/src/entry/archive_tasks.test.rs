#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_identity::{SandboxId, Uuid};
use agentrun_node_store::NodeState;
use parking_lot::Mutex;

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

/// A node whose commits hang until the sender it answers with is dropped, and the count of them.
fn hanging_commits() -> (FakeNode, std::sync::mpsc::Sender<()>, Arc<AtomicUsize>) {
    let node = node();
    let (release, hang) = std::sync::mpsc::channel::<()>();
    let hang = Mutex::new(hang);
    let hanging = Arc::new(AtomicUsize::new(0));
    *node.archives.on_commit.lock() = Some(OnCommit(Arc::new({
        let hanging = Arc::clone(&hanging);
        move |_| {
            hanging.fetch_add(1, Ordering::SeqCst);
            let _ = hang.lock().recv_timeout(Duration::from_secs(10));
        }
    })));
    (node, release, hanging)
}

#[test]
fn a_kill_does_not_wait_for_a_commit_under_way_and_the_late_answer_changes_nothing() {
    for moves in [false, true] {
        let (node, release, hanging) = hanging_commits();
        let id = node.create();
        let engine = node.engine();
        let background = engine.start_background().unwrap();
        if moves {
            engine.handoff_pause(id, mutation(), handoff()).unwrap();
        } else {
            engine.pause(id, archived()).unwrap();
        }
        until("the commit's call", Duration::from_secs(5), || {
            hanging.load(Ordering::SeqCst) == 1
        });
        let began = Instant::now();
        engine.kill(id, mutation()).unwrap();
        assert!(began.elapsed() < Duration::from_secs(2), "moves: {moves}");
        assert!(ended(&node, id) && !engine.holds_vm(&id));
        let row = || format!("{:?}", engine.core.row_any(&id).unwrap());
        let killed = row();
        // The store committed; the control plane hears from the kill that it may have.
        drop(release);
        until("the archive's end", Duration::from_secs(5), || {
            engine.archive_stage(&id).unwrap().is_none()
        });
        assert_eq!(row(), killed, "moves: {moves}");
        assert_eq!(hanging.load(Ordering::SeqCst), 1);
        background.stop();
    }
}

#[test]
fn a_guest_resumed_while_its_archive_commits_is_not_ended_by_the_late_answer() {
    let (node, release, hanging) = hanging_commits();
    let id = node.create();
    let engine = node.engine();
    let background = engine.start_background().unwrap();
    engine.pause(id, archived()).unwrap();
    until("the commit's call", Duration::from_secs(5), || {
        hanging.load(Ordering::SeqCst) == 1
    });
    // The resume has the attempt abandoned, which the store answers first.
    let abandoned = crate::subsystems::ArchiveAnswer::Abandoned;
    node.archives.answers.lock().push(Some(abandoned));
    let resumed = engine.resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    drop(release);
    let tasks = &engine.core.archive_tasks;
    until("the end of the step", Duration::from_secs(5), || {
        tasks.stepping().is_empty()
    });
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    assert!(engine.archive_stage(&id).unwrap().is_none());
    background.stop();
}
