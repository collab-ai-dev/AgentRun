//! The engine's state machines against the faults of their failure tables: the driver's
//! dispositions at a start, a capture, a kill and a resize; the guest's silence and its hooks;
//! expiry, idle and own pauses; the exit watch; the agent probe; and the evidence a restart reads.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_error::{Disposition, ErrorExt, InternalCode, StatusCode};
use agentrun_identity::{BackendId, ExecutionId, SandboxId};
use agentrun_node_store::{ExpiryAction, NodeState};

use crate::subsystems::{HookPoint, TemplateHooks};
use crate::testing::{FakeFault, FakeNode, mutation, sandbox};
use crate::{
    CancelOutcome, EngineError, FenceReason, KillOutcome, Mutation, PauseRequest, ResizeRequest,
    RollbackRequest, SnapshotRequest, StartOptions,
};

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: true,
        hook_timeout_ms: None,
        archived: false,
    }
}

fn snapshot_request() -> SnapshotRequest {
    SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    }
}

/// Runs `start` on a thread of its own, and `then` once a VM of `id` lives that is not `before`.
/// Answers what both did.
fn beside<T: Send, R>(
    node: &FakeNode,
    id: SandboxId,
    before: Option<BackendId>,
    start: impl FnOnce() -> T + Send,
    then: impl FnOnce(BackendId) -> R,
) -> (T, R) {
    std::thread::scope(|scope| {
        let starting = scope.spawn(start);
        let until = Instant::now() + Duration::from_secs(10);
        let backend = loop {
            let live = node.host.live_of(id);
            match live.iter().find(|(backend, _)| Some(*backend) != before) {
                Some((backend, _)) => break *backend,
                None => assert!(Instant::now() < until, "no VM of {id} starts"),
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let answer = then(backend);
        (starting.join().unwrap(), answer)
    })
}

/// Far below every bound of a start whose guest does not answer.
const AT_ONCE: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------- the M3 slice on the fake

#[test]
fn the_slice_runs_through_a_restart() {
    let mut node = FakeNode::new();
    let id = sandbox();
    let created = node.engine().create(node.resizable_request(id)).unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    let first_execution = created.sandbox.execution_id().unwrap();

    let paused = node.engine().pause(id, pause()).unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    assert!(node.host.live_of(id).is_empty(), "a pause ends the VMM");
    // The charge the paused row gave up goes back once the VMM's exit is taken.
    let exiting_before = node.engine().ledger_view().exiting;
    node.engine().run_chores();
    assert!(node.engine().ledger_view().exiting.is_zero());
    let _ = exiting_before;

    node.restart();
    let resumed = node.engine().resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_ne!(
        resumed.execution_id().unwrap(),
        first_execution,
        "a new execution"
    );
    assert!(
        !node.guest.script.lock().seeds.is_empty(),
        "the guest took a seed"
    );

    let snapshot = node.engine().snapshot(id, snapshot_request()).unwrap();
    assert_eq!(snapshot.sandbox.state(), NodeState::Running);
    let rolled = node
        .engine()
        .rollback(
            id,
            RollbackRequest {
                mutation: mutation(),
                artifact_id: snapshot.artifact_id,
            },
        )
        .unwrap();
    assert_eq!(rolled.state(), NodeState::Running);
    assert_ne!(rolled.execution_id(), resumed.execution_id());
    assert_eq!(node.host.live_of(id).len(), 1, "the old VM ended");

    let resized = node
        .engine()
        .resize(
            id,
            ResizeRequest {
                mutation: mutation(),
                vcpus: Some(2),
                mem_mib: None,
                limits: None,
                budget: None,
            },
        )
        .unwrap();
    assert_eq!(resized.reached.vcpus(), 2);
    let backend = resized.sandbox.backend_id().unwrap();
    assert_eq!(node.host.size(backend).unwrap().vcpus(), 2);

    let killed = node.engine().kill(id, mutation()).unwrap();
    assert!(matches!(killed, KillOutcome::Ended(_)));
    assert!(node.host.live_of(id).is_empty());
    node.engine().run_chores();
    assert!(node.engine().ledger_view().committed.is_zero());
    assert_eq!(node.engine().launches_admitted(), 0);
}

// ---------------------------------------------------------------- the start's failure table

#[test]
fn a_create_whose_vmm_call_failed_settles_by_its_disposition() {
    let node = FakeNode::new();
    let engine = node.engine();

    node.host
        .inject(FakeFault::CreateFails(Disposition::NotApplied));
    let id = sandbox();
    let error = engine.create(node.boot_request(id)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(
        matches!(engine.get(id), Err(EngineError::NotFound { .. })),
        "unwound"
    );

    node.host.inject(FakeFault::CreateFails(Disposition::Gone));
    let id = sandbox();
    let error = engine.create(node.boot_request(id)).unwrap_err();
    assert!(
        matches!(error, EngineError::Ambiguous { create: true, .. }),
        "{error}"
    );
    assert!(engine.get(id).is_err());

    node.host
        .inject(FakeFault::CreateFails(Disposition::Indeterminate));
    let id = sandbox();
    engine.create(node.boot_request(id)).unwrap_err();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Quarantined);
    assert_eq!(node.host.live_of(id).len(), 1, "the VMM survived");
    // Quarantine has one exit: a kill, which finds the VMM by its claim.
    engine.kill(id, mutation()).unwrap();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended);
    assert!(node.host.live_of(id).is_empty());
    engine.run_chores();
    assert!(engine.ledger_view().committed.is_zero());
}

#[test]
fn a_silent_guest_fails_its_create_and_its_vm_is_killed() {
    let node = FakeNode::new();
    let engine = node.engine();
    node.host.inject(FakeFault::GuestSilent);
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.budget = Duration::from_millis(100);
    let error = engine.create(request).unwrap_err();
    assert!(
        matches!(error, EngineError::BudgetExhausted { .. }),
        "the budget ran out first: {error}"
    );
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended);
    assert!(node.host.live_of(id).is_empty());
}

/// A guest that is gone will not answer: its create ends then, and not with its budget. A guest
/// that ended itself is the template's fault; a VMM that was killed is the host's, and another
/// node may take the create.
#[test]
fn a_create_whose_vmm_exits_before_the_guest_answers_ends_at_once() {
    for guest_ends in [true, false] {
        let node = FakeNode::new();
        let engine = node.engine().clone();
        node.host.inject(FakeFault::GuestSilent);
        let id = sandbox();
        let mut request = node.boot_request(id);
        request.budget = Duration::from_secs(600);
        let creating = std::thread::spawn({
            let engine = engine.clone();
            move || engine.create(request)
        });
        let backend = loop {
            match node.host.live_of(id).first() {
                Some((backend, _)) => break *backend,
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        };
        match guest_ends {
            true => node.host.end_guest(backend),
            false => node.host.crash(backend, false),
        }
        let error = creating.join().unwrap().unwrap_err();
        let code = match guest_ends {
            true => agentrun_error::InternalCode::GuestNotReady,
            false => agentrun_error::InternalCode::VmmFailed,
        };
        assert_eq!(
            agentrun_error::ErrorExt::status_code(&error),
            agentrun_error::StatusCode::Internal(code),
            "{error}"
        );
        assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended);
        engine.run_chores();
        assert!(engine.ledger_view().committed.is_zero());
    }
}

