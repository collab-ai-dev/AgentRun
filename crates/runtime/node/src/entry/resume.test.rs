#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_domain::Size;
use agentrun_node_store::NodeState;

use super::{ResumeRequest, resume_size};
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{EngineError, PauseRequest, StartOptions};

fn pause_request() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

#[test]
fn a_resume_s_size_is_checked_against_its_boot_before_anything_is_written() {
    let node = FakeNode::new();
    let engine = node.engine();
    // A fixed boot runs exactly its size.
    let fixed = node.create();
    engine.pause(fixed, pause_request()).unwrap();
    let row = engine.get(fixed).unwrap();
    let size = row.size();
    assert_eq!(resume_size(row.entry(), None, None).unwrap(), None);
    assert_eq!(
        resume_size(row.entry(), Some(size.vcpus()), Some(size.mem_mib())).unwrap(),
        None,
        "the size it has does nothing"
    );
    assert!(matches!(
        resume_size(row.entry(), Some(size.vcpus() + 1), None),
        Err(EngineError::Conflict { .. })
    ));
    assert!(matches!(
        resume_size(row.entry(), None, Some(size.mem_mib() + 128)),
        Err(EngineError::Conflict { .. })
    ));
    let refused = engine.resume_with(
        fixed,
        ResumeRequest {
            vcpus: Some(size.vcpus() + 1),
            ..ResumeRequest::plain(mutation())
        },
    );
    assert!(matches!(refused, Err(EngineError::Conflict { .. })));
    assert_eq!(
        engine.get(fixed).unwrap().state(),
        NodeState::Paused,
        "a refused size writes nothing"
    );

    // A resizable boot of 1 vCPU and 2,048 MiB, up to 4 vCPUs and 4,096 MiB.
    let resizable = node.create_resizable();
    engine.pause(resizable, pause_request()).unwrap();
    let row = engine.get(resizable).unwrap();
    assert_eq!(
        resume_size(row.entry(), Some(3), Some(3_072)).unwrap(),
        Some(Size::new(3, 3_072).unwrap())
    );
    assert!(matches!(
        resume_size(row.entry(), Some(5), None),
        Err(EngineError::Conflict { .. })
    ));
    assert!(matches!(
        resume_size(row.entry(), None, Some(8_192)),
        Err(EngineError::Conflict { .. })
    ));
    assert!(matches!(
        resume_size(row.entry(), Some(0), None),
        Err(EngineError::Conflict { .. })
    ));
    // A grow of one and a shrink of the other is sent apart.
    assert!(matches!(
        resume_size(row.entry(), Some(2), Some(1_024)),
        Err(EngineError::InvalidRequest { .. })
    ));
    // A size no boot of its shape runs at would be refused by the resize after the restore: below
    // the memory it booted with, or between two steps.
    for mem_mib in [1_920, 2_112, 4_095] {
        let refused = engine.resume_with(
            resizable,
            ResumeRequest {
                mem_mib: Some(mem_mib),
                ..ResumeRequest::plain(mutation())
            },
        );
        let refused = refused.unwrap_err();
        assert!(
            matches!(refused, EngineError::InvalidRequest { .. }),
            "{refused}"
        );
        assert_eq!(engine.get(resizable).unwrap().state(), NodeState::Paused);
    }
    // A memory restore runs at its paused size: the caller resizes after.
    let resumed = engine
        .resume_with(
            resizable,
            ResumeRequest {
                vcpus: Some(3),
                mem_mib: Some(3_072),
                ..ResumeRequest::plain(mutation())
            },
        )
        .unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_eq!(resumed.size(), Size::new(1, 2_048).unwrap());
}

