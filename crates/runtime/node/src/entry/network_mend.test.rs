#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use agentrun_net::AdmissionPhase;

use super::{AGAIN, MOST, NetworkMends};
use crate::entry::admit::standing;
use crate::entry::reads::BindingPhase;
use crate::kp::{Point, hook};
use crate::subsystems::PolicyStep;
use crate::testing::{FakeNode, mutation, networked, sandbox};
use crate::{NetworkBinding, PolicyUpdate};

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

fn pause_and_resume(node: &FakeNode, id: SandboxId) {
    let pause = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(id, pause).unwrap();
    node.engine().resume(id, mutation()).unwrap();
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
    let pause = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(id, pause).unwrap();
    assert_eq!(node.engine().mend_networks(), 1);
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
