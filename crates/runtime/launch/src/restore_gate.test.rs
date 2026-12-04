use super::*;

#[test]
fn a_gate_holds_exactly_its_bound_and_refuses_the_next_as_capacity() {
    let mut gate = RestoreGate::new(2).unwrap();
    let a = gate.try_enter(GateEntry::Restore).unwrap();
    let _b = gate.try_enter(GateEntry::Take).unwrap();
    assert_eq!(gate.held(), 2);
    for entry in [GateEntry::Restore, GateEntry::Take] {
        let refusal = gate.try_enter(entry).unwrap_err();
        assert_eq!(refusal.code(), crate::RefusalCode::CapacityUnavailable);
        assert_eq!(
            refusal.detail(),
            "RESTORE_GATE_FULL: 2 restores held, at most 2"
        );
    }
    assert_eq!(gate.leave(a), None);
    assert_eq!(gate.held(), 1);
    assert!(gate.try_enter(GateEntry::Restore).is_ok());
}

#[test]
fn a_bound_of_zero_is_refused() {
    assert!(RestoreGate::new(0).is_err());
    assert_eq!(RestoreGate::new(1).unwrap().limit(), 1);
}

#[test]
fn a_child_is_placed_at_once_where_the_gate_has_room() {
    let mut gate = RestoreGate::new(1).unwrap();
    let ChildEntry::Placed(place) = gate.enter_child() else {
        panic!("the gate has room");
    };
    assert_eq!(gate.held(), 1);
    assert_eq!(gate.waiting(), 0);
    assert_eq!(gate.leave(place), None);
}

#[test]
fn a_waiting_child_gets_the_next_place_oldest_first() {
    let mut gate = RestoreGate::new(2).unwrap();
    let a = gate.try_enter(GateEntry::Restore).unwrap();
    let b = gate.try_enter(GateEntry::Restore).unwrap();
    let ChildEntry::Waiting(first) = gate.enter_child() else {
        panic!("the gate is full");
    };
    let ChildEntry::Waiting(second) = gate.enter_child() else {
        panic!("the gate is full");
    };
    assert_eq!(gate.waiting(), 2);

    // The freed place goes to the oldest child, not to a restore.
    let handoff = gate.leave(a).unwrap();
    assert_eq!(handoff.ticket, first);
    assert_eq!(gate.held(), 2);
    assert_eq!(gate.waiting(), 1);
    assert!(gate.try_enter(GateEntry::Restore).is_err());

    let next = gate.leave(b).unwrap();
    assert_eq!(next.ticket, second);
    assert_eq!(gate.waiting(), 0);
    assert_eq!(gate.leave(handoff.place), None);
    assert_eq!(gate.held(), 1);
    assert!(gate.try_enter(GateEntry::Restore).is_ok());
    assert_eq!(gate.leave(next.place), None);
}

#[test]
fn a_waiting_child_refuses_restores_but_not_takes_with_room() {
    let mut gate = RestoreGate::new(1).unwrap();
    let held = gate.try_enter(GateEntry::Take).unwrap();
    let ChildEntry::Waiting(ticket) = gate.enter_child() else {
        panic!("the gate is full");
    };
    // Make room without handing it over: the child cancels and comes back.
    assert!(gate.cancel_child(ticket));
    assert!(!gate.cancel_child(ticket));
    let ChildEntry::Waiting(ticket) = gate.enter_child() else {
        panic!("the gate is still full");
    };
    let handoff = gate.leave(held).unwrap();
    assert_eq!(handoff.ticket, ticket);
    assert_eq!(gate.held(), 1);
    gate.leave(handoff.place);
    assert_eq!(gate.held(), 0);
}

#[test]
fn a_restore_is_refused_while_a_child_waits_on_a_gate_with_room() {
    let mut gate = RestoreGate::new(3).unwrap();
    let a = gate.try_enter(GateEntry::Restore).unwrap();
    let b = gate.try_enter(GateEntry::Restore).unwrap();
    let c = gate.try_enter(GateEntry::Restore).unwrap();
    let ChildEntry::Waiting(first) = gate.enter_child() else {
        panic!("full");
    };
    let ChildEntry::Waiting(second) = gate.enter_child() else {
        panic!("full");
    };
    let handoff = gate.leave(a).unwrap();
    assert_eq!(handoff.ticket, first);
    // The second child cancels: one place is still held by each of b, c and the first child.
    assert!(gate.cancel_child(second));
    gate.leave(b);
    // Room, and no child waits: restores are admitted again.
    assert!(gate.try_enter(GateEntry::Restore).is_ok());
    let ChildEntry::Waiting(third) = gate.enter_child() else {
        panic!("full");
    };
    let refusal = gate.try_enter(GateEntry::Restore).unwrap_err();
    assert!(refusal.detail().starts_with("RESTORE_GATE_FULL"));
    let handoff = gate.leave(c).unwrap();
    assert_eq!(handoff.ticket, third);
}

#[test]
fn places_and_tickets_are_numbered_uniquely() {
    let mut gate = RestoreGate::new(4).unwrap();
    let a = gate.try_enter(GateEntry::Restore).unwrap();
    let b = gate.try_enter(GateEntry::Take).unwrap();
    assert_ne!(a.id(), b.id());
    let ChildEntry::Placed(c) = gate.enter_child() else {
        panic!("room");
    };
    assert_ne!(c.id(), a.id());
    assert_ne!(c.id(), b.id());
}