#[test]
fn a_kill_cancels_a_running_create() {
    let node = FakeNode::new();
    let engine = node.engine().clone();
    node.host.inject(FakeFault::GuestSilent);
    let id = sandbox();
    let request = node.boot_request(id);
    let creating = std::thread::spawn({
        let engine = engine.clone();
        move || engine.create(request)
    });
    while node.host.live_of(id).is_empty() {
        std::thread::sleep(Duration::from_millis(1));
    }
    let killed = engine.kill(id, mutation()).unwrap();
    assert!(matches!(killed, KillOutcome::Ended(_)));
    let created = creating.join().unwrap();
    assert!(
        matches!(created, Err(EngineError::Cancelled { .. })),
        "{created:?}"
    );
    assert!(node.host.live_of(id).is_empty());
}

#[test]
fn a_create_replays_and_refuses_another_request_under_its_id() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = sandbox();
    let request = node.boot_request(id);
    engine.create(request.clone()).unwrap();
    let replay = engine.create(request.clone()).unwrap();
    assert!(replay.replayed);
    let mut other = request;
    other.digest = agentrun_identity::SemanticDigest::of_bytes(b"other");
    assert!(engine.create(other).is_err());
}

#[test]
fn a_create_for_another_incarnation_or_past_its_not_after_is_refused() {
    let node = FakeNode::new();
    let engine = node.engine();
    let mut request = node.boot_request(sandbox());
    request.target_instance = Some(agentrun_identity::InstanceId::from_uuid(
        agentrun_identity::Uuid::now_v7(),
    ));
    assert!(matches!(
        engine.create(request),
        Err(EngineError::StaleInstance { .. })
    ));
    let mut late = node.boot_request(sandbox());
    late.not_after_ms = Some(crate::testing::START_MS - 1);
    assert!(engine.create(late).unwrap_err().refusal().is_some());
}

#[test]
fn a_full_ledger_refuses_a_start_as_retryable_capacity() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.ceiling = agentrun_launch::Charge::new(1, 1_000_000, 10_000_000, 100_000_000, 0);
    });
    let engine = node.engine();
    node.create();
    let error = engine.create(node.boot_request(sandbox())).unwrap_err();
    let refusal = error.refusal().unwrap();
    assert_eq!(
        refusal.code(),
        agentrun_launch::RefusalCode::CapacityUnavailable
    );
    assert!(agentrun_error::ErrorExt::is_retryable(&error));
}

// ---------------------------------------------------------------- the capture failure table

#[test]
fn a_pause_whose_capture_failed_settles_by_its_disposition() {
    let node = FakeNode::new();
    let engine = node.engine();

    let id = node.create();
    node.host
        .inject(FakeFault::CaptureFails(Disposition::NotApplied));
    engine.pause(id, pause()).unwrap_err();
    let row = engine.get(id).unwrap();
    assert_eq!(
        row.state(),
        NodeState::Running,
        "not applied: the guest runs on"
    );
    assert!(row.backend_id().is_some());
    engine.pause(id, pause()).unwrap();

    let id = node.create();
    node.host.inject(FakeFault::CaptureFails(Disposition::Gone));
    engine.pause(id, pause()).unwrap_err();
    let row = engine.get(id).unwrap();
    assert_eq!(row.state(), NodeState::Quarantined);
    assert!(row.backend_id().is_none(), "gone: the backend is cleared");
    engine.kill(id, mutation()).unwrap();

    let id = node.create();
    node.host
        .inject(FakeFault::CaptureFails(Disposition::Indeterminate));
    engine.pause(id, pause()).unwrap_err();
    let row = engine.get(id).unwrap();
    assert_eq!(row.state(), NodeState::Quarantined);
    assert!(row.backend_id().is_some(), "in doubt: the backend is kept");
    engine.kill(id, mutation()).unwrap();
    assert!(node.host.live_of(id).is_empty());
}

#[test]
fn a_snapshot_whose_capture_failed_leaves_the_guest_running() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    node.host
        .inject(FakeFault::CaptureFails(Disposition::StillRunning));
    engine.snapshot(id, snapshot_request()).unwrap_err();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    let sealed = engine.snapshot(id, snapshot_request()).unwrap();
    assert_eq!(sealed.sandbox.state(), NodeState::Running);
}

#[test]
fn a_before_checkpoint_hook_that_aborts_fails_the_pause_and_the_guest_runs_on() {
    let node = FakeNode::with(
        TemplateHooks {
            before_checkpoint: true,
            after_restore: true,
        },
        |_| {},
    );
    let engine = node.engine();
    let id = node.create();
    node.guest.script.lock().abort_before_checkpoint.push(id);
    let error = engine.pause(id, pause()).unwrap_err();
    assert!(matches!(error, EngineError::HookAborted { .. }), "{error}");
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    node.heard(id);
    let hooks = node.guest.script.lock().hooks.clone();
    assert!(
        hooks
            .iter()
            .any(|(s, p, _)| *s == id && *p == HookPoint::SourceResumed)
    );
    node.guest.script.lock().abort_before_checkpoint.clear();
    engine.pause(id, pause()).unwrap();
    engine.resume(id, mutation()).unwrap();
    let hooks = node.guest.script.lock().hooks.clone();
    assert!(
        hooks
            .iter()
            .any(|(s, p, _)| *s == id && *p == HookPoint::AfterRestore)
    );
}

