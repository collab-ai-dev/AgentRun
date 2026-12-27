#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_error::ErrorExt;
use agentrun_identity::SandboxId;
use agentrun_node_store::NodeState;

use crate::kp::{Crash, Point, hook};
use crate::subsystems::{PlaneMounts, TemplateHooks};
use crate::testing::{
    FakeLiveProvider, FakeNode, host_failure, live_mount, live_mounts_of, mounted, mutation,
    networked, sandbox,
};
use crate::{Mutation, PauseRequest};

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";

/// A node whose live provider is `provider`, and a paused sandbox of it with one live mount.
fn paused(dir: &Path, provider: &Arc<FakeLiveProvider>) -> (FakeNode, SandboxId, Arc<PlaneMounts>) {
    let adapter = live_mounts_of(dir, 4, Arc::clone(provider));
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    let options = crate::StartOptions {
        network: networked(DIGEST).network,
        ..mounted(vec![live_mount("data", "/data", "vol-a")])
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    node.engine()
        .pause(
            id,
            PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    node.guest.script.lock().mounted.clear();
    (node, id, adapter)
}

/// The points a resume passes, in order.
fn points_of(node: &FakeNode, id: SandboxId) -> Vec<Point> {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let record = std::rc::Rc::clone(&seen);
    hook::arm(move |point, _| {
        record.borrow_mut().push(point);
        false
    });
    node.engine().resume(id, mutation()).unwrap();
    hook::disarm();
    seen.take()
}

/// The node dies at the `index`-th point of a resume under `request`.
fn dies_at(node: &mut FakeNode, id: SandboxId, index: usize, request: Mutation) {
    let mut seen = 0;
    hook::arm(move |_, _| {
        seen += 1;
        seen == index + 1
    });
    let outcome = catch_unwind(AssertUnwindSafe(|| node.engine().resume(id, request)));
    hook::disarm();
    let payload = outcome.expect_err("the node dies in the resume");
    assert!(payload.downcast_ref::<Crash>().is_some());
    node.crash();
}

/// The last point before the row is `running`: the VM runs, and its guest was asked for its
/// mounts.
fn last_before_running(points: &[Point]) -> usize {
    points
        .iter()
        .rposition(|point| *point == Point::BeforeCommit)
        .unwrap()
}

/// The first point after the `resuming` commit: no VM was started yet.
fn resuming(points: &[Point]) -> usize {
    points
        .iter()
        .position(|point| *point == Point::Named("RS2"))
        .unwrap()
}

/// A sandbox that ended while the node was down or in the middle of its create holds no server,
/// and one that runs holds its own: whatever point of a create the node dies at.
#[test]
fn a_crash_at_every_point_of_a_create_leaves_no_server_without_its_sandbox() {
    let options = || crate::StartOptions {
        network: networked(DIGEST).network,
        ..mounted(vec![live_mount("data", "/data", "vol-a")])
    };
    let mut left = std::collections::BTreeSet::new();
    let mut index = 0;
    loop {
        let dir = tempfile::tempdir().unwrap();
        let provider: Arc<FakeLiveProvider> = Arc::default();
        let adapter = live_mounts_of(dir.path(), 4, Arc::clone(&provider));
        let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
        let id = sandbox();
        let mut seen = 0;
        hook::arm(move |_, _| {
            seen += 1;
            seen == index + 1
        });
        let request = node.boot_request(id);
        let create = || node.engine().create_with_options(request, options());
        let outcome = catch_unwind(AssertUnwindSafe(create));
        hook::disarm();
        let Err(payload) = outcome else {
            break;
        };
        assert!(payload.downcast_ref::<Crash>().is_some());
        node.crash();
        node.boot();
        let label = format!("died at point {index}");
        // As the daemon does at its start, with what the engine found.
        let engine = node.engine();
        let live: Vec<SandboxId> = engine.live_vms().into_iter().map(|(id, ..)| id).collect();
        adapter
            .plane()
            .reconcile(&|sandbox| live.contains(sandbox))
            .unwrap();
        engine.run_chores();
        let state = engine.get(id).ok().map(|row| row.state());
        let runs = state == Some(NodeState::Running);
        assert_eq!(live.contains(&id), runs, "{label}: {state:?}");
        let ledger = adapter.plane().ledger();
        let count = usize::from(runs);
        assert_eq!(ledger.attachments().unwrap().len(), count, "{label}");
        assert_eq!(ledger.sessions().unwrap().len(), count, "{label}");
        assert_eq!(provider.serving.lock().len(), count, "{label}");
        left.insert(format!("{state:?}"));
        index += 1;
    }
    assert!(index > 5 && left.len() > 1, "{index} points: {left:?}");
}

/// Whatever point the node dies at, the sandbox it calls running has its volume, from the
/// servers of the process that says so.
#[test]
fn a_crash_at_every_point_of_a_resume_leaves_no_running_sandbox_without_its_volume() {
    let points = {
        let dir = tempfile::tempdir().unwrap();
        let (node, id, _) = paused(dir.path(), &Arc::default());
        points_of(&node, id)
    };
    let committed = last_before_running(&points);
    let mut finished = 0;
    for (index, point) in points.iter().enumerate() {
        let label = format!("died at point {index} ({point:?})");
        let dir = tempfile::tempdir().unwrap();
        let (mut node, id, adapter) = paused(dir.path(), &Arc::default());
        adapter.plane().reconcile(&|_| false).unwrap();
        dies_at(&mut node, id, index, mutation());
        node.guest.script.lock().mounted.clear();
        node.boot();
        let row = node.engine().get(id).unwrap();
        let asked = node.guest.script.lock().mounted.len();
        match row.state() {
            NodeState::Paused => assert!(index < resuming(&points), "{label}"),
            NodeState::Running if index <= committed => {
                assert_eq!(asked, 1, "{label}: asked by the process that announces it");
                finished += 1;
            }
            // Committed before the node died: its guest had its volume by then.
            NodeState::Running => assert_eq!(asked, 0, "{label}"),
            other => panic!("{label}: {other:?}"),
        }
        assert!(node.engine().resumes_finished(), "{label}");
        if row.state() == NodeState::Paused {
            node.engine().resume(id, mutation()).unwrap();
        }
        // It takes work again, and its next pause unmounts what it has.
        node.engine().pause(id, pause()).unwrap();
        assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    }
    assert!(finished >= 3, "{points:?}");
}

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// An adopted guest may hold a mount of the servers that the dead process had: it is told that
/// others answer now, under a key it never saw, and the servers are new ones.
#[test]
fn an_adopted_guest_mounts_again_from_new_servers() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeLiveProvider::default());
    let (mut node, id, adapter) = paused(dir.path(), &provider);
    adapter.plane().reconcile(&|_| false).unwrap();
    let points = {
        let other = tempfile::tempdir().unwrap();
        let (node, id, _) = paused(other.path(), &Arc::default());
        points_of(&node, id)
    };
    let port = |adapter: &PlaneMounts| {
        let rows = adapter.plane().ledger().attachments().unwrap();
        assert_eq!(rows.len(), 1);
        rows[0].endpoint.clone().unwrap()
    };
    let request = mutation();
    dies_at(&mut node, id, last_before_running(&points), request);
    let before = port(&adapter);
    assert!(node.guest.script.lock().replaced.is_empty());
    let vm = node.host.live_of(id);
    assert_eq!(vm.len(), 1);

    node.boot();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    assert_eq!(node.host.live_of(id), vm, "the VM is the same");
    assert_ne!(port(&adapter), before);
    let script = node.guest.script.lock();
    assert_eq!(script.replaced.len(), 1);
    assert!(
        script.replaced[0]
            .1
            .starts_with(&request.operation_id.to_string())
    );
    drop(script);
    // The caller's own request is answered as done.
    node.engine().resume(id, request).unwrap();
}

