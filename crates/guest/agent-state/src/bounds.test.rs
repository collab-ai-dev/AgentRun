use super::*;

#[test]
fn the_defaults_need_9044_descriptors() {
    assert_eq!(AgentBounds::DEFAULT.descriptor_need(), 9044);
    assert_eq!(AgentBounds::default(), AgentBounds::DEFAULT);
}

#[test]
fn the_descriptor_need_follows_the_bounds() {
    let small = AgentBounds {
        live_processes: 10,
        forwards: 2,
        watches: 1,
        open_transfers: 1,
        ..AgentBounds::DEFAULT
    };
    assert_eq!(small.descriptor_need(), 80 + 6 + 1 + 1 + 4);
}

#[test]
fn a_ring_floor_is_below_its_most() {
    let bounds = AgentBounds::DEFAULT;
    assert!(bounds.ring_floor < bounds.ring_max);
    assert!(bounds.remembered_answer_max < bounds.remembered_bytes);
}