#[test]
fn a_resume_that_restarts_the_application_waits_for_its_readiness() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = sandbox();
    engine
        .create_with_options(
            node.boot_request(id),
            StartOptions {
                environment: std::iter::once(("A".to_owned(), "1".to_owned())).collect(),
                ..StartOptions::default()
            },
        )
        .unwrap();
    engine.pause(id, pause_request()).unwrap();
    let resumed = engine
        .resume_with(
            id,
            ResumeRequest {
                restart_application: true,
                ..ResumeRequest::plain(mutation())
            },
        )
        .unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_eq!(node.guest.script.lock().restarts.len(), 1);
    // A replacement that is not ready answers start_failed, and nothing was called running: the
    // sandbox stays as it was paused.
    engine.pause(id, pause_request()).unwrap();
    node.guest.script.lock().fail_readiness.push(id);
    let failed = engine.resume_with(
        id,
        ResumeRequest {
            restart_application: true,
            ..ResumeRequest::plain(mutation())
        },
    );
    use agentrun_error::{ErrorExt, InternalCode, StatusCode};
    let failed = failed.unwrap_err();
    let code = StatusCode::Internal(InternalCode::StartFailed);
    assert_eq!(failed.status_code(), code, "{failed}");
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
    assert!(node.host.live().is_empty(), "its VM ended");
    node.guest.script.lock().fail_readiness.clear();
    let resumed = engine.resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
}

/// The operation keeps that the application is to be replaced: a process that finds the resume
/// unfinished replaces it before the sandbox runs, wherever the one before died.
#[test]
fn a_resume_that_restarts_the_application_does_so_after_a_crash() {
    use crate::kp::{Crash, hook};
    let mut index = 0;
    loop {
        index += 1;
        let mut node = FakeNode::new();
        let id = node.create();
        node.engine().pause(id, pause_request()).unwrap();
        let request = ResumeRequest {
            restart_application: true,
            ..ResumeRequest::plain(mutation())
        };
        let mut seen = 0;
        hook::arm(move |_, _| {
            seen += 1;
            seen == index
        });
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            node.engine().resume_with(id, request).map(|_| ())
        }));
        hook::disarm();
        let Err(payload) = outcome else {
            break;
        };
        assert!(payload.downcast_ref::<Crash>().is_some());
        node.restart();
        node.engine().run_chores();
        let label = format!("died at point {index}");
        let restarts = node.guest.script.lock().restarts.clone();
        let key = format!("{}:application", request.mutation.operation_id);
        let state = node.engine().get(id).unwrap().state();
        // Before the operation is written nothing is owed.
        if node
            .engine()
            .has_operation(id, request.mutation.operation_id)
            .unwrap()
        {
            assert_eq!(state, NodeState::Running, "{label}");
            assert!(!restarts.is_empty(), "{label}");
        } else {
            assert_eq!(state, NodeState::Paused, "{label}");
        }
        assert!(
            restarts.iter().all(|(_, of, _)| *of == key),
            "{label}: {restarts:?}"
        );
    }
    assert!(index > 3, "{index}");
}

/// A resume meets a sandbox that runs already when another's was faster, or when the answer to it
/// was lost and it did not start the run itself.
#[test]
fn a_resume_of_a_running_sandbox_answers_what_runs() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    engine.pause(id, pause_request()).unwrap();
    let paused = engine.get(id).unwrap().execution_id();
    let resumed = engine.resume(id, mutation()).unwrap();
    let again = engine.resume(id, mutation()).unwrap();
    assert_eq!(again.state(), NodeState::Running);
    assert_eq!(again.execution_id(), resumed.execution_id());
    let generation = |view: &crate::SandboxView| view.entry().record.execution_generation;
    assert_eq!(generation(&again), generation(&resumed));

    // The application was not replaced, so who asked for that is not told that it was.
    let restart = ResumeRequest {
        restart_application: true,
        ..ResumeRequest::plain(mutation())
    };
    let refused = engine.resume_with(id, restart).unwrap_err();
    assert!(matches!(refused, EngineError::Conflict { .. }), "{refused}");
    assert_eq!(node.guest.script.lock().restarts.len(), 0);

    // One that names the run it found paused is told that this run is over.
    let mut of_paused = mutation();
    of_paused.run = paused;
    let stale = engine.resume(id, of_paused).unwrap_err();
    assert!(matches!(stale, EngineError::StaleRun { .. }), "{stale}");
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
}

