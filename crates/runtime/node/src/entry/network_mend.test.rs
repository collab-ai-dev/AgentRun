#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use agentrun_net::AdmissionPhase;
use agentrun_node_store::NodeState;

use super::{AGAIN, MOST, NetworkMends};
use crate::entry::admit::standing;
use crate::entry::reads::BindingPhase;
use crate::kp::{Point, hook};
use crate::subsystems::{PolicyStep, TemplateHooks};
use crate::testing::{
    FakeFault, FakeLiveProvider, FakeNode, live_mount, live_mounts_of, mounted, mutation,
    networked, sandbox,
};
use crate::{NetworkBinding, PauseRequest, PolicyUpdate};

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
const OTHER: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000002";

fn node() -> (FakeNode, SandboxId) {
    let node = FakeNode::new();
    node.network.transfers.store(true, Ordering::Release);
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    (node, id)
}

fn update(expected_revision: u64, digest: &str) -> PolicyUpdate {
    PolicyUpdate {
        mutation: mutation(),
        expected_revision,
        binding: NetworkBinding {
            policy_digest: digest.to_owned(),
            stated: None,
        },
        budget: Duration::from_secs(5),
    }
}

fn phase(node: &FakeNode, id: SandboxId) -> BindingPhase {
    node.engine().network_binding(id).unwrap().phase
}

/// The marks the kernel's gates pass.
fn gates(node: &FakeNode) -> Vec<(u64, u32)> {
    node.network.gates.lock().iter().copied().collect()
}

/// A run whose update failed after its commit, and whose close the kernel refused.
fn closing() -> (FakeNode, SandboxId) {
    let (node, id) = node();
    let steps = [PolicyStep::Publish, PolicyStep::Close];
    node.network.fail_steps.lock().extend(steps);
    node.engine()
        .update_network_policy(id, update(1, OTHER))
        .unwrap_err();
    assert_eq!(phase(&node, id), BindingPhase::Closing);
    assert_eq!(gates(&node).len(), 1);
    (node, id)
}

fn pause_request() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

fn pause(node: &FakeNode, id: SandboxId) {
    node.engine().pause(id, pause_request()).unwrap();
}

fn pause_and_resume(node: &FakeNode, id: SandboxId) {
    pause(node, id);
    node.engine().resume(id, mutation()).unwrap();
}

/// The kernel refuses every binding from now on, or none.
fn refuse(node: &FakeNode, refuses: bool) {
    node.network.refuse_admit.store(refuses, Ordering::SeqCst);
}

/// A run that goes on after a pause whose capture failed, with no network: the pause closed it,
/// and another is refused.
fn cut_off_by_a_pause(node: &FakeNode, id: SandboxId) {
    refuse(node, true);
    let fails = FakeFault::CaptureFails(agentrun_vmm_driver::Disposition::NotApplied);
    node.host.inject(fails);
    let pause = pause_request();
    node.engine().pause(id, pause).unwrap_err();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    assert!(gates(node).is_empty());
    let view = node.engine().network_binding(id).unwrap();
    assert_eq!(
        (view.phase, view.active_revision),
        (BindingPhase::Pending, None)
    );
    assert_eq!(view.recorded_revision, 1);
    let reason = view.failure.unwrap();
    assert!(reason.contains("refused the binding"), "{reason}");
}

/// The run of `id` has its network: one admission is open, and the kernel passes its mark alone.
fn has_its_network(node: &FakeNode, id: SandboxId) {
    let (at, admission) = standing(&node.engine().core, &id).unwrap().unwrap();
    assert_eq!(at, AdmissionPhase::Open);
    assert_eq!(gates(node), vec![(admission.epoch, admission.mark)]);
    let view = node.engine().network_binding(id).unwrap();
    assert_eq!(view.phase, BindingPhase::Applied);
    assert_eq!((view.active_revision, view.failure), (Some(1), None));
}