/// A guest that prepared for a checkpoint keeps its application closed until it is told that it
/// runs on: once, by whichever capture came to nothing, and never where its VM may not run.
#[test]
fn a_guest_that_prepared_for_a_capture_that_failed_is_told_that_it_runs_on() {
    let hooks = TemplateHooks {
        before_checkpoint: true,
        after_restore: true,
    };
    let node = FakeNode::with(hooks, |_| {});
    let engine = node.engine();
    let cases = [
        (Disposition::NotApplied, 1),
        (Disposition::StillRunning, 1),
        (Disposition::Gone, 0),
        (Disposition::Indeterminate, 0),
    ];
    for pauses in [false, true] {
        for (disposition, told) in cases {
            let id = node.create();
            node.host.inject(FakeFault::CaptureFails(disposition));
            let mutation = mutation();
            let operation = mutation.operation_id;
            let failed = match pauses {
                true => engine
                    .pause(
                        id,
                        PauseRequest {
                            mutation,
                            ..pause()
                        },
                    )
                    .map(|_| ()),
                false => {
                    let request = SnapshotRequest {
                        mutation,
                        ..snapshot_request()
                    };
                    engine.snapshot(id, request).map(|_| ())
                }
            };
            failed.unwrap_err();
            node.heard(id);
            let hooks = node.guest.script.lock().hooks.clone();
            let keys: Vec<_> = (hooks.iter())
                .filter(|(of, ..)| *of == id)
                .map(|(_, _, key)| key.clone())
                .collect();
            let mut expected = vec![format!("{operation}:before_checkpoint")];
            expected.extend((0..told).map(|_| format!("{operation}:source_resumed")));
            assert_eq!(keys, expected, "{disposition:?}, pauses: {pauses}");
            engine.kill(id, crate::testing::mutation()).unwrap();
        }
    }
}

fn both_hooks() -> FakeNode {
    let hooks = TemplateHooks {
        before_checkpoint: true,
        after_restore: true,
    };
    FakeNode::with(hooks, |_| {})
}

/// The keys of the hooks that the guest of `id` ran, in order.
fn hook_keys(node: &FakeNode, id: agentrun_identity::SandboxId) -> Vec<String> {
    let script = node.guest.script.lock();
    let of = script.hooks.iter().filter(|(of, ..)| *of == id);
    of.map(|(_, _, key)| key.clone()).collect()
}

/// An application may take a while to go on. Whoever asked for the snapshot has it meanwhile, and
/// other calls have the sandbox.
#[test]
fn nobody_waits_for_a_guest_that_takes_its_state_back_but_the_next_capture() {
    let node = both_hooks();
    let engine = node.engine();
    let id = node.create();
    let while_ = Duration::from_secs(2);
    node.guest.script.lock().going_on_lasts = while_;
    let began = std::time::Instant::now();
    let (first, second) = (snapshot_request(), snapshot_request());
    let operations = [first.mutation.operation_id, second.mutation.operation_id];
    engine.snapshot(id, first).unwrap();
    assert!(!engine.core.locks.is_held(&id));
    assert!(began.elapsed() < while_, "{:?}", began.elapsed());
    node.guest.script.lock().going_on_lasts = Duration::ZERO;
    engine.snapshot(id, second).unwrap();
    node.heard(id);
    let keys: Vec<_> = (operations.iter())
        .flat_map(|of| {
            [
                format!("{of}:before_checkpoint"),
                format!("{of}:source_resumed"),
            ]
        })
        .collect();
    assert_eq!(
        hook_keys(&node, id),
        keys,
        "each told before the next prepares"
    );
}

/// The journal says what a capture came to that its guest refused, under the code of an
/// application's own failure: a repeat is answered so, and asks the guest nothing.
#[test]
fn a_capture_that_its_hook_aborts_ends_as_the_failure_of_the_application() {
    let node = both_hooks();
    let engine = node.engine();
    let id = node.create();
    node.guest.script.lock().abort_before_checkpoint.push(id);
    for pauses in [false, true] {
        let mutation = mutation();
        let ask = || match pauses {
            true => {
                let request = PauseRequest {
                    mutation,
                    ..pause()
                };
                engine.pause(id, request).map(|_| ())
            }
            false => {
                let request = SnapshotRequest {
                    mutation,
                    ..snapshot_request()
                };
                engine.snapshot(id, request).map(|_| ())
            }
        };
        for again in [false, true] {
            let error = ask().unwrap_err();
            let code = StatusCode::Internal(InternalCode::StartFailed);
            assert_eq!(
                error.status_code(),
                code,
                "pauses {pauses}, again {again}: {error}"
            );
            assert!(!error.is_retryable(), "{error}");
            assert_eq!(
                matches!(error, EngineError::Recorded { .. }),
                again,
                "{error}"
            );
        }
        node.heard(id);
        assert_eq!(hook_keys(&node, id).len(), 2, "asked once, and told");
        node.guest.script.lock().hooks.clear();
    }
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
}

/// The guest's hook is asked before the row says that the sandbox pauses: what fails between the
/// two ends the operation, which a later start of the process would run otherwise.
#[test]
fn a_pause_that_fails_before_it_stops_its_guest_ends_its_operation() {
    let node = both_hooks();
    let engine = node.engine();
    let id = node.create();
    let backend = engine.get(id).unwrap().backend_id();
    let store = engine.store().shard_for(&id).path().to_path_buf();
    let refuse = "CREATE TRIGGER no_pausing BEFORE UPDATE ON sandboxes WHEN NEW.state = 'pausing'
                  BEGIN SELECT RAISE(ABORT, 'refused'); END;";
    agentrun_node_store::testkit::run_beside(&store, refuse).unwrap();
    let mutation = mutation();
    let ask = || PauseRequest {
        mutation,
        ..pause()
    };
    engine.pause(id, ask()).unwrap_err();
    let row = engine.get(id).unwrap();
    assert_eq!(
        (row.state(), row.backend_id()),
        (NodeState::Running, backend)
    );
    let operation = engine.core.operation(&id, &mutation.operation_id).unwrap();
    assert!(!operation.unwrap().in_flight());
    let again = engine.pause(id, ask()).unwrap_err();
    assert!(matches!(again, EngineError::Recorded { .. }), "{again}");
    node.heard(id);
    let of = mutation.operation_id;
    let keys = [
        format!("{of}:before_checkpoint"),
        format!("{of}:source_resumed"),
    ];
    assert_eq!(hook_keys(&node, id), keys);
    // Nothing of it stands in the way of the next one.
    agentrun_node_store::testkit::run_beside(&store, "DROP TRIGGER no_pausing;").unwrap();
    engine.pause(id, pause()).unwrap();
}

