#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, Instant};

use crate::subsystems::{HookPoint, TemplateHooks};
use crate::testing::{FakeNode, sandbox};

use super::*;

/// The hooks of a guest that prepares for a capture.
const PREPARES: TemplateHooks = TemplateHooks {
    before_checkpoint: true,
    after_restore: false,
};

/// A sandbox that lives for `ttl_secs` and is paused then where `pauses`.
fn expiring(node: &FakeNode, ttl_secs: u64, pauses: bool) -> SandboxId {
    let mut request = node.boot_request(sandbox());
    let id = request.sandbox_id;
    request.lifecycle.ttl_secs = Some(ttl_secs);
    request.lifecycle.idle_timeout_secs = Some(0);
    if pauses {
        request.lifecycle.on_expiry = ExpiryAction::Pause;
    }
    node.engine().create(request).unwrap();
    id
}

fn state(node: &FakeNode, id: SandboxId) -> NodeState {
    node.engine().get(id).unwrap().state()
}

fn eventually(what: &str, holds: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(30);
    while !holds() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Guests that prepare for long hold up neither the ends of the others nor the rest of the pass,
/// and no more of them prepare at once than the bound says.
#[test]
fn the_ends_of_a_pass_wait_for_no_guest_that_prepares_for_its_pause() {
    let node = FakeNode::with(PREPARES, |settings| settings.own_pauses_at_once = 2);
    let engine = node.engine();
    // The slow ones are due first.
    let paused: Vec<_> = (0..5).map(|_| expiring(&node, 60, true)).collect();
    let ended: Vec<_> = (0..5).map(|_| expiring(&node, 61, false)).collect();
    node.guest.script.lock().hook_lasts = Duration::from_millis(400);
    node.clock.advance(62_000);

    let report = engine.sweep_pass(false);
    assert_eq!((report.expired, report.own_pauses), (5, 0), "{report:?}");
    for id in &ended {
        assert_eq!(state(&node, *id), NodeState::Ended);
    }
    let running = || engine.core.own_tasks.state.lock().running.len();
    eventually("two of them prepare", || running() == 2);
    // Another pass meanwhile gives no sandbox to a second thread, and starts none beside the two.
    engine.sweep_pass(false);
    assert_eq!(engine.core.own_tasks.state.lock().threads, 2);

    eventually("each pauses", || {
        assert!(running() <= 2);
        paused
            .iter()
            .all(|id| state(&node, *id) == NodeState::Paused)
    });
    engine.core.own_tasks.wait_idle();
    let hooks = node.guest.script.lock().hooks.clone();
    let asked = |id: &SandboxId| hooks.iter().filter(|(of, ..)| of == id).count();
    assert!(paused.iter().all(|id| asked(id) == 1), "{hooks:?}");
    let told = engine.sweep_pass(false).own_pauses;
    assert_eq!(told, 5, "the next pass tells of them");
}

#[test]
fn the_own_pause_that_is_due_the_longest_comes_first() {
    let node = FakeNode::with(PREPARES, |settings| settings.own_pauses_at_once = 1);
    let late = expiring(&node, 90, true);
    let first = expiring(&node, 60, true);
    let second = expiring(&node, 75, true);
    node.clock.advance(100_000);
    assert_eq!(node.engine().sweep().own_pauses, 3);
    let hooks = node.guest.script.lock().hooks.clone();
    let order: Vec<_> = hooks
        .iter()
        .filter(|(_, point, _)| *point == HookPoint::BeforeCheckpoint)
        .map(|(id, ..)| *id)
        .collect();
    assert_eq!(order, [first, second, late]);
}

/// The queue is what the last pass found: one that was used since is let be.
#[test]
fn a_pause_that_waits_for_a_thread_is_dropped_once_it_is_not_due() {
    let tasks = OwnTasks::default();
    let due = |at_ms: i64, sandbox: SandboxId| Due {
        at_ms,
        sandbox,
        why: OwnWork::Idle,
    };
    let (one, two, three) = (sandbox(), sandbox(), sandbox());
    let threads = tasks.replace(vec![due(30, one), due(10, two), due(20, three)], 2);
    assert_eq!(threads, 2);
    assert_eq!(tasks.oldest(), Some(10));
    assert_eq!(tasks.next().unwrap().sandbox, two);
    assert!(tasks.runs(&two));
    // The next pass finds the running one due still, and one of the two others not any more.
    let threads = tasks.replace(vec![due(30, one), due(10, two)], 2);
    assert_eq!(threads, 0, "two threads have the work");
    assert_eq!(tasks.next().unwrap().sandbox, one);
    assert_eq!(tasks.oldest(), Some(10), "the one that runs counts");
    tasks.done(&two, OwnEnds::default());
    assert_eq!(tasks.oldest(), Some(30));
    tasks.done(
        &one,
        OwnEnds {
            paused: 1,
            ..OwnEnds::default()
        },
    );
    assert!(tasks.next().is_none());
    assert!(tasks.next().is_none());
    tasks.wait_idle();
    assert_eq!(tasks.take_ended().paused, 1);
    assert_eq!(tasks.take_ended(), OwnEnds::default());
    assert_eq!(tasks.oldest(), None);
}

/// The sessions that a test says are open or closed.
#[derive(Debug, Default)]
struct Sessions {
    open: AtomicBool,
    closed: AtomicI64,
}

impl crate::subsystems::SessionActivity for Sessions {
    fn has_open_session(&self, _sandbox: SandboxId) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    fn last_session_close_ms(&self, _sandbox: SandboxId) -> Option<i64> {
        Some(self.closed.load(Ordering::SeqCst)).filter(|at| *at > 0)
    }
}

/// The time from which `id` is idle, as a pass at `time` and one a millisecond earlier see it.
fn is_idle_from(node: &FakeNode, id: SandboxId, time: i64) -> bool {
    let engine = node.engine();
    let row = engine.core.row(&id).unwrap();
    engine.idle_pause_due(&row, time - 1).is_none() && engine.idle_pause_due(&row, time).is_some()
}

fn never_idle(node: &FakeNode, id: SandboxId) -> bool {
    let engine = node.engine();
    let row = engine.core.row(&id).unwrap();
    engine.idle_pause_due(&row, i64::MAX / 2).is_none()
}

#[test]
fn a_sandbox_is_idle_from_the_latest_of_its_change_its_last_session_and_the_nodes_start() {
    let sessions = Arc::new(Sessions::default());
    let mut node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.default_idle_secs = 60;
    });
    node.sessions = Some(Arc::clone(&sessions) as _);
    node.restart();
    let id = node.create();
    let changed = node.engine().core.row(&id).unwrap().updated_at_ms;
    assert!(is_idle_from(&node, id, changed + 60_000));

    sessions.closed.store(changed + 5_000, Ordering::SeqCst);
    assert!(is_idle_from(&node, id, changed + 65_000));
    // One that closed before the row changed moves nothing.
    sessions.closed.store(changed - 5_000, Ordering::SeqCst);
    assert!(is_idle_from(&node, id, changed + 60_000));

    sessions.open.store(true, Ordering::SeqCst);
    assert!(never_idle(&node, id), "a session is open");
    sessions.open.store(false, Ordering::SeqCst);

    // A process that just started heard of no session: its sandboxes count from its start.
    node.clock.advance(50_000);
    node.restart();
    let started = node.engine().core.started_ms;
    assert!(started >= changed + 50_000);
    assert!(is_idle_from(&node, id, started + 60_000));
}