#[test]
fn a_refused_close_is_done_again_with_no_further_update() {
    let (node, id) = closing();
    let now = Instant::now();
    assert_eq!(node.engine().mend_networks_at(now), 0, "refused again");
    assert_eq!(phase(&node, id), BindingPhase::Closing);
    node.network.fail_steps.lock().clear();
    assert_eq!(node.engine().mend_networks_at(now), 0, "not due yet");
    assert_eq!(node.engine().mend_networks_at(now + AGAIN.0), 1);
    assert_eq!(phase(&node, id), BindingPhase::Closed);
    assert!(gates(&node).is_empty());
    assert_eq!(node.engine().mend_networks_at(now + 2 * AGAIN.1), 0);
}

#[test]
fn a_restart_closes_what_was_closing() {
    let (mut node, id) = closing();
    node.network.fail_steps.lock().clear();
    node.restart();
    assert_eq!(phase(&node, id), BindingPhase::Closing);
    assert_eq!(node.engine().mend_networks(), 1);
    assert_eq!(phase(&node, id), BindingPhase::Closed);
    assert!(gates(&node).is_empty());
}

#[test]
fn a_resume_that_overtakes_the_close_keeps_the_network_it_opened() {
    // By the pass, or by the next update, which finishes a close first.
    for updates in [false, true] {
        let (node, id) = closing();
        node.network.fail_steps.lock().clear();
        pause_and_resume(&node, id);
        let opened = gates(&node);
        assert_eq!(opened.len(), 1);
        if updates {
            let view = node.engine().update_network_policy(id, update(1, OTHER));
            assert_eq!(view.unwrap().phase, BindingPhase::Applied);
        } else {
            assert_eq!(node.engine().mend_networks(), 1);
            assert_eq!(gates(&node), opened, "the resume's admission is not closed");
            let view = node.engine().network_binding(id).unwrap();
            assert_eq!(view.phase, BindingPhase::Applied);
            assert_eq!(view.active_digest.as_deref(), Some(DIGEST));
            assert!(view.failure.unwrap().contains("stands again"));
        }
        // One admission is open, and the kernel passes its mark alone.
        let (phase, admission) = standing(&node.engine().core, &id).unwrap().unwrap();
        assert_eq!(phase, AdmissionPhase::Open);
        assert_eq!(gates(&node), vec![(admission.epoch, admission.mark)]);
    }
}

#[test]
fn a_binding_that_was_closed_stands_again_after_a_resume() {
    let (node, id) = node();
    node.network.fail_steps.lock().push(PolicyStep::Publish);
    node.engine()
        .update_network_policy(id, update(1, OTHER))
        .unwrap_err();
    assert_eq!(phase(&node, id), BindingPhase::Closed);
    assert_eq!(
        node.engine().mend_networks(),
        0,
        "nothing is owed: it is closed"
    );
    pause_and_resume(&node, id);
    assert_eq!(node.engine().mend_networks(), 1);
    assert_eq!(phase(&node, id), BindingPhase::Applied);
}

#[test]
fn a_committed_update_is_applied_once_its_worker_serves_it_however_often_the_node_starts() {
    let (mut node, id) = node();
    hook::arm(|point, _| point == Point::Named("NP2"));
    let crashed = catch_unwind(AssertUnwindSafe(|| {
        node.engine().update_network_policy(id, update(1, OTHER))
    }));
    hook::disarm();
    assert!(crashed.is_err());
    *node.network.unserved.lock() = Some("it is not bound yet".to_owned());
    for _ in 0..2 {
        node.restart();
        assert_eq!(node.engine().mend_networks(), 0);
        let view = node.engine().network_binding(id).unwrap();
        assert_eq!(view.phase, BindingPhase::Transferring);
        assert_eq!(view.active_digest.as_deref(), Some(OTHER));
        // The kernel's side is known: a further start binds it before the run is adopted.
        let standing = crate::standing_bindings(&node.engine().core.store);
        let digests: Vec<_> = standing.iter().map(|b| b.policy_digest.as_str()).collect();
        assert_eq!(digests, [OTHER]);
    }
    *node.network.unserved.lock() = None;
    let later = Instant::now() + AGAIN.0;
    assert_eq!(node.engine().mend_networks_at(later), 1);
    let view = node.engine().network_binding(id).unwrap();
    assert_eq!(
        (view.phase, view.last_applied_revision),
        (BindingPhase::Applied, 2)
    );
    // A run that stopped meanwhile is owed nothing: its next one opens its network.
    let (node, id) = closing();
    pause(&node, id);
    assert_eq!(node.engine().mend_networks(), 1);
}

