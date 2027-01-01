#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};

use agentrun_node_store::{ExpiryAction, NodeState};
use parking_lot::Mutex;

use super::*;
use crate::clock::Clock;
use crate::entry::pause::tests::pause_of;
use crate::subsystems::{HookPoint, TemplateHooks};
use crate::testing::{FakeNode, sandbox};

/// Who opens the sessions, as a test scripts it.
struct Opener {
    /// Whether it can be asked.
    answers: AtomicBool,
    /// What it answers.
    answer: Mutex<IdleHold>,
    /// When the last session closed, once it was asked.
    closed: AtomicI64,
    asked: AtomicU32,
    /// How often it was told that the sessions may go on.
    let_go: AtomicU32,
}

impl SessionActivity for Opener {
    fn has_open_session(&self, _sandbox: SandboxId) -> bool {
        false
    }

    fn last_session_close_ms(&self, _sandbox: SandboxId) -> Option<i64> {
        let closed = self.closed.load(Ordering::SeqCst);
        (closed > 0 && self.asked.load(Ordering::SeqCst) > 0).then_some(closed)
    }

    fn answers(&self) -> bool {
        self.answers.load(Ordering::SeqCst)
    }

    fn hold_if_idle(&self, _sandbox: SandboxId, within: Duration) -> IdleHold {
        assert_eq!(within, ANSWER_WAIT);
        self.asked.fetch_add(1, Ordering::SeqCst);
        *self.answer.lock()
    }

    fn state_again(&self, _sandbox: SandboxId) {
        self.let_go.fetch_add(1, Ordering::SeqCst);
    }
}

/// A node whose sandboxes pause after a minute without a session, whose guests prepare for it, and
/// who opens its sessions.
fn node(answer: IdleHold) -> (FakeNode, Arc<Opener>) {
    let opener = Arc::new(Opener {
        answers: AtomicBool::new(true),
        answer: Mutex::new(answer),
        closed: AtomicI64::new(0),
        asked: AtomicU32::new(0),
        let_go: AtomicU32::new(0),
    });
    let hooks = TemplateHooks {
        before_checkpoint: true,
        after_restore: false,
    };
    let mut node = FakeNode::with(hooks, |settings| settings.default_idle_secs = 60);
    node.sessions = Some(Arc::clone(&opener) as _);
    node.restart();
    (node, opener)
}

fn state(node: &FakeNode, id: SandboxId) -> NodeState {
    node.engine().get(id).unwrap().state()
}

fn hooks_of(node: &FakeNode, id: SandboxId) -> Vec<HookPoint> {
    let script = node.guest.script.lock();
    let of = script.hooks.iter().filter(|(of, ..)| *of == id);
    of.map(|(_, point, _)| *point).collect()
}

#[test]
fn an_idle_pause_holds_the_new_sessions_until_its_row_says_so() {
    let (node, opener) = node(IdleHold::Held);
    let id = node.create();
    node.clock.advance(60_001);
    assert_eq!(node.engine().sweep().own_pauses, 1);
    assert_eq!(state(&node, id), NodeState::Paused);
    assert_eq!(opener.asked.load(Ordering::SeqCst), 1);
    assert_eq!(opener.let_go.load(Ordering::SeqCst), 0, "the route does");
}

#[test]
fn a_session_that_comes_while_the_guest_prepares_ends_the_idle_pause() {
    // One is open, or one opened and closed since the node last heard of any.
    for (answer, closed) in [(IdleHold::InUse, 0), (IdleHold::Held, 30_000)] {
        let (node, opener) = node(answer);
        let id = node.create();
        let closed = match closed {
            0 => 0,
            after => node.clock.now_ms() + after,
        };
        opener.closed.store(closed, Ordering::SeqCst);
        node.clock.advance(60_001);
        let report = node.engine().sweep();
        assert_eq!((report.own_pauses, report.own_pause_failures), (0, 0));
        assert_eq!(state(&node, id), NodeState::Running);
        assert!(node.engine().own_pause_retry(&id).is_none());
        // The application that prepared goes on, and so do the sessions.
        let asked = [HookPoint::BeforeCheckpoint, HookPoint::SourceResumed];
        assert_eq!(hooks_of(&node, id), asked);
        assert_eq!(opener.let_go.load(Ordering::SeqCst), 1);

        // Idle again for its whole time, it pauses.
        *opener.answer.lock() = IdleHold::Held;
        opener.closed.store(node.clock.now_ms(), Ordering::SeqCst);
        node.clock.advance(59_000);
        assert_eq!(node.engine().sweep().own_pauses, 0, "not yet");
        node.clock.advance(1_001);
        assert_eq!(node.engine().sweep().own_pauses, 1);
        assert_eq!(state(&node, id), NodeState::Paused);
    }
}

#[test]
fn without_an_answer_no_idle_sandbox_pauses_and_every_other_pause_goes_on() {
    let (node, opener) = node(IdleHold::Unanswered);
    let engine = node.engine();
    let idle = node.create();
    let mut request = node.boot_request(sandbox());
    let expiring = request.sandbox_id;
    request.lifecycle.ttl_secs = Some(60);
    request.lifecycle.on_expiry = ExpiryAction::Pause;
    engine.create(request).unwrap();
    let asked_for = node.create();
    engine.pause(asked_for, pause_of(false)).unwrap();
    assert_eq!(opener.asked.load(Ordering::SeqCst), 0);

    node.clock.advance(60_001);
    let report = engine.sweep();
    assert_eq!((report.own_pauses, report.own_pause_failures), (1, 1));
    assert_eq!(state(&node, expiring), NodeState::Paused);
    assert_eq!(state(&node, idle), NodeState::Running);
    assert_eq!(opener.asked.load(Ordering::SeqCst), 1);
    assert!(engine.own_pause_retry(&idle).is_some(), "it is tried again");
    assert_eq!(
        opener.let_go.load(Ordering::SeqCst),
        1,
        "a late answer holds"
    );

    // One that is known not to answer is not asked, and no guest prepares for nothing.
    let prepared = hooks_of(&node, idle).len();
    opener.answers.store(false, Ordering::SeqCst);
    node.clock.advance(600_000);
    let report = engine.sweep();
    assert_eq!((report.own_pauses, report.own_pause_failures), (0, 0));
    assert_eq!(hooks_of(&node, idle).len(), prepared);
    opener.answers.store(true, Ordering::SeqCst);
    *opener.answer.lock() = IdleHold::Held;
    assert_eq!(engine.sweep().own_pauses, 1);
    assert_eq!(state(&node, idle), NodeState::Paused);
}