/// A hook may run for minutes. The guest is measured and probed meanwhile, as at any time.
#[test]
fn the_node_holds_the_vm_while_its_guest_prepares_for_a_pause() {
    let node = both_hooks();
    let engine = node.engine();
    let id = node.create();
    let filed = engine.core.live.filed(&id);
    assert!(filed.is_some());
    node.guest.script.lock().hook_lasts = Duration::from_secs(1);
    std::thread::scope(|scope| {
        let paused = scope.spawn(|| engine.pause(id, pause()).unwrap());
        while !engine.core.locks.is_held(&id) {
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(engine.core.live.filed(&id), filed);
        assert_eq!(paused.join().unwrap().state(), NodeState::Paused);
    });
}

/// The process may die at any point of a snapshot. Its guest goes on by itself, and an
/// application that prepared is told so last, once the next process has it.
#[test]
fn an_application_that_prepared_is_told_that_it_runs_on_wherever_the_process_died() {
    use crate::kp::{Crash, hook};
    let points = {
        let node = both_hooks();
        let id = node.create();
        let seen = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = std::rc::Rc::clone(&seen);
        hook::arm(move |_, _| {
            count.set(count.get() + 1);
            false
        });
        node.engine().snapshot(id, snapshot_request()).unwrap();
        hook::disarm();
        seen.get()
    };
    let mut prepared = 0;
    // The last point lies behind the end of the operation, and nothing tells of it then.
    for index in 1..points {
        let mut node = both_hooks();
        let id = node.create();
        let request = snapshot_request();
        let mut seen = 0;
        hook::arm(move |_, _| {
            seen += 1;
            seen == index
        });
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            node.engine().snapshot(id, request).map(|_| ())
        }));
        hook::disarm();
        let payload = outcome.expect_err("the process dies in the snapshot");
        assert!(payload.downcast_ref::<Crash>().is_some());
        node.restart();
        node.engine().run_chores();
        node.heard(id);
        let label = format!("died at point {index} of {points}");
        assert_eq!(
            node.engine().get(id).unwrap().state(),
            NodeState::Running,
            "{label}"
        );
        let keys = hook_keys(&node, id);
        let Some(last) = keys.last() else {
            continue;
        };
        prepared += 1;
        assert!(last.ends_with(":source_resumed"), "{label}: {keys:?}");
        let told = keys.iter().filter(|key| key.ends_with(":source_resumed"));
        assert_eq!(told.count(), 1, "{label}: {keys:?}");
    }
    assert!(prepared >= 3, "{prepared} of {points}");
}

/// What a checkpoint says of hooks may be a guess, as of one that another node made: the guest
/// says what it holds, and one that holds none is never asked.
#[test]
fn a_restored_guest_says_which_hooks_it_holds() {
    use agentrun_guest_wire::operations::HookPoints;
    for (before, after) in [(false, false), (false, true), (true, false)] {
        let label = format!("before {before}, after {after}");
        let node = both_hooks();
        let engine = node.engine();
        let id = node.create();
        engine.pause(id, pause()).unwrap();
        node.guest.script.lock().says_hooks = Some(HookPoints {
            before_checkpoint: Some(before),
            after_restore: Some(after),
        });
        node.guest.script.lock().hooks.clear();
        engine.resume(id, mutation()).unwrap();
        assert_eq!(hook_keys(&node, id).len(), usize::from(after), "{label}");
        let row = engine.core.row(&id).unwrap();
        assert_eq!(row.record.before_checkpoint, before, "{label}");
        assert_eq!(row.record.after_restore, after, "{label}");
        node.guest.script.lock().hooks.clear();
        engine.snapshot(id, snapshot_request()).unwrap();
        node.heard(id);
        assert_eq!(
            hook_keys(&node, id).len(),
            2 * usize::from(before),
            "{label}"
        );
    }
}

// ---------------------------------------------------------------- kill, resume and resize

#[test]
fn a_kill_that_waits_for_a_capture_makes_it_hurry() {
    let node = FakeNode::new();
    let engine = node.engine();
    for pauses in [false, true] {
        let id = node.create();
        let ends = &node.assembly.seals_until_hurried;
        ends.store(true, Ordering::SeqCst);
        std::thread::scope(|scope| {
            let capture = scope.spawn(|| match pauses {
                true => engine.pause(id, pause()).map(|_| ()),
                false => engine.snapshot(id, snapshot_request()).map(|_| ()),
            });
            while !engine.core.locks.is_held(&id) {
                std::thread::yield_now();
            }
            let killed = engine.kill(id, mutation()).unwrap();
            assert!(matches!(killed, KillOutcome::Ended(_)));
            capture.join().unwrap().unwrap();
        });
        assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended);
        assert!(node.assembly.hurries.lock().is_empty());
        ends.store(false, Ordering::SeqCst);
    }
}

#[test]
fn a_kill_waits_for_no_hook_of_the_guest() {
    let hooks = TemplateHooks {
        before_checkpoint: true,
        after_restore: true,
    };
    let node = FakeNode::with(hooks, |_| {});
    let engine = node.engine();
    let endless = Duration::from_secs(20);
    for pauses in [false, true] {
        let id = node.create();
        node.guest.script.lock().hook_lasts = endless;
        let began = std::time::Instant::now();
        std::thread::scope(|scope| {
            let capture = scope.spawn(|| match pauses {
                true => engine.pause(id, pause()).map(|_| ()),
                false => engine.snapshot(id, snapshot_request()).map(|_| ()),
            });
            while !engine.core.locks.is_held(&id) {
                std::thread::yield_now();
            }
            let killed = engine.kill(id, mutation()).unwrap();
            assert!(matches!(killed, KillOutcome::Ended(_)));
            let error = capture.join().unwrap().unwrap_err();
            assert!(matches!(error, EngineError::Conflict { .. }), "{error}");
        });
        assert!(began.elapsed() < endless / 2, "{:?}", began.elapsed());
        assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended);
        node.guest.script.lock().hook_lasts = Duration::ZERO;
    }
}

#[test]
fn a_kill_ends_each_start_of_a_sandbox_whose_guest_does_not_answer() {
    let node = FakeNode::local();
    let engine = node.engine();
    for case in ["resume", "cold boot", "rollback"] {
        let id = node.create();
        let artifact_id = (engine.snapshot(id, snapshot_request()).unwrap()).artifact_id;
        let before = engine.get(id).unwrap().backend_id();
        if case != "rollback" {
            let disks = PauseRequest {
                filesystem_only: case == "cold boot",
                ..pause()
            };
            engine.pause(id, disks).unwrap();
            engine.run_chores();
        }
        node.host.inject(FakeFault::GuestSilent);
        let began = Instant::now();
        let start = || match case {
            "rollback" => {
                let mutation = mutation();
                engine.rollback(
                    id,
                    RollbackRequest {
                        mutation,
                        artifact_id,
                    },
                )
            }
            _ => engine.resume(id, mutation()),
        };
        let (started, killed) = beside(&node, id, before, start, |_| engine.kill(id, mutation()));
        assert!(began.elapsed() < AT_ONCE, "{case}: {:?}", began.elapsed());
        assert!(
            matches!(killed, Ok(KillOutcome::Ended(_))),
            "{case}: {killed:?}"
        );
        assert!(
            matches!(started, Err(EngineError::Cancelled { .. })),
            "{case}: {started:?}"
        );
        assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended, "{case}");
        assert!(node.host.live_of(id).is_empty(), "{case}");
    }
    engine.run_chores();
    assert!(engine.ledger_view().committed.is_zero());
}

