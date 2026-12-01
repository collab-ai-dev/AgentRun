//! The milestone's slice end to end on the simulated backend, each guest reached through the
//! node's agent link: create by boot, pause, a `SIGKILL` of the control process, adoption at
//! restart, a local resume under a new execution, snapshot, rollback, resize to 2 vCPUs, kill;
//! the charge goes back only when the VMM's exit is seen.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_node::{KillOutcome, PauseRequest, ResizeRequest, RollbackRequest, SnapshotRequest};
use agentrun_node_store::NodeState;
use support::{Node, mutation, sandbox};

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

#[test]
fn the_slice_runs_on_the_simulated_backend() {
    let mut node = Node::new();
    let id = sandbox();
    let created = node.engine().create(node.resizable_request(id)).unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    let first_execution = created.sandbox.execution_id().unwrap();
    let first_vmm = created.sandbox.backend_id().unwrap();
    assert_eq!(node.live_vmms(), vec![first_vmm]);

    // Pause: the VMM ends; what the row gave up stays charged until its exit is taken.
    let paused = node.engine().pause(id, pause()).unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    assert!(node.live_vmms().is_empty());
    node.engine().run_chores();
    let view = node.engine().ledger_view();
    assert!(view.exiting.is_zero());
    assert_eq!(
        view.committed.sandboxes(),
        0,
        "a paused row is charged its disk alone"
    );

    // A SIGKILL of the control process, and its restart.
    node.restart();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);

    // A local resume under a new execution: the guest took a fresh seed.
    let resumed = node.engine().resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_ne!(resumed.execution_id().unwrap(), first_execution);
    let resumed_vmm = resumed.backend_id().unwrap();
    let guest = node.host.guest(resumed_vmm).unwrap();
    assert_eq!(guest.seeds_taken(), 1);

    // The running guest survives a restart: its VMM is adopted by its claim.
    node.restart();
    let adopted = node.engine().get(id).unwrap();
    assert_eq!(adopted.state(), NodeState::Running);
    assert_eq!(adopted.backend_id(), Some(resumed_vmm));
    assert_eq!(node.engine().live_vms().len(), 1);

    let snapshot = node
        .engine()
        .snapshot(
            id,
            SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap();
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
    assert_ne!(
        rolled.backend_id(),
        Some(resumed_vmm),
        "a new VM replaced the old"
    );
    assert_eq!(node.live_vmms().len(), 1);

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
    assert_eq!(node.engine().get(id).unwrap().size().vcpus(), 2);
    // The resize reached the guest's agent through the node's link.
    let guest = node.host.guest(rolled.backend_id().unwrap()).unwrap();
    assert_eq!(guest.online_vcpus(), Some(2));

    let killed = node.engine().kill(id, mutation()).unwrap();
    assert!(matches!(killed, KillOutcome::Ended(_)));
    assert!(node.live_vmms().is_empty());
    node.engine().run_chores();
    let view = node.engine().ledger_view();
    assert!(view.committed.is_zero());
    assert!(view.exiting.is_zero());
    assert_eq!(node.engine().launches_admitted(), 0);
}

#[test]
fn a_running_vmm_that_dies_while_the_node_is_down_quarantines_its_row() {
    let mut node = Node::new();
    let id = node.create();
    let vmm = node.engine().get(id).unwrap().backend_id().unwrap();
    // A running row with no VMM at the restart is quarantined; a kill is its one exit.
    node.crash();
    node.host.crash(vmm);
    node.boot();
    assert_eq!(
        node.engine().get(id).unwrap().state(),
        NodeState::Quarantined
    );
    node.engine().kill(id, mutation()).unwrap();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
}

#[test]
fn a_vmm_that_exits_ends_its_run_through_the_exit_watch() {
    let node = Node::new();
    let id = node.create();
    let vmm = node.engine().get(id).unwrap().backend_id().unwrap();
    node.host.crash(vmm);
    assert!(node.engine().run_chores() >= 1);
    let ended = node.engine().get(id).unwrap();
    assert_eq!(ended.state(), NodeState::Ended);
    assert_eq!(ended.end_reason(), Some("vmm_exited"));
    assert!(node.engine().ledger_view().committed.is_zero());
}
