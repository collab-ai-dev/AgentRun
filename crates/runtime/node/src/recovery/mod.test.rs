use std::panic::{AssertUnwindSafe, catch_unwind};

use agentrun_node_store::NodeState;

use crate::kp::{Crash, Point, hook};
use crate::testing::FakeNode;

#[test]
fn a_restart_killed_at_the_adoption_of_a_vmm_leaves_it_to_the_next_restart() {
    let mut node = FakeNode::new();
    let id = node.create();
    let before = node.engine().get(id).unwrap();
    node.crash();
    let reached = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&reached);
    hook::arm(move |point, _| {
        seen.lock().push(point);
        point == Point::Named("AD1")
    });
    let restarted = node.open();
    let crashed = catch_unwind(AssertUnwindSafe(|| restarted.start()));
    hook::disarm();
    assert!(
        crashed.unwrap_err().downcast_ref::<Crash>().is_some(),
        "the restart did not die at its adoption"
    );
    assert_eq!(reached.lock().last(), Some(&Point::Named("AD1")));
    restarted.halt();
    // The VMM still runs; the next restart takes inventory again and adopts it.
    assert_eq!(node.host.live_of(id).len(), 1);
    node.boot();
    let after = node.engine().get(id).unwrap();
    assert_eq!(after.state(), NodeState::Running);
    assert_eq!(after.execution_id(), before.execution_id());
    assert_eq!(after.backend_id(), before.backend_id());
}
