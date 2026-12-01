use super::*;

#[test]
fn the_runtime_has_2_to_8_workers() {
    assert_eq!(workers(1), 2);
    assert_eq!(workers(4), 4);
    assert_eq!(workers(64), 8);
}

#[test]
fn the_management_port_holds_little() {
    let bounds = management_bounds();
    assert_eq!(bounds.connections, 4);
    assert!(bounds.jobs < agentrun_agent_state::AgentBounds::DEFAULT.jobs);
}
