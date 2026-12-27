#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_error::ErrorExt as _;
use agentrun_identity::SandboxId;

use crate::testing::{FakeNode, mutation, networked, sandbox};

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
/// A range of seven marks: the first take reserves them all, so a restart spends it.
const SEVEN: (u32, u32) = (0x8000_0000, 0xffff_fff8);
/// A range of 4095 marks: a restart burns one block of 1024 and leaves the rest.
const WIDE: (u32, u32) = (0x8000_0000, 0xffff_f000);

/// A node whose native marks are `range`.
fn node_with(range: (u32, u32)) -> FakeNode {
    let mut node = FakeNode::new();
    node.settings.native_marks = range;
    node.restart();
    node
}

fn create(node: &FakeNode) -> Result<SandboxId, crate::EngineError> {
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .map(|_| id)
}

fn epoch_of(node: &FakeNode, id: SandboxId) -> Vec<u64> {
    node.network
        .open_of(id)
        .iter()
        .map(|admission| admission.epoch)
        .collect()
}

fn network_unavailable(error: &crate::EngineError) -> bool {
    error.status_code()
        == agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::NetworkUnavailable)
}

/// Spends the seven marks with two guests kept running.
fn spend(node: &FakeNode) -> Vec<SandboxId> {
    let mut kept = Vec::new();
    for at in 0..7 {
        let id = create(node).unwrap();
        if at < 2 {
            kept.push(id);
        } else {
            node.engine().kill(id, mutation()).unwrap();
        }
    }
    kept
}

#[test]
fn spent_marks_refuse_a_create_and_the_next_start_retires_the_epoch() {
    let mut node = node_with(SEVEN);
    let kept = spend(&node);
    let refused = create(&node).unwrap_err();
    assert!(network_unavailable(&refused), "{refused}");
    assert!(!node.engine().traffic_degraded());

    node.restart();
    assert!(!node.engine().traffic_degraded());
    assert_eq!(node.network.proofs.load(Ordering::SeqCst), 1);
    // The kept guests were closed in the spent epoch and admitted again in the next.
    for id in &kept {
        assert_eq!(epoch_of(&node, *id), vec![2], "{id}");
    }
    let stored = node.engine().store().shards()[0]
        .read(|view| view.marks())
        .unwrap()
        .unwrap();
    assert_eq!(stored.epoch, 2);
    assert!(stored.retiring.is_empty());
    let next = create(&node).unwrap();
    assert_eq!(epoch_of(&node, next), vec![2]);
}

/// A range of 31 marks, whose last two are for sandboxes that start.
const SMALL: (u32, u32) = (0x8000_0000, 0xffff_ffe0);

#[test]
fn the_last_marks_are_for_sandboxes_that_start_and_not_for_policy_updates() {
    let node = node_with(SMALL);
    node.network.transfers.store(true, Ordering::Release);
    let id = create(&node).unwrap();
    let other = |to: u64| {
        let digest = format!("sha256:{to:064x}");
        let update = crate::PolicyUpdate {
            mutation: mutation(),
            expected_revision: to - 1,
            binding: crate::NetworkBinding {
                policy_digest: digest,
                stated: None,
            },
            budget: Duration::from_secs(5),
        };
        node.engine().update_network_policy(id, update)
    };
    for _ in 0..27 {
        let other = create(&node).unwrap();
        node.engine().kill(other, mutation()).unwrap();
    }
    // Three are left: one update takes one, and the next is refused.
    other(2).unwrap();
    let refused = other(3).unwrap_err();
    assert!(network_unavailable(&refused), "{refused}");
    assert!(
        refused.to_string().contains("kept for sandboxes"),
        "{refused}"
    );
    assert_eq!(epoch_of(&node, id).len(), 1, "the network that stood stays");
    for _ in 0..2 {
        create(&node).unwrap();
    }
    assert!(network_unavailable(&create(&node).unwrap_err()));
}

#[test]
fn a_guest_that_the_next_epoch_does_not_admit_at_once_is_admitted_later() {
    let mut node = node_with(SEVEN);
    let kept = spend(&node);
    node.network.refuse_admit.store(true, Ordering::SeqCst);
    node.restart();
    assert!(!node.engine().traffic_degraded(), "the epoch is retired");
    for id in &kept {
        let view = node.engine().network_binding(*id).unwrap();
        assert_eq!(view.phase, crate::BindingPhase::Pending);
    }
    node.network.refuse_admit.store(false, Ordering::SeqCst);
    assert_eq!(node.engine().mend_networks(), kept.len());
    for id in &kept {
        assert_eq!(epoch_of(&node, *id), vec![2], "{id}");
    }
}

