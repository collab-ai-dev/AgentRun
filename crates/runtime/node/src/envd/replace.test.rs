#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{ExecutionGeneration, SandboxId};
use agentrun_node_store::NodeState;
use parking_lot::Mutex;

use super::{DueKind, RunNow, run_now};
use crate::engine::Engine;
use crate::envd::{EnvdPhase, EnvdRun};
use crate::subsystems::{DrainedHook, EnvdWatchEnd, SessionActivity};
use crate::testing::{EnvdStep, FakeDriver, FakeNode, mutation, sandbox};

fn options() -> crate::StartOptions {
    crate::StartOptions {
        start: Some(serde_json::json!({"envd": true, "user": "user"})),
        environment: BTreeMap::from([("A".to_owned(), "1".to_owned())]),
        ..crate::StartOptions::default()
    }
}

fn create(node: &FakeNode) -> SandboxId {
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), options())
        .unwrap();
    id
}

fn run_of(engine: &Engine<FakeDriver>, id: SandboxId) -> EnvdRun {
    EnvdRun::of(&engine.core.row(&id).unwrap().record).unwrap()
}

/// Serves every due of `id`, its pause cut short, until nothing is due.
fn settle(engine: &Engine<FakeDriver>, id: SandboxId) {
    for _ in 0..40 {
        if engine.core.envd.due_of(&id).is_none() {
            return;
        }
        engine.core.envd.ripen(&id);
        assert!(engine.serve_envd(Duration::from_secs(1)));
    }
    panic!("due still: {:?}", engine.core.envd.due_of(&id));
}

/// Merges `B=2` into the environment of `id`, where its state admits an update.
fn update(engine: &Engine<FakeDriver>, id: SandboxId) {
    let held = engine.environment(id).unwrap();
    let _ = engine.update_environment(
        id,
        crate::EnvironmentUpdate {
            mutation: mutation(),
            expected_epoch: held.epoch,
            expected_revision: held.revision,
            change: crate::EnvironmentChange::Patch,
            entries: BTreeMap::from([("B".to_owned(), "2".to_owned())]),
            remove: Vec::new(),
            reader_gid: None,
        },
    );
}

fn pause_and_resume(engine: &Engine<FakeDriver>, id: SandboxId, filesystem_only: bool) {
    let pause = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    if engine.pause(id, pause).is_ok() {
        engine.resume(id, mutation()).unwrap();
    }
}

/// What happens to a sandbox while a worker is in a step.
type Event = fn(&FakeNode, &Engine<FakeDriver>, SandboxId) -> Box<dyn FnOnce() + Send>;

const EVENTS: [(&str, Event); 8] = [
    ("nothing", |_, _, _| Box::new(|| ())),
    ("the daemon exits", |node, _, id| {
        let guest = Arc::clone(&node.guest);
        Box::new(move || guest.end_daemon(id))
    }),
    ("the session breaks", |node, _, id| {
        let guest = Arc::clone(&node.guest);
        Box::new(move || guest.end_watches(id, EnvdWatchEnd::Lost))
    }),
    ("the environment changes", |_, engine, id| {
        let engine = engine.clone();
        Box::new(move || update(&engine, id))
    }),
    (
        "the environment changes and the daemon exits",
        |node, engine, id| {
            let (engine, guest) = (engine.clone(), Arc::clone(&node.guest));
            Box::new(move || {
                update(&engine, id);
                guest.end_daemon(id);
            })
        },
    ),
    ("a pause and a resume", |_, engine, id| {
        let engine = engine.clone();
        Box::new(move || pause_and_resume(&engine, id, false))
    }),
    ("a pause of the disks and a boot", |_, engine, id| {
        let engine = engine.clone();
        Box::new(move || pause_and_resume(&engine, id, true))
    }),
    ("a rollback", |_, engine, id| {
        let engine = engine.clone();
        Box::new(move || {
            let request = crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            };
            if let Ok(snapshot) = engine.snapshot(id, request) {
                let request = crate::RollbackRequest {
                    mutation: mutation(),
                    artifact_id: snapshot.artifact_id,
                };
                engine.rollback(id, request).unwrap();
            }
        })
    }),
];