/// A networked run with one volume, and what serves it.
fn with_a_volume(dir: &std::path::Path) -> (FakeNode, SandboxId, Arc<FakeLiveProvider>) {
    let (node, id, provider, _) = with_a_volume_of_a_plane(dir);
    (node, id, provider)
}

fn with_a_volume_of_a_plane(
    dir: &std::path::Path,
) -> (
    FakeNode,
    SandboxId,
    Arc<FakeLiveProvider>,
    Arc<agentrun_mounts::MountPlane>,
) {
    let provider = Arc::new(FakeLiveProvider::default());
    let adapter = live_mounts_of(dir, 4, provider.clone());
    let plane = Arc::clone(adapter.plane());
    plane.reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let id = sandbox();
    let options = crate::StartOptions {
        network: networked(DIGEST).network,
        ..mounted(vec![live_mount("data", "/data", "vol-a")])
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    (node, id, provider, plane)
}

/// The mount server died and serves again, on another port: the guest's own mount and its open
/// files stay, and only the way there is another.
#[test]
fn the_network_of_a_run_follows_its_volume_s_server_and_the_guest_is_asked_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (node, id, provider, plane) = with_a_volume_of_a_plane(dir.path());
    let before = forwards(&node, id);
    provider.serving.lock().clear();
    assert_eq!(plane.revive_servers().unwrap().started, 1);
    assert_eq!(forwards(&node, id), before);
    node.engine().live_servers_moved(plane.take_moved());
    assert_eq!(node.engine().mend_networks(), 1);
    let after = forwards(&node, id);
    assert_eq!((after.len(), after[0].0), (1, before[0].0));
    assert_ne!(after[0].1, before[0].1);
    has_its_network(&node, id);
    assert!(node.guest.script.lock().mounted_again.is_empty());
    assert_eq!(node.engine().mend_networks(), 0, "once");
    // A sandbox that ended meanwhile is owed nothing.
    node.engine().kill(id, mutation()).unwrap();
    node.engine().live_servers_moved([id]);
    assert_eq!(node.engine().mend_networks(), 1);
}

/// What the open admission of the run of `id` forwards.
fn forwards(node: &FakeNode, id: SandboxId) -> Vec<(u16, u16)> {
    let (at, admission) = standing(&node.engine().core, &id).unwrap().unwrap();
    assert_eq!(at, AdmissionPhase::Open);
    admission.forwards
}

fn snapshot(node: &FakeNode, id: SandboxId) {
    let request = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    node.engine().snapshot(id, request).unwrap();
}

/// The pause was refused before anything was closed: a program of the guest that talks to the
/// world does not hear of it.
#[test]
fn a_pause_that_a_busy_volume_refuses_cuts_no_connection() {
    let dir = tempfile::tempdir().unwrap();
    let (node, id, _) = with_a_volume(dir.path());
    let before = gates(&node);
    node.guest.script.lock().busy.push(id);
    node.engine().pause(id, pause_request()).unwrap_err();
    assert_eq!(gates(&node), before);
    has_its_network(&node, id);
    assert_eq!(node.engine().mend_networks(), 0, "nothing is owed");
}