#[test]
fn a_kill_of_another_run_and_a_late_cancel_of_the_create_end_no_resume() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    engine.pause(id, pause()).unwrap();
    node.host.inject(FakeFault::GuestSilent);
    let another = Mutation {
        run: Some(ExecutionId::new_v7()),
        ..mutation()
    };
    let start = || engine.resume(id, mutation());
    let (resumed, (killed, cancelled)) = beside(&node, id, None, start, |backend| {
        std::thread::scope(|scope| {
            let killing = scope.spawn(|| engine.kill(id, another));
            let cancelling = scope.spawn(|| engine.cancel_create(id, None));
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(node.host.live_of(id).len(), 1, "the resume goes on");
            node.host.set_silent(backend, false);
            (killing.join().unwrap(), cancelling.join().unwrap())
        })
    });
    assert_eq!(resumed.unwrap().state(), NodeState::Running);
    assert!(killed.is_err(), "{killed:?}");
    assert!(
        matches!(cancelled, Ok(CancelOutcome::Ready(_))),
        "{cancelled:?}"
    );
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
}

#[test]
fn a_kill_ends_a_create_whose_application_does_not_get_ready() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = sandbox();
    node.guest.script.lock().never_ready.push("server".into());
    let options = StartOptions {
        start: Some(serde_json::json!({
            "argv": ["server"],
            "readiness": {
                "probe": {"kind": "tcp", "port": 80},
                "period_ms": 10,
                "timeout_secs": 60,
            },
        })),
        ..StartOptions::default()
    };
    let mut request = node.boot_request(id);
    request.budget = Duration::from_secs(60);
    let began = Instant::now();
    let start = || engine.create_with_options(request, options);
    let (created, killed) = beside(&node, id, None, start, |_| {
        let until = Instant::now() + AT_ONCE;
        while node.guest.script.lock().probes == 0 {
            assert!(Instant::now() < until, "the application is asked");
            std::thread::sleep(Duration::from_millis(1));
        }
        engine.kill(id, mutation())
    });
    assert!(began.elapsed() < AT_ONCE * 2, "{:?}", began.elapsed());
    assert!(matches!(killed, Ok(KillOutcome::Ended(_))), "{killed:?}");
    assert!(
        matches!(created, Err(EngineError::Cancelled { .. })),
        "{created:?}"
    );
    assert!(node.host.live_of(id).is_empty());
}

/// Nobody answers the readiness check of an application whose VMM ended: the start of it does so
/// then, and not with the application's timeout, and says whose fault that is. A boot over the
/// disks of a pause waits the same way.
#[test]
fn a_start_whose_vmm_ends_before_its_application_is_ready_ends_at_once() {
    for (guest_ends, again) in [(true, false), (false, false), (false, true)] {
        let node = FakeNode::local();
        let engine = node.engine();
        let id = sandbox();
        let request = node.boot_request(id);
        let options = StartOptions {
            start: Some(serde_json::json!({
                "argv": ["server"],
                "readiness": {
                    "probe": {"kind": "tcp", "port": 80},
                    "period_ms": 10,
                    "timeout_secs": 50,
                },
            })),
            ..StartOptions::default()
        };
        if again {
            engine
                .create_with_options(request.clone(), options.clone())
                .unwrap();
            let of_disks = PauseRequest {
                filesystem_only: true,
                drop_page_cache: false,
                ..pause()
            };
            engine.pause(id, of_disks).unwrap();
            engine.run_chores();
        }
        let asked = {
            let mut script = node.guest.script.lock();
            script.never_ready.push("server".into());
            script.probes
        };
        let start = || match again {
            false => engine.create_with_options(request, options).map(drop),
            true => engine.resume(id, mutation()).map(drop),
        };
        let (started, ended) = beside(&node, id, None, start, |backend| {
            let until = Instant::now() + AT_ONCE;
            while node.guest.script.lock().probes == asked {
                assert!(Instant::now() < until, "the application is asked");
                std::thread::sleep(Duration::from_millis(1));
            }
            match guest_ends {
                true => node.host.end_guest(backend),
                false => node.host.crash(backend, false),
            }
            Instant::now()
        });
        assert!(ended.elapsed() < AT_ONCE, "{:?}", ended.elapsed());
        let error = started.unwrap_err();
        let code = match guest_ends {
            true => InternalCode::GuestNotReady,
            false => InternalCode::VmmFailed,
        };
        assert_eq!(error.status_code(), StatusCode::Internal(code), "{error}");
        let state = match again {
            false => NodeState::Ended,
            true => NodeState::Paused,
        };
        assert_eq!(engine.get(id).unwrap().state(), state);
        assert!(node.host.live_of(id).is_empty());
    }
}

/// The process stops while a guest it restores is silent. It waits for no bound of the guest, and
/// the sandbox runs again with the next process: its stop is no failure of the restore.
#[test]
fn a_stop_ends_a_restore_at_once_and_the_next_process_restores_it_again() {
    for rolls_back in [false, true] {
        let mut node = FakeNode::new();
        let id = node.create();
        let artifact_id = {
            let snapshot = node.engine().snapshot(id, snapshot_request());
            snapshot.unwrap().artifact_id
        };
        let before = node.engine().get(id).unwrap().backend_id();
        if !rolls_back {
            node.engine().pause(id, pause()).unwrap();
        }
        node.host.inject(FakeFault::GuestSilent);
        let began = Instant::now();
        let engine = node.engine().clone();
        let start = || match rolls_back {
            true => {
                let mutation = mutation();
                engine.rollback(
                    id,
                    RollbackRequest {
                        mutation,
                        artifact_id,
                    },
                )
            }
            false => engine.resume(id, mutation()),
        };
        let (started, _) = beside(&node, id, before, start, |_| {
            engine.halt_and_drain(Instant::now() + AT_ONCE)
        });
        assert!(began.elapsed() < AT_ONCE, "{:?}", began.elapsed());
        assert!(
            matches!(started, Err(EngineError::Cancelled { .. })),
            "{started:?}"
        );
        assert!(node.host.live_of(id).is_empty(), "its VM ended with it");
        drop(engine);
        node.restart();
        let row = node.engine().get(id).unwrap();
        assert_eq!(row.state(), NodeState::Running, "rolls back: {rolls_back}");
        assert_eq!(node.host.live_of(id).len(), 1);
    }
}

#[test]
fn a_kill_that_cannot_stop_the_vm_leaves_a_healthy_run_running() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    node.host.inject(FakeFault::KillSurvives);
    assert!(engine.kill(id, mutation()).is_err());
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    engine.kill(id, mutation()).unwrap();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended);
    let again = engine.kill(id, mutation()).unwrap_err();
    assert!(matches!(again, EngineError::Ended { .. }));
}