/// The one thing that holds of a sandbox that runs: its daemon is watched and holds the
/// credential and the variables of the guest behind an open route, or the route is closed and
/// the replacement due.
fn holds(node: &FakeNode, id: SandboxId, what: &str) {
    let engine = node.engine();
    let row = engine.core.row(&id).unwrap();
    assert_eq!(row.state, NodeState::Running, "{what}");
    let run = run_of(engine, id);
    let due = engine.core.envd.due_of(&id);
    if !run.is_ready() {
        assert!(due.is_some(), "{what}: closed for good");
        return;
    }
    let daemon = node.guest.daemons.lock().running.get(&id).cloned();
    let daemon = daemon.unwrap_or_else(|| panic!("{what}: a route to no daemon"));
    assert_eq!(run.execution, Some(daemon.execution), "{what}");
    assert_eq!(
        daemon.credential.as_deref(),
        Some(run.credential.text()),
        "{what}"
    );
    let (_, _, held) = node.guest.script.lock().environments[&id].clone();
    assert_eq!(daemon.variables, Some(held), "{what}");
    assert!(node.guest.watches_of(id) > 0, "{what}: not watched");
    assert!(
        engine.core.envd.knows(id, row.record.execution_generation),
        "{what}"
    );
    let view = engine.environment(id).unwrap();
    assert!(!view.envd_pending && !view.incomplete(), "{what}: {view:?}");
}

/// Every event in `step` of a replacement.
fn events_in(step: EnvdStep) {
    for (name, event) in EVENTS {
        // A boot over a checkpoint's disks needs disks that are laid out.
        let node = if name.ends_with("a boot") {
            FakeNode::local()
        } else {
            FakeNode::new()
        };
        let id = create(&node);
        let engine = node.engine();
        let before = run_of(engine, id);
        node.guest.end_daemon(id);
        node.guest.at(step, event(&node, engine, id));
        settle(engine, id);
        let what = format!("{name} in {step:?}");
        holds(&node, id, &what);
        let after = run_of(engine, id);
        assert!(after.is_ready() && after.epoch > before.epoch, "{what}");
        // The next end of the daemon is heard as the first was.
        node.guest.end_daemon(id);
        settle(engine, id);
        holds(&node, id, &format!("{what}, then an exit"));
        assert!(run_of(engine, id).epoch > after.epoch, "{what}");
        assert_eq!(node.guest.daemons.lock().sessions, 0, "{what}");
    }
}

#[test]
fn whatever_happens_as_a_session_opens_the_sandbox_gets_its_daemon() {
    events_in(EnvdStep::Open);
}

#[test]
fn whatever_happens_at_a_start_the_sandbox_gets_its_daemon() {
    events_in(EnvdStep::Launch);
    events_in(EnvdStep::Launched);
}

#[test]
fn whatever_happens_as_the_variables_are_read_the_sandbox_gets_its_daemon() {
    events_in(EnvdStep::Environment);
}

#[test]
fn whatever_happens_at_an_initialization_the_sandbox_gets_its_daemon() {
    events_in(EnvdStep::Initialize);
    events_in(EnvdStep::Initialized);
}

#[test]
fn whatever_happens_as_the_watch_begins_the_sandbox_gets_its_daemon() {
    events_in(EnvdStep::Watch);
}

#[test]
fn a_sandbox_killed_in_any_step_leaves_nothing_due() {
    use EnvdStep as S;
    for step in [S::Open, S::Launch, S::Environment, S::Initialized, S::Watch] {
        let node = FakeNode::new();
        let id = create(&node);
        let engine = node.engine().clone();
        node.guest.end_daemon(id);
        node.guest.at(step, move || {
            engine.kill(id, mutation()).unwrap();
        });
        settle(node.engine(), id);
        node.guest.end_watches(id, EnvdWatchEnd::Lost);
        settle(node.engine(), id);
        assert_eq!(node.engine().core.envd.held(), 0, "{step:?}");
        assert_eq!(node.guest.daemons.lock().sessions, 0, "{step:?}");
    }
}