#[test]
fn a_guest_that_did_not_mount_its_volume_again_is_asked_until_it_has() {
    let dir = tempfile::tempdir().unwrap();
    let (node, id, _) = with_a_volume(dir.path());
    let mark = gates(&node);
    // The capture's own ask and the next pass's get no answer.
    node.guest.script.lock().mount_again_fails = 2;
    snapshot(&node, id);
    let mounted_again = || node.guest.script.lock().mounted_again.clone();
    let now = Instant::now();
    assert_eq!(node.engine().mend_networks_at(now), 0);
    assert!(mounted_again().is_empty());
    assert_eq!(node.engine().mend_networks_at(now), 0, "not due yet");
    assert_eq!(node.engine().mend_networks_at(now + AGAIN.0), 1);
    assert_eq!(mounted_again(), [(id, 1, 0)]);
    assert_eq!(gates(&node), mark, "its network was never touched");
    assert_eq!(node.engine().mend_networks_at(now + 2 * AGAIN.1), 0);

    // A run that ended is owed nothing.
    node.guest.script.lock().mount_again_fails = 1;
    snapshot(&node, id);
    node.engine().kill(id, mutation()).unwrap();
    assert_eq!(node.engine().mend_networks(), 1);
    assert_eq!(mounted_again().len(), 1);
}

/// The port of a server that was released may be another sandbox's by now.
#[test]
fn a_volume_whose_server_does_not_come_back_is_forwarded_nowhere_until_it_does() {
    let dir = tempfile::tempdir().unwrap();
    let (node, id, provider) = with_a_volume(dir.path());
    let before = forwards(&node, id);
    let core = &node.engine().core;
    core.mounts.release_servers(id).unwrap();
    let fails = || {
        let error = crate::EngineError::invalid("the store does not answer");
        agentrun_error::BoxError::new(error)
    };
    provider.failures.lock().extend([fails(), fails()]);
    // The pause closes its network and fails: the run goes on.
    let capture = FakeFault::CaptureFails(agentrun_vmm_driver::Disposition::NotApplied);
    node.host.inject(capture);
    node.engine().pause(id, pause_request()).unwrap_err();
    assert_eq!(forwards(&node, id), [], "its network opened without");
    has_its_network(&node, id);
    let mark = gates(&node);

    let now = Instant::now();
    assert_eq!(node.engine().mend_networks_at(now), 0, "it fails again");
    assert_eq!(gates(&node), mark, "and costs the guest no connection");
    assert_eq!(node.engine().mend_networks_at(now + AGAIN.0), 1);
    let after = forwards(&node, id);
    assert_eq!((after.len(), after[0].0), (1, before[0].0));
    assert_ne!(after[0].1, before[0].1, "another server");
    has_its_network(&node, id);
    let script = node.guest.script.lock();
    assert_eq!(script.mounted_again, [(id, 1, 0)]);
}

#[test]
fn a_run_that_a_failed_pause_cut_off_gets_its_network_and_then_its_volumes_again() {
    let dir = tempfile::tempdir().unwrap();
    let (node, id, _) = with_a_volume(dir.path());
    let before = forwards(&node, id);
    assert_eq!(before.len(), 1);
    cut_off_by_a_pause(&node, id);
    let mounted_again = || node.guest.script.lock().mounted_again.clone();
    assert!(mounted_again().is_empty(), "nothing serves its volume");

    let now = Instant::now();
    assert_eq!(node.engine().mend_networks_at(now), 0, "refused again");
    assert_eq!(phase(&node, id), BindingPhase::Pending);
    refuse(&node, false);
    // A call that holds the sandbox is not waited for.
    let at = now + AGAIN.0;
    let held = node.engine().core.locks.try_acquire(id).unwrap();
    assert_eq!(node.engine().mend_networks_at(at), 0);
    drop(held);
    assert_eq!(node.engine().mend_networks_at(at + super::EVERY), 1);
    has_its_network(&node, id);
    // Its server stood all the while, and its forward leads there.
    assert_eq!(forwards(&node, id), before);
    assert_eq!(mounted_again(), vec![(id, 1, 0)]);
    assert_eq!(node.engine().mend_networks_at(at + 2 * AGAIN.1), 0);
}