#[test]
fn a_kill_whose_vmm_outlives_its_sigkill_ends_the_run_and_keeps_the_charge_until_the_exit() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.kill_exit_bound = Duration::from_millis(20);
    });
    let engine = node.engine();
    let id = node.create();
    let backend = engine.get(id).unwrap().backend_id().unwrap();
    node.host.inject(FakeFault::KillOutlived);
    let ended = match engine.kill(id, mutation()).unwrap() {
        KillOutcome::Ended(view) => view,
        other => panic!("{other:?}"),
    };
    assert_eq!(ended.state(), NodeState::Ended);
    assert!(
        node.host.live().contains(&backend),
        "the VMM outlives its kill"
    );
    engine.run_chores();
    assert!(
        !engine.ledger_view().exiting.is_zero(),
        "the charge goes back before the VMM's exit"
    );
    assert!(
        node.network.exited.lock().is_empty(),
        "the network hears of no exit before the VMM's"
    );
    node.host.crash(backend, false);
    engine.run_chores();
    let launched = node.network.launched.lock().clone();
    assert_eq!(launched.len(), 1);
    assert_eq!((launched[0].0, launched[0].2), (id, backend));
    assert_eq!(
        *node.network.exited.lock(),
        launched,
        "the network hears of the exit of the VMM it was told launched"
    );
    assert!(engine.ledger_view().exiting.is_zero());
    assert!(engine.ledger_view().committed.is_zero());
    assert!(
        engine.launches_held().is_empty(),
        "the launch is released at the exit"
    );
}

#[test]
fn a_resumed_guest_takes_sessions_again() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    engine.pause(id, pause()).unwrap();
    engine.resume(id, mutation()).unwrap();
    assert!(
        !node.network.held.lock().contains(&id),
        "the resumed run's data plane stays held"
    );
}

#[test]
fn a_resume_whose_restore_failed_stays_paused_or_is_quarantined() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    engine.pause(id, pause()).unwrap();
    node.host
        .inject(FakeFault::RestoreFails(Disposition::NotApplied));
    engine.resume(id, mutation()).unwrap_err();
    let row = engine.get(id).unwrap();
    assert_eq!(
        row.state(),
        NodeState::Paused,
        "proven: back to its checkpoint"
    );
    assert!(
        row.checkpoint().is_some(),
        "a failed resume keeps its checkpoint"
    );
    engine.resume(id, mutation()).unwrap();

    let id = node.create();
    engine.pause(id, pause()).unwrap();
    node.host
        .inject(FakeFault::RestoreFails(Disposition::Indeterminate));
    engine.resume(id, mutation()).unwrap_err();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Quarantined);
}

#[test]
fn a_grow_that_did_not_apply_gives_its_charge_back() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create_resizable();
    let before = engine.ledger_view().committed;
    node.host
        .inject(FakeFault::ResizeFails(Disposition::NotApplied));
    let grow = ResizeRequest {
        mutation: mutation(),
        vcpus: Some(4),
        mem_mib: None,
        limits: None,
        budget: None,
    };
    engine.resize(id, grow).unwrap_err();
    assert_eq!(engine.ledger_view().committed, before);
    assert_eq!(engine.get(id).unwrap().size().vcpus(), 1);
    // A grow in doubt keeps the larger charge; the same request runs again.
    node.host
        .inject(FakeFault::ResizeFails(Disposition::Indeterminate));
    engine.resize(id, grow).unwrap_err();
    assert_eq!(engine.get(id).unwrap().size().vcpus(), 4);
    let done = engine.resize(id, grow).unwrap();
    assert_eq!(done.reached.vcpus(), 4);
    let replay = engine.resize(id, grow).unwrap();
    assert_eq!(replay.reached.vcpus(), 4);
}

#[test]
fn a_resize_outside_the_boot_shape_or_mixed_is_refused() {
    let node = FakeNode::new();
    let engine = node.engine();
    let fixed = node.create();
    let resize = |vcpus, mem_mib| ResizeRequest {
        mutation: mutation(),
        vcpus,
        mem_mib,
        limits: None,
        budget: None,
    };
    assert!(matches!(
        engine.resize(fixed, resize(Some(1), None)),
        Err(EngineError::Unsupported { .. })
    ));
    let resizable = node.create_resizable();
    assert!(engine.resize(resizable, resize(Some(8), None)).is_err());
    engine.resize(resizable, resize(Some(3), None)).unwrap();
    assert!(matches!(
        engine.resize(resizable, resize(Some(2), Some(2_048 + 128))),
        Err(EngineError::InvalidRequest { .. })
    ));
}

#[test]
fn a_smaller_memory_of_a_boot_that_only_grows_is_a_conflict() {
    let node = FakeNode::new();
    let engine = node.engine();
    let resize = |mem_mib| ResizeRequest {
        mutation: mutation(),
        vcpus: None,
        mem_mib: Some(mem_mib),
        limits: None,
        budget: None,
    };
    let sandbox = sandbox();
    let mut request = node.resizable_request(sandbox);
    request.mem_resize =
        Some(agentrun_domain::MemResize::new(agentrun_domain::MemResizeMode::Grow, 4_096).unwrap());
    engine.create(request).unwrap();
    engine.resize(sandbox, resize(2_048 + 256)).unwrap();
    // Back to a size its shape holds, and below its boot memory: both are the same conflict,
    // since the way down is a pause of the filesystem alone and a resume at the size.
    for smaller in [2_048 + 128, 2_048, 1_024] {
        assert!(
            matches!(
                engine.resize(sandbox, resize(smaller)),
                Err(EngineError::Conflict { .. })
            ),
            "{smaller} MiB"
        );
    }
    assert_eq!(engine.get(sandbox).unwrap().size().mem_mib(), 2_048 + 256);
    // A boot that grows and shrinks takes the same sizes down to its boot memory.
    let movable = node.create_resizable();
    engine.resize(movable, resize(2_048 + 256)).unwrap();
    assert_eq!(
        engine
            .resize(movable, resize(2_048))
            .unwrap()
            .reached
            .mem_mib(),
        2_048
    );
    assert!(matches!(
        engine.resize(movable, resize(1_024)),
        Err(EngineError::Unsupported { .. })
    ));
    // A fixed boot has no smaller memory to conflict over: its shape holds one size.
    let fixed = node.create();
    assert!(matches!(
        engine.resize(fixed, resize(256)),
        Err(EngineError::Unsupported { .. })
    ));
}