#[test]
fn a_held_socket_fails_the_proof_and_the_retry_finishes_once_it_closes() {
    let mut node = node_with(SEVEN);
    let kept = spend(&node);
    node.network.held_sockets.store(1, Ordering::SeqCst);
    node.restart();
    // The epoch stays retiring: no admission opens, and the node says its traffic is degraded.
    assert!(node.engine().traffic_degraded());
    for id in &kept {
        assert!(node.network.open_of(*id).is_empty(), "{id}");
    }
    let refused = create(&node).unwrap_err();
    assert!(network_unavailable(&refused), "{refused}");
    let stored = node.engine().store().shards()[0]
        .read(|view| view.marks())
        .unwrap()
        .unwrap();
    assert_eq!(stored.retiring, vec![1]);

    // The holder closes its socket: the retry finishes the retirement.
    node.network.held_sockets.store(0, Ordering::SeqCst);
    let until = Instant::now() + Duration::from_secs(10);
    while node.engine().traffic_degraded() {
        assert!(
            Instant::now() < until,
            "the retry did not finish the retirement"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(node.network.proofs.load(Ordering::SeqCst) >= 2);
    for id in &kept {
        assert_eq!(epoch_of(&node, *id), vec![2], "{id}");
    }
    let next = create(&node).unwrap();
    assert_eq!(epoch_of(&node, next), vec![2]);
}

#[test]
fn a_restart_that_spends_the_range_retires_it_and_one_with_marks_left_does_not() {
    // One block of a wide range is burnt: the epoch goes on.
    let mut wide = node_with(WIDE);
    let id = create(&wide).unwrap();
    wide.restart();
    assert_eq!(wide.network.proofs.load(Ordering::SeqCst), 0);
    assert_eq!(epoch_of(&wide, id), vec![1]);

    // The block of seven marks is the whole range: the restart spends it and retires it.
    let mut narrow = node_with(SEVEN);
    let id = create(&narrow).unwrap();
    narrow.restart();
    assert_eq!(narrow.network.proofs.load(Ordering::SeqCst), 1);
    assert_eq!(epoch_of(&narrow, id), vec![2]);
    assert!(!narrow.engine().traffic_degraded());
}

#[test]
fn a_socket_that_closes_within_the_proof_s_settle_leaves_no_epoch_retiring() {
    let mut node = node_with(SEVEN);
    let kept = spend(&node);
    node.network.held_sockets.store(1, Ordering::SeqCst);
    // The holder closes its socket a moment after the cut, well within the settle.
    let network = std::sync::Arc::clone(&node.network);
    let closer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        network.held_sockets.store(0, Ordering::SeqCst);
    });
    node.restart();
    closer.join().unwrap();
    // The start retired the epoch itself: no retry, no degraded traffic.
    assert!(!node.engine().traffic_degraded());
    assert!(node.network.proofs.load(Ordering::SeqCst) >= 2);
    assert!(super::PROOF_SETTLE >= Duration::from_secs(1));
    for id in &kept {
        assert_eq!(epoch_of(&node, *id), vec![2], "{id}");
    }
}

/// A network process whose serving a test sets.
#[derive(Debug, Default)]
struct WatchedNet {
    unserved: std::sync::atomic::AtomicBool,
}

impl crate::subsystems::SessionActivity for WatchedNet {
    fn has_open_session(&self, _sandbox: SandboxId) -> bool {
        false
    }

    fn last_session_close_ms(&self, _sandbox: SandboxId) -> Option<i64> {
        None
    }

    fn unserved(&self) -> bool {
        self.unserved.load(Ordering::SeqCst)
    }
}

#[test]
fn a_network_process_unserved_past_its_grace_degrades_the_traffic_until_it_serves() {
    let mut node = FakeNode::new();
    let net = std::sync::Arc::new(WatchedNet::default());
    node.sessions = Some(std::sync::Arc::clone(&net) as _);
    node.restart();
    assert!(!node.engine().traffic_degraded());
    net.unserved.store(true, Ordering::SeqCst);
    assert!(node.engine().traffic_degraded());
    net.unserved.store(false, Ordering::SeqCst);
    assert!(!node.engine().traffic_degraded());
}