#[test]
fn a_run_with_no_network_gets_one_after_a_restart_or_by_a_pause_and_a_resume() {
    let (mut node, id) = node();
    cut_off_by_a_pause(&node, id);
    refuse(&node, false);
    node.restart();
    assert_eq!(phase(&node, id), BindingPhase::Pending);
    assert_eq!(node.engine().mend_networks(), 1);
    has_its_network(&node, id);

    cut_off_by_a_pause(&node, id);
    refuse(&node, false);
    pause_and_resume(&node, id);
    has_its_network(&node, id);
    assert_eq!(node.engine().mend_networks(), 0, "nothing is owed");
}

#[test]
fn an_admission_the_plane_does_not_take_back_after_a_restart_is_stated_again() {
    let (mut node, id) = node();
    let mark = gates(&node);
    refuse(&node, true);
    node.restart();
    assert_eq!(phase(&node, id), BindingPhase::Pending);
    refuse(&node, false);
    let admitted = node.network.admitted.lock().len();
    assert_eq!(node.engine().mend_networks(), 1);
    // The same admission: what its worker serves of it goes on.
    assert_eq!(node.network.admitted.lock().len(), admitted + 1);
    assert_eq!(gates(&node), mark);
    has_its_network(&node, id);
}

#[test]
fn a_run_whose_slot_is_gone_goes_on_as_another_that_has_one() {
    let (mut node, id) = node();
    refuse(&node, true);
    node.restart();
    assert_eq!(phase(&node, id), BindingPhase::Pending);
    let of = |node: &FakeNode| {
        let view = node.engine().get(id).unwrap();
        (view.state(), view.generation().0)
    };
    let before = of(&node);
    assert_eq!(before.0, NodeState::Running);

    // It cannot be captured now: it runs on, and the next pass asks again.
    node.network.lost_slots.store(before.1, Ordering::SeqCst);
    refuse(&node, false);
    let fails = FakeFault::CaptureFails(agentrun_vmm_driver::Disposition::NotApplied);
    node.host.inject(fails);
    let now = Instant::now();
    assert_eq!(node.engine().mend_networks_at(now), 0);
    assert_eq!(of(&node), before);

    let later = now + AGAIN.1;
    assert_eq!(node.engine().mend_networks_at(later), 1);
    assert_eq!(of(&node), (NodeState::Running, before.1 + 1));
    has_its_network(&node, id);
    assert_eq!(node.engine().mend_networks_at(later + 2 * AGAIN.1), 0);
    assert_eq!(of(&node), (NodeState::Running, before.1 + 1), "once");
}

#[test]
fn a_binding_that_an_update_closed_is_not_opened_again_for_its_run() {
    let (mut node, id) = node();
    node.network.fail_steps.lock().push(PolicyStep::Publish);
    node.engine()
        .update_network_policy(id, update(1, OTHER))
        .unwrap_err();
    node.network.fail_steps.lock().clear();
    node.restart();
    node.engine().mend_networks();
    assert_eq!(phase(&node, id), BindingPhase::Closed);
    assert!(gates(&node).is_empty());
}

#[test]
fn a_pass_takes_the_longest_waiting_and_one_not_done_waits_twice_as_long() {
    let mends = NetworkMends::default();
    let first = sandbox();
    mends.owe(first);
    let others: Vec<SandboxId> = (0..MOST).map(|_| sandbox()).collect();
    for other in &others {
        mends.owe(*other);
    }
    let now = Instant::now();
    let taken = mends.due(now, MOST);
    assert_eq!((taken.len(), taken[0]), (MOST, first));
    assert_eq!(mends.due(now, MOST).len(), 1, "the one that did not fit");
    for other in &others {
        mends.done(other);
    }
    let mut at = now;
    for wait in [1, 2, 4, 8, 16, 30, 30] {
        let wait = Duration::from_secs(wait);
        assert!(
            mends
                .due(at + wait - Duration::from_millis(1), MOST)
                .is_empty()
        );
        at += wait;
        assert_eq!(mends.due(at, MOST), [first]);
    }
    mends.done(&first);
    assert!(mends.due(at + AGAIN.1, MOST).is_empty());
}