#[test]
fn a_rollback_names_only_the_sandbox_s_own_checkpoints() {
    let node = FakeNode::new();
    let engine = node.engine();
    let one = node.create();
    let other = node.create();
    let artifact = engine
        .snapshot(one, snapshot_request())
        .unwrap()
        .artifact_id;
    let refused = engine.rollback(
        other,
        RollbackRequest {
            mutation: mutation(),
            artifact_id: artifact,
        },
    );
    assert!(matches!(refused, Err(EngineError::InvalidRequest { .. })));
}

// ---------------------------------------------------------------- the exit watch and the probe

#[test]
fn a_vmm_that_exits_ends_its_run_by_reason() {
    let node = FakeNode::new();
    let engine = node.engine();
    let crashed = node.create();
    let oom = node.create();
    node.host
        .crash(engine.get(crashed).unwrap().backend_id().unwrap(), false);
    node.host
        .crash(engine.get(oom).unwrap().backend_id().unwrap(), true);
    assert_eq!(engine.run_chores(), 2);
    assert_eq!(
        engine.get(crashed).unwrap().end_reason(),
        Some("vmm_exited")
    );
    assert_eq!(engine.get(oom).unwrap().end_reason(), Some("oom_killed"));
    assert!(engine.ledger_view().committed.is_zero());
    assert_eq!(engine.launches_admitted(), 0);
}

#[test]
fn an_exit_is_released_and_other_deaths_are_judged_while_an_operation_holds_the_sandbox() {
    use crate::engine::Access;
    let node = FakeNode::new();
    let engine = node.engine();
    let core = &engine.core;
    let held = node.create();
    let free = node.create();
    let backend = |id| engine.get(id).unwrap().backend_id().unwrap();
    let lock = core.lock(held, Access::Mutate).unwrap();
    node.host.crash(backend(held), false);
    node.host.crash(backend(free), false);
    for exit in core.chores.take_all() {
        engine.handle_exit(exit);
    }
    // Both launches went back, though one sandbox is held.
    assert_eq!(core.live.launches().len(), 0);
    let short = Duration::from_millis(1);
    for _ in 0..3 {
        engine.judge_next(short);
    }
    assert_eq!(engine.get(free).unwrap().end_reason(), Some("vmm_exited"));
    assert_eq!(engine.get(held).unwrap().state(), NodeState::Running);
    drop(lock);
    engine.judge_next(short);
    assert_eq!(engine.get(held).unwrap().end_reason(), Some("vmm_exited"));
}

#[test]
fn a_vmm_that_ends_while_an_operation_holds_its_handle_is_a_death_once_it_is_filed_again() {
    let node = FakeNode::new();
    let engine = node.engine();
    let core = &engine.core;
    let id = node.create();
    let backend = engine.get(id).unwrap().backend_id().unwrap();
    let live = core.live.take(&id).unwrap();
    node.host.crash(backend, false);
    engine.run_chores();
    assert_eq!(
        engine.get(id).unwrap().state(),
        NodeState::Running,
        "the operation may have ended it itself"
    );
    core.file(id, live);
    engine.run_chores();
    assert_eq!(engine.get(id).unwrap().end_reason(), Some("vmm_exited"));
}

#[test]
fn an_agent_that_misses_its_probes_is_reported_and_never_ended() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    let backend = engine.get(id).unwrap().backend_id().unwrap();
    node.host.set_silent(backend, true);
    for missed in 1..=2 {
        assert_eq!(engine.probe_agents(16), 1);
        assert_eq!(engine.probe_state(&id).misses, missed);
    }
    assert!(engine.probe_state(&id).unresponsive_since_ms.is_none());
    assert_eq!(engine.probe_agents(16), 1);
    assert!(
        engine
            .get(id)
            .unwrap()
            .agent_unresponsive_since_ms()
            .is_some()
    );
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    node.host.set_silent(backend, false);
    assert_eq!(engine.probe_agents(16), 1);
    assert_eq!(engine.probe_state(&id).misses, 0);
    assert!(
        engine
            .get(id)
            .unwrap()
            .agent_unresponsive_since_ms()
            .is_none()
    );
}

// ---------------------------------------------------------------- the sweep

#[test]
fn a_run_past_its_deadline_ends_or_pauses_by_its_policy() {
    let node = FakeNode::new();
    let engine = node.engine();
    let killed = node.create();
    let paused = sandbox();
    let mut request = node.boot_request(paused);
    request.lifecycle.on_expiry = ExpiryAction::Pause;
    request.lifecycle.ttl_secs = Some(60);
    engine.create(request).unwrap();
    let mut short = node.boot_request(sandbox());
    short.lifecycle.ttl_secs = Some(10_000_000);
    // No idle pause: the day the clock moves would pause it.
    short.lifecycle.idle_timeout_secs = Some(0);
    let kept = short.sandbox_id;
    engine.create(short).unwrap();
    node.clock.advance(86_400 * 1_000 + 1);
    let mut moves = engine.moves().subscribe();
    let held = engine.capacity_revision();
    let report = engine.sweep();
    assert_eq!(report.expired, 1, "{report:?}");
    assert_eq!(report.own_pauses, 1);
    // No command came, and whoever reports the node's room hears that it moved.
    assert!(moves.has_changed().unwrap());
    assert!(engine.capacity_revision() > held);
    moves.mark_unchanged();
    assert_eq!(engine.get(killed).unwrap().state(), NodeState::Ended);
    assert_eq!(engine.get(paused).unwrap().state(), NodeState::Paused);
    assert_eq!(engine.get(kept).unwrap().state(), NodeState::Running);
    // A paused row has no deadline.
    node.clock.advance(86_400 * 1_000 * 30);
    engine.sweep();
    assert_eq!(engine.get(paused).unwrap().state(), NodeState::Paused);
}

#[test]
fn a_touch_restarts_the_running_deadline() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    let before = engine.get(id).unwrap().deadline_ms();
    node.clock.advance(1_000);
    let touched = engine.touch(id, mutation()).unwrap();
    assert_eq!(touched.deadline_ms(), before + 1_000);
}

#[test]
fn an_idle_sandbox_pauses_and_a_failed_own_pause_is_tried_again() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.default_idle_secs = 60;
    });
    let engine = node.engine();
    let id = node.create();
    node.clock.advance(30_000);
    engine.sweep();
    assert_eq!(
        engine.get(id).unwrap().state(),
        NodeState::Running,
        "not idle yet"
    );
    node.clock.advance(31_000);
    node.host
        .inject(FakeFault::CaptureFails(Disposition::NotApplied));
    let report = engine.sweep();
    assert_eq!(report.own_pause_failures, 1);
    let retry = engine.own_pause_retry(&id).unwrap();
    assert_eq!(retry.attempt, 1);
    engine.sweep();
    assert_eq!(
        engine.get(id).unwrap().state(),
        NodeState::Running,
        "the retry waits"
    );
    node.clock.advance(10_001);
    engine.sweep();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
    assert!(engine.own_pause_retry(&id).is_none());
}

