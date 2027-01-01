use super::*;

#[test]
fn the_descriptor_need_follows_the_bounds() {
    let small = AgentBounds {
        connections: 3,
        recovery_connections: 1,
        node_connections: 2,
        node_recovery_connections: 1,
        live_processes: 10,
        forwards: 2,
        watches: 1,
        open_transfers: 1,
        ..AgentBounds::DEFAULT
    };
    assert_eq!(
        small.descriptor_need(5),
        (10 * 8 + 2 * 3 + 4 + 3 + 1 + 1 + 5 * 3 + 128)
    );
    assert_eq!(AgentBounds::default(), AgentBounds::DEFAULT);
}

/// The streams that a node opens for a sandbox's clients leave places for what it asks itself.
#[test]
fn clients_cannot_take_every_place() {
    let clients = agentrun_guest_wire::transport::CLIENT_STREAMS as usize;
    assert!(clients < AgentBounds::DEFAULT.connections);
}

#[test]
fn every_job_with_a_thread_of_its_own_is_counted() {
    let bounds = AgentBounds::DEFAULT;
    assert_eq!(bounds.threads(16, 4), 16 + 4 + 2 + 2 + 4);
}

#[test]
fn a_floor_is_below_its_most() {
    let bounds = AgentBounds::DEFAULT;
    assert!(bounds.ring_floor < bounds.ring_max);
    assert!(bounds.input_floor < bounds.process_input_bytes);
    assert!(bounds.process_input_bytes < bounds.input_past_floor);
    assert!(bounds.remembered_answer_max < bounds.remembered_bytes);
}