/// An interrupted resume waits for the mount ledger, and nothing else waits for it: the node
/// serves, the sandbox's own changes are refused as recovering, and the background loops finish
/// it once the ledger is reconciled.
#[test]
fn the_node_serves_while_an_interrupted_resume_waits_for_the_mount_ledger() {
    let points = {
        let other = tempfile::tempdir().unwrap();
        let (node, id, _) = paused(other.path(), &Arc::default());
        points_of(&node, id)
    };
    for index in [resuming(&points), last_before_running(&points)] {
        let dir = tempfile::tempdir().unwrap();
        let (mut node, id, adapter) = paused(dir.path(), &Arc::default());
        dies_at(&mut node, id, index, mutation());
        node.guest.script.lock().mounted.clear();
        node.boot();
        let engine = node.engine();
        assert!(!engine.resumes_finished());
        assert_eq!(engine.finish_resumes().waiting, 1);
        assert_eq!(engine.get(id).unwrap().state(), NodeState::Resuming);
        let refused = engine.pause(id, pause()).unwrap_err();
        assert!(refused.is_retryable(), "{refused}");
        let other = node.create();
        assert_eq!(engine.get(other).unwrap().state(), NodeState::Running);
        assert!(node.guest.script.lock().mounted.is_empty());

        let background = engine.start_background().unwrap();
        adapter
            .plane()
            .reconcile(&|sandbox| engine.live_vms().iter().any(|(held, _, _)| held == sandbox))
            .unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while !engine.resumes_finished() || engine.pause(id, pause()).is_err() {
            assert!(Instant::now() < until, "the resume was not finished");
            std::thread::sleep(Duration::from_millis(10));
        }
        background.stop();
        assert_eq!(node.guest.script.lock().mounted.len(), 1);
    }
}