/// What a request of a paused sandbox's data plane asks: every one names the operation of the
/// pause it met.
fn wake_of(node: &FakeNode, id: agentrun_identity::SandboxId) -> crate::Mutation {
    let paused = node.engine().get(id).unwrap().execution_id();
    let operation = agentrun_identity::OperationId::traffic_resume(id, 1, paused.unwrap());
    crate::Mutation {
        operation_id: operation,
        digest: agentrun_identity::SemanticDigest::of_bytes(operation.uuid().as_bytes()),
        run: paused,
    }
}

/// A node that was full for a moment, and a restore that failed and left the sandbox paused: the
/// next request of the same pause wakes it.
#[test]
fn a_wake_that_changed_nothing_is_begun_again_by_the_next_request() {
    use crate::testing::FakeFault;
    use agentrun_error::Disposition;
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    engine.pause(id, pause_request()).unwrap();
    let wake = wake_of(&node, id);
    let size = 1 << 40;
    node.disk.set(size, size / 100);
    engine.sweep();
    for _ in 0..2 {
        let full = engine.wake(id, wake).unwrap_err();
        assert!(matches!(full, EngineError::DiskFull { .. }), "{full}");
        let recorded = engine.core.operation(&id, &wake.operation_id).unwrap();
        assert!(recorded.is_none(), "a refusal that changed nothing is kept");
    }
    node.disk.set(size, size / 2);
    engine.sweep();
    for _ in 0..2 {
        node.host
            .inject(FakeFault::RestoreFails(Disposition::NotApplied));
        engine.wake(id, wake).unwrap_err();
        assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
    }
    let woken = engine.wake(id, wake).unwrap();
    assert_eq!(woken.state(), NodeState::Running);
    // The others of the same pause get the run that is there, the first one's or a later one's.
    let joined = engine.wake(id, wake).unwrap();
    assert_eq!(joined.execution_id(), woken.execution_id());
    engine.pause(id, pause_request()).unwrap();
    let late = wake_of(&node, id);
    let by_caller = engine.resume(id, mutation()).unwrap();
    let found = engine.wake(id, late).unwrap();
    assert_eq!(found.execution_id(), by_caller.execution_id());
}

/// A caller's operation is answered what it came to: only its refusal before anything changed is
/// judged anew.
#[test]
fn a_caller_s_failed_resume_is_replayed_and_a_refused_one_is_judged_again() {
    use crate::testing::FakeFault;
    use agentrun_error::Disposition;
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    engine.pause(id, pause_request()).unwrap();
    let size = 1 << 40;
    node.disk.set(size, size / 100);
    engine.sweep();
    let refused = mutation();
    assert!(engine.resume(id, refused).is_err());
    node.disk.set(size, size / 2);
    engine.sweep();
    let failed = mutation();
    node.host
        .inject(FakeFault::RestoreFails(Disposition::NotApplied));
    engine.resume(id, failed).unwrap_err();
    engine.resume(id, failed).unwrap_err();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
    let resumed = engine.resume(id, refused).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
}

/// The owner judges by its copy of the route, which may be old: the engine judges by the row.
#[test]
fn traffic_wakes_no_sandbox_that_only_an_explicit_resume_resumes() {
    let node = FakeNode::local();
    let engine = node.engine();
    let by_policy = sandbox();
    let mut request = node.boot_request(by_policy);
    request.lifecycle.auto_resume = false;
    engine
        .create_with_options(request, StartOptions::default())
        .unwrap();
    engine.pause(by_policy, pause_request()).unwrap();
    let of_disks = node.create();
    let disks_alone = PauseRequest {
        filesystem_only: true,
        ..pause_request()
    };
    engine.pause(of_disks, disks_alone).unwrap();
    for id in [by_policy, of_disks] {
        let wake = wake_of(&node, id);
        let refused = engine.wake(id, wake).unwrap_err();
        assert!(
            matches!(refused, EngineError::OnlyExplicit { .. }),
            "{refused}"
        );
        assert!(!agentrun_error::ErrorExt::is_retryable(&refused));
        assert!(
            engine
                .core
                .operation(&id, &wake.operation_id)
                .unwrap()
                .is_none()
        );
        assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
        engine.run_chores();
        engine.resume(id, mutation()).unwrap();
    }
}