#[test]
fn a_control_process_that_ends_in_any_step_is_followed_by_one_that_finishes() {
    use EnvdStep as S;
    for step in [
        S::Open,
        S::Launched,
        S::Environment,
        S::Initialized,
        S::Watch,
    ] {
        let mut node = FakeNode::new();
        let id = create(&node);
        let before = run_of(node.engine(), id);
        let engine = node.engine().clone();
        node.guest.end_daemon(id);
        // The ended process still runs its step to the end: it commits nothing more.
        node.guest.at(step, move || engine.halt());
        for _ in 0..3 {
            node.engine().core.envd.ripen(&id);
            node.engine().serve_envd(Duration::ZERO);
        }
        node.restart();
        settle(node.engine(), id);
        holds(&node, id, &format!("an end in {step:?}"));
        assert!(run_of(node.engine(), id).epoch > before.epoch, "{step:?}");
    }
}

#[test]
fn variables_that_change_during_a_replacement_reach_the_daemon_without_another_start() {
    let node = FakeNode::new();
    let id = create(&node);
    let engine = node.engine();
    let starts = || node.guest.script.lock().envd_launches.len();
    let before = starts();
    node.guest.end_daemon(id);
    let updating = engine.clone();
    node.guest
        .at(EnvdStep::Initialized, move || update(&updating, id));
    settle(engine, id);
    assert_eq!(starts(), before + 1);
    let held = node.guest.daemons.lock().running[&id].variables.clone();
    let both = [("A", "1"), ("B", "2")].map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(held, Some(BTreeMap::from(both)));

    // An agent that does not say what it holds keeps the route closed; the daemon stays.
    node.guest.end_daemon(id);
    let (updating, guest) = (engine.clone(), Arc::clone(&node.guest));
    node.guest.at(EnvdStep::Initialized, move || {
        update(&updating, id);
        guest.script.lock().envd_refuses.push(id);
    });
    for _ in 0..3 {
        engine.core.envd.ripen(&id);
        assert!(engine.serve_envd(Duration::from_secs(1)));
    }
    let due = engine.core.envd.due_of(&id).unwrap();
    assert!(matches!(due.kind, DueKind::Commit(_)), "{due:?}");
    assert_eq!(run_of(engine, id).phase, EnvdPhase::Closed);
    node.guest.script.lock().envd_refuses.clear();
    settle(engine, id);
    assert_eq!(starts(), before + 2);
    holds(&node, id, "a refused map");
}

#[test]
fn a_busy_sandbox_s_daemon_waits_without_a_worker_and_without_a_failure() {
    let node = FakeNode::new();
    let id = create(&node);
    let engine = node.engine();
    let generation = engine.core.row(&id).unwrap().record.execution_generation;
    let lock = engine.core.locks.try_acquire(id).unwrap();
    node.guest.end_daemon(id);
    engine.core.envd.ripen(&id);
    assert!(engine.serve_envd(Duration::from_secs(1)));
    let due = engine.core.envd.due_of(&id).unwrap();
    assert!(matches!(due.kind, DueKind::Replace), "{due:?}");
    assert_eq!(due.generation, generation);
    let wait = due.at.saturating_duration_since(std::time::Instant::now());
    assert!(wait <= Duration::from_millis(20), "{wait:?}");
    assert!(run_of(engine, id).is_ready(), "nothing was committed");
    drop(lock);
    settle(engine, id);
    holds(&node, id, "a busy sandbox");
}

#[test]
fn a_row_inside_an_operation_that_may_end_in_the_same_run_is_passing() {
    let node = FakeNode::new();
    let id = create(&node);
    let row = node.engine().core.row(&id).unwrap();
    let run = row.record.execution_generation;
    let next = ExecutionGeneration(run.0 + 1);
    let looks = |state, recorded, of, filed| {
        let mut row = (*row).clone();
        row.state = state;
        row.record.execution_generation = recorded;
        match run_now(&row, of, filed) {
            RunNow::Serves => "serves",
            RunNow::Passing => "passing",
            RunNow::Over => "over",
        }
    };
    let filed = Some(run);
    assert_eq!(looks(NodeState::Running, run, run, filed), "serves");
    assert_eq!(looks(NodeState::Running, run, run, None), "passing");
    for state in [
        NodeState::Snapshotting,
        NodeState::Forking,
        NodeState::Pausing,
    ] {
        assert_eq!(looks(state, run, run, None), "passing");
        assert_eq!(looks(state, next, run, None), "over");
    }
    // A rollback that fails before it ended the run gives it back.
    assert_eq!(looks(NodeState::RollingBack, next, run, None), "passing");
    assert_eq!(looks(NodeState::RollingBack, next, next, None), "over");
    for state in [NodeState::Paused, NodeState::Killing, NodeState::Resuming] {
        assert_eq!(looks(state, run, run, None), "over");
    }
    assert_eq!(looks(NodeState::Running, next, run, Some(next)), "over");
}