/// A provider that fails once is asked again; one that goes on failing leaves the adopted guest
/// without its volume, which is quarantined with the cause and never announced.
#[test]
fn an_adopted_guest_that_cannot_have_its_volume_is_quarantined_with_the_cause() {
    let points = {
        let other = tempfile::tempdir().unwrap();
        let (node, id, _) = paused(other.path(), &Arc::default());
        points_of(&node, id)
    };
    for (failures, state) in [(1, NodeState::Running), (3, NodeState::Quarantined)] {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(FakeLiveProvider::default());
        let (mut node, id, adapter) = paused(dir.path(), &provider);
        adapter.plane().reconcile(&|_| false).unwrap();
        let request = mutation();
        dies_at(&mut node, id, last_before_running(&points), request);
        for _ in 0..failures {
            provider
                .failures
                .lock()
                .push_back(host_failure("the store does not answer"));
        }
        node.boot();
        let row = node.engine().get(id).unwrap();
        assert_eq!(row.state(), state, "{failures} failures");
        assert_eq!(node.host.live_of(id).len(), 1, "its VM is not ended");
        if state == NodeState::Quarantined {
            let reason = row.end_reason().unwrap();
            assert!(reason.contains("the store does not answer"), "{reason}");
            // The caller's own request answers its failure, and starts nothing.
            node.engine().resume(id, request).unwrap_err();
            assert_eq!(node.engine().get(id).unwrap().state(), state);
        }
    }
}

/// With no VM left the checkpoint is restored again, and a failure ends as that of any resume:
/// paused again, for the caller to ask again.
#[test]
fn a_resume_restored_again_that_fails_is_paused_again() {
    let points = {
        let other = tempfile::tempdir().unwrap();
        let (node, id, _) = paused(other.path(), &Arc::default());
        points_of(&node, id)
    };
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeLiveProvider::default());
    let (mut node, id, adapter) = paused(dir.path(), &provider);
    adapter.plane().reconcile(&|_| false).unwrap();
    dies_at(&mut node, id, resuming(&points), mutation());
    provider
        .failures
        .lock()
        .push_back(host_failure("the store does not answer"));
    let (before, _, _) = node.host.hot_work();
    let (began, ended) = *node.network.starts.lock();
    node.boot();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    assert!(node.host.live_of(id).is_empty());
    // The restore the restarted node made is a start as the resume was.
    assert_eq!(node.host.hot_work(), (before + 1, before + 1, 1));
    assert_eq!(*node.network.starts.lock(), (began + 1, ended + 1));
    assert_eq!(node.host.starts_hot().last(), Some(&true));
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    assert_eq!(node.guest.script.lock().mounted.len(), 1);
}

/// The gate names why it refuses, with a code a caller waits on.
#[test]
fn the_gate_of_an_unfinished_resume_answers_recovering() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine()
        .core
        .gate
        .gate(id, crate::engine::GateState::Unfinished);
    let refused = node.engine().pause(id, pause()).unwrap_err();
    assert!(
        matches!(refused, crate::EngineError::Recovering { .. }),
        "{refused}"
    );
    assert!(refused.is_retryable());
    assert!(refused.to_string().contains("is not finished"), "{refused}");
}