#[test]
fn a_sandbox_that_is_used_after_a_failed_idle_pause_is_not_paused_by_the_retry() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.default_idle_secs = 60;
    });
    let engine = node.engine();
    let id = node.create();
    node.clock.advance(61_000);
    node.host
        .inject(FakeFault::CaptureFails(Disposition::NotApplied));
    assert_eq!(engine.sweep().own_pause_failures, 1);
    node.clock.advance(5_000);
    engine
        .patch(
            id,
            crate::PatchRequest {
                mutation: mutation(),
                labels: Some(std::collections::BTreeMap::new()),
                lifecycle: None,
            },
        )
        .unwrap();
    node.clock.advance(20_000);
    engine.sweep();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    assert!(engine.own_pause_retry(&id).is_none());
    node.clock.advance(41_000);
    engine.sweep();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
}

#[test]
fn the_sweep_removes_checkpoints_no_row_claims() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    engine.pause(id, pause()).unwrap();
    let directory = engine
        .get(id)
        .unwrap()
        .entry()
        .record
        .snapshot
        .clone()
        .unwrap()
        .directory;
    let stray = node.settings.snapshots_dir().join(".stray.tmp");
    std::fs::create_dir_all(&stray).unwrap();
    let report = engine.sweep();
    assert_eq!(report.orphans_removed, 1);
    assert!(!stray.exists());
    assert!(
        std::path::Path::new(&directory).exists(),
        "a claimed checkpoint stays"
    );
}

// ---------------------------------------------------------------- restart evidence

#[test]
fn a_running_row_whose_vmm_died_while_the_node_was_down_is_quarantined() {
    let mut node = FakeNode::new();
    let id = node.create();
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    node.crash();
    node.host.crash(backend, false);
    node.boot();
    assert_eq!(
        node.engine().get(id).unwrap().state(),
        NodeState::Quarantined
    );
    node.engine().kill(id, mutation()).unwrap();
}

#[test]
fn a_vmm_whose_claim_does_not_verify_quarantines_its_row() {
    let mut node = FakeNode::new();
    let id = node.create();
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    node.crash();
    node.host.disown(backend);
    node.boot();
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Quarantined);
    assert_eq!(row.backend_id(), Some(backend), "the row names the VMM");
    assert!(
        node.engine().kill(id, mutation()).is_err(),
        "an operator ends it"
    );
}

#[test]
fn a_guest_that_disqualifies_itself_at_settling_is_quarantined() {
    let mut node = FakeNode::new();
    let id = node.create();
    node.crash();
    node.guest.script.lock().disqualify.push(id);
    node.boot();
    assert_eq!(
        node.engine().get(id).unwrap().state(),
        NodeState::Quarantined
    );
}

#[test]
fn a_silent_guest_stays_gated_and_the_node_serves() {
    let mut node = FakeNode::new();
    let id = node.create();
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    node.crash();
    node.host.set_silent(backend, true);
    node.boot();
    let engine = node.engine();
    assert_eq!(engine.phase(), crate::Phase::Serving);
    assert!(!engine.fence().has(FenceReason::Recovering));
    assert!(matches!(
        engine.pause(id, pause()),
        Err(EngineError::Recovering { .. })
    ));
    node.host.set_silent(backend, false);
    // Its next question waits out what the ones before left behind.
    let now = std::time::Instant::now();
    let later = now + Duration::from_secs(600);
    let report = engine.settle_pass_at(later, now + Duration::from_secs(5));
    assert_eq!(report.answered, 1);
    engine.pause(id, pause()).unwrap();
}

#[test]
fn a_vmm_no_row_accounts_for_fences_admission_until_the_sweep_ends_it() {
    let mut node = FakeNode::new();
    let id = node.create();
    node.crash();
    // The node database loses the row: a store of another directory would; delete it here.
    {
        let engine = node.open();
        engine
            .store()
            .shard_for(&id)
            .write(agentrun_node_store::WriterUse::Step, |txn| {
                txn.delete_row(&id)
            })
            .unwrap();
        engine.halt();
    }
    node.boot();
    let engine = node.engine();
    assert!(engine.fence().has(FenceReason::Unaccounted));
    engine.sweep();
    assert!(!engine.fence().has(FenceReason::Unaccounted));
    assert!(node.host.live_of(id).is_empty());
}

#[test]
fn a_snapshot_with_no_place_for_its_files_leaves_the_guest_as_it_was() {
    let node = FakeNode::new();
    let id = node.create();
    let snapshots = node.settings.snapshots_dir();
    let _ = std::fs::remove_dir_all(&snapshots);
    std::fs::write(&snapshots, b"in the way").unwrap();
    let engine = node.engine();
    for _ in 0..2 {
        engine.snapshot(id, snapshot_request()).unwrap_err();
        assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    }
    engine.pause(id, pause()).unwrap_err();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    std::fs::remove_file(&snapshots).unwrap();
    engine.snapshot(id, snapshot_request()).unwrap();
    engine.pause(id, pause()).unwrap();
}

#[test]
fn a_full_node_admits_again_right_after_a_kill_and_keeps_its_idle_stock() {
    use agentrun_launch::{Charge, PressureLevel};
    let node = FakeNode::with(crate::subsystems::TemplateHooks::default(), |settings| {
        settings.ceiling = Charge::new(2, 1_000_000, 10_000_000, 100_000_000, 8);
        settings.warm_max_fraction = 1.0;
        settings.warm_probe_period = Duration::ZERO;
    });
    let engine = node.engine();
    let running = node.create();
    let stock = sandbox();
    engine
        .build_warm(crate::WarmBuildRequest {
            create: node.boot_request(stock),
            key: "k".to_owned(),
            network_open: false,
        })
        .unwrap();
    assert_eq!(
        engine.pressure(),
        PressureLevel::Critical,
        "what it reports"
    );
    let refused = engine.create(node.boot_request(sandbox())).unwrap_err();
    assert!(
        !refused.to_string().contains("HOST_PRESSURE"),
        "the host is not pressed: {refused}"
    );
    // The stock is asked, and not ended for a room no start could take from it.
    let soon = std::time::Instant::now() + Duration::from_secs(5);
    let report = engine.probe_warm(8, soon);
    assert_eq!((report.answered, report.destroyed), (1, 0));
    // The room of a kill is the next create's, with no sweep between.
    engine.kill(running, mutation()).unwrap();
    assert_eq!(engine.pressure(), PressureLevel::Normal);
    engine.create(node.boot_request(sandbox())).unwrap();
}