#[test]
fn an_idle_time_is_the_sandboxes_own_or_the_nodes_and_none_on_a_managed_node() {
    for (managed, asked, after) in [
        (false, None, Some(60)),
        (false, Some(10), Some(10)),
        (false, Some(0), None),
        (true, None, None),
        (true, Some(10), Some(10)),
        (true, Some(0), None),
    ] {
        let node = FakeNode::with(TemplateHooks::default(), |settings| {
            settings.default_idle_secs = 60;
            settings.managed = managed;
        });
        let mut request = node.boot_request(sandbox());
        let id = request.sandbox_id;
        request.lifecycle.idle_timeout_secs = asked;
        node.engine().create(request).unwrap();
        let changed = node.engine().core.row(&id).unwrap().updated_at_ms;
        let label = format!("managed {managed}, asked {asked:?}");
        match after {
            Some(secs) => assert!(is_idle_from(&node, id, changed + secs * 1_000), "{label}"),
            None => assert!(never_idle(&node, id), "{label}"),
        }
    }
}

#[test]
fn an_idle_sandbox_whose_hook_aborts_waits_its_whole_idle_time_again() {
    let node = FakeNode::with(PREPARES, |settings| settings.default_idle_secs = 60);
    let engine = node.engine();
    let id = node.create();
    node.guest.script.lock().abort_before_checkpoint.push(id);
    node.clock.advance(60_001);
    assert_eq!(engine.sweep().own_pause_failures, 1);
    assert_eq!(state(&node, id), NodeState::Running);
    let retry = engine.own_pause_retry(&id).unwrap();
    assert_eq!(retry.next_at_ms, retry.failed_at_ms + 60_000);
    node.guest.script.lock().abort_before_checkpoint.clear();
    node.clock.advance(59_000);
    assert_eq!(engine.sweep().own_pauses, 0, "not yet");
    node.clock.advance(1_001);
    assert_eq!(engine.sweep().own_pauses, 1);
    assert_eq!(state(&node, id), NodeState::Paused);
}