/// An owner that acknowledges a closed route only when the test says so.
#[derive(Default)]
struct Owner {
    drained: Mutex<Option<(SandboxId, u64)>>,
    stated_again: Mutex<usize>,
    hook: Mutex<Option<DrainedHook>>,
}

impl SessionActivity for Owner {
    fn has_open_session(&self, _sandbox: SandboxId) -> bool {
        false
    }

    fn last_session_close_ms(&self, _sandbox: SandboxId) -> Option<i64> {
        None
    }

    fn sdk_drained(&self, sandbox: SandboxId, epoch: u64) -> bool {
        self.drained
            .lock()
            .is_some_and(|(of, drained)| of == sandbox && drained >= epoch)
    }

    fn on_sdk_drained(&self, hook: DrainedHook) {
        *self.hook.lock() = Some(hook);
    }

    fn state_again(&self, _sandbox: SandboxId) {
        *self.stated_again.lock() += 1;
    }
}

#[test]
fn no_daemon_starts_before_the_owner_said_that_the_closed_route_is_drained() {
    let mut node = FakeNode::new();
    let owner = Arc::new(Owner::default());
    node.sessions = Some(Arc::clone(&owner) as _);
    node.restart();
    let id = create(&node);
    let engine = node.engine();
    let epoch = run_of(engine, id).epoch;
    let starts = || node.guest.script.lock().envd_launches.len();
    let before = starts();
    node.guest.end_daemon(id);
    engine.core.envd.ripen(&id);
    assert!(engine.serve_envd(Duration::from_secs(1)));
    assert_eq!(run_of(engine, id).phase, EnvdPhase::Closed);
    // However long it takes: the worker does not wait, and says the close again.
    for looks in 1..4 {
        let due = engine.core.envd.due_of(&id).unwrap();
        assert!(matches!(due.kind, DueKind::Drain { .. }), "{due:?}");
        assert!(!engine.serve_envd(Duration::ZERO), "it is not due yet");
        engine.core.envd.ripen(&id);
        assert!(engine.serve_envd(Duration::ZERO));
        assert_eq!(*owner.stated_again.lock(), looks);
    }
    assert_eq!(starts(), before);
    // Its word makes the replacement due at once.
    *owner.drained.lock() = Some((id, epoch));
    owner.hook.lock().as_ref().unwrap()(id, epoch);
    assert!(engine.serve_envd(Duration::ZERO));
    assert_eq!(starts(), before + 1);
    holds(&node, id, "a drained route");
    assert_eq!(run_of(engine, id).epoch, epoch + 1);
}

#[test]
fn a_failed_replacement_is_tried_again_under_a_launch_of_its_own() {
    let mut node = FakeNode::new();
    let id = create(&node);
    let launch = run_of(node.engine(), id).launch;
    node.guest.script.lock().envd_unread.push(id);
    node.guest.end_daemon(id);
    for _ in 0..2 {
        node.engine().core.envd.ripen(&id);
        assert!(node.engine().serve_envd(Duration::from_secs(1)));
    }
    let failed = run_of(node.engine(), id);
    assert_eq!(failed.phase, EnvdPhase::Closed);
    assert!(failed.launch > launch, "the row knows the launches it took");
    // The next process starts none of them again.
    let keys = |node: &FakeNode| -> Vec<String> {
        let script = node.guest.script.lock();
        let launches = script.envd_launches.iter();
        launches.map(|(_, key, _)| key.clone()).collect()
    };
    let before = keys(&node);
    node.restart();
    node.guest.script.lock().envd_unread.clear();
    settle(node.engine(), id);
    let after = keys(&node);
    assert!(after.len() > before.len());
    assert!(
        after[before.len()..]
            .iter()
            .all(|key| !before.contains(key))
    );
    holds(&node, id, "a failed replacement");
}
