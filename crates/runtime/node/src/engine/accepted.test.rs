#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::Uuid;
use agentrun_launch::MemoryReading;
use agentrun_node_store::NodeState;

use super::*;
use crate::subsystems::TemplateHooks;
use crate::testing::{FakeNode, sandbox, tenant};

const GIB: u64 = 1 << 30;

fn op() -> OperationId {
    OperationId::from_uuid(Uuid::now_v7())
}

fn placed(node: &FakeNode, operation: OperationId) -> PlacedCreate {
    PlacedCreate {
        operation,
        tenant: tenant(),
        charge: node.charge_of_boot(),
        guest_mib: 2_048,
        class: SandboxClass::LatencySensitive,
        builds_stock: false,
        restores: false,
    }
}

#[test]
fn an_accepted_create_holds_its_room_until_its_row_is_charged() {
    let node = FakeNode::new();
    let engine = node.engine();
    let charge = node.charge_of_boot();
    let before = engine.capacity_revision();
    let operation = op();
    let accepted = engine.accept_create(&placed(&node, operation)).unwrap();
    assert!(accepted.revision() > before);
    // The tenant holds it already, and the node states it from that revision on.
    let (_, standing) = engine.node_standing(false);
    assert!(standing.revision >= accepted.revision());
    assert_eq!(standing.view.held(), Some(charge));
    assert_eq!(standing.tenants, [(tenant(), charge)]);

    let mut request = node.boot_request(sandbox());
    request.placement_operation_id = Some(operation);
    let created = engine.create(request).unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    let view = engine.ledger_view();
    assert_eq!((view.committed, view.accepted), (charge, Charge::ZERO));
    // The room only changed its kind: nothing a scheduler was told moved.
    assert_eq!(engine.capacity_revision(), standing.revision);
    drop(accepted);
    assert_eq!(engine.ledger_view().committed, charge);
}

#[test]
fn a_create_that_never_started_gives_everything_back() {
    let node = FakeNode::new();
    let engine = node.engine();
    let memory = engine.core.host_memory.reserved_bytes();
    let accepted = engine.accept_create(&placed(&node, op())).unwrap();
    assert!(engine.core.host_memory.reserved_bytes() > memory);
    let revision = accepted.revision();
    drop(accepted);
    assert_eq!(engine.core.host_memory.reserved_bytes(), memory);
    assert_eq!(engine.ledger_view().held(), Some(Charge::ZERO));
    assert!(engine.capacity_revision() > revision);
}

#[test]
fn what_the_node_cannot_start_it_does_not_accept() {
    let node = FakeNode::new();
    let engine = node.engine();
    let operation = op();
    let mut big = placed(&node, operation);
    big.charge = engine
        .settings()
        .ceiling
        .checked_add(&Charge::new(1, 0, 0, 0, 0))
        .unwrap();
    assert_eq!(
        engine.accept_create(&big).unwrap_err().code(),
        RefusalCode::StaticInfeasible
    );
    // The host has 1 GiB left: the ledger has the room, the memory has not.
    engine.record_memory(&MemoryReading {
        total_bytes: 256 * GIB,
        available_bytes: GIB,
        ..MemoryReading::default()
    });
    assert_eq!(
        engine
            .accept_create(&placed(&node, operation))
            .unwrap_err()
            .code(),
        RefusalCode::CapacityUnavailable
    );
    assert_eq!(engine.ledger_view().held(), Some(Charge::ZERO));
    engine.hold_drain("maintenance").unwrap();
    assert_eq!(
        engine
            .accept_create(&placed(&node, operation))
            .unwrap_err()
            .code(),
        RefusalCode::NodeDraining
    );
}

#[test]
fn accepted_creates_never_pass_the_ceiling() {
    let node = FakeNode::new();
    let engine = node.engine();
    let mut held = Vec::new();
    let refused = loop {
        match engine.accept_create(&placed(&node, op())) {
            Ok(accepted) => held.push(accepted),
            Err(refusal) => break refusal,
        }
    };
    assert_eq!(refused.code(), RefusalCode::CapacityUnavailable);
    assert!(!held.is_empty());
    assert!(engine.ledger_view().held_and_offered_fit());
    // One that never starts leaves its place to the next at once.
    held.pop();
    held.push(engine.accept_create(&placed(&node, op())).unwrap());
}

/// The node of one is full of the stock it builds, and says so while the build runs.
#[test]
fn a_build_of_stock_is_not_refused_for_the_room_it_holds_itself() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.ceiling = Charge::new(1, 1_000_000, 10_000_000, 100_000_000, 8);
        settings.warm_max_fraction = 1.0;
    });
    let engine = node.engine();
    let operation = op();
    let stock = PlacedCreate {
        builds_stock: true,
        ..placed(&node, operation)
    };
    let _accepted = engine.accept_create(&stock).unwrap();
    assert_eq!(engine.pressure(), PressureLevel::Critical);
    let id = sandbox();
    let mut create = node.boot_request(id);
    create.placement_operation_id = Some(operation);
    engine
        .build_warm(crate::WarmBuildRequest {
            create,
            key: "k".to_owned(),
            network_open: false,
        })
        .unwrap();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Warm);
    // To the next one the stock is what fills the node.
    let next = PlacedCreate {
        operation: op(),
        ..stock
    };
    assert_eq!(
        engine.accept_create(&next).unwrap_err().code(),
        RefusalCode::CapacityUnavailable
    );
}

#[test]
fn equal_revisions_state_equal_rooms() {
    let node = FakeNode::new();
    let engine = node.engine();
    let read = || engine.node_standing(false);
    let first = read();
    assert_eq!(read(), first);
    let accepted = engine.accept_create(&placed(&node, op())).unwrap();
    let second = read();
    assert!(second.1.revision > first.1.revision);
    // The host's standing is stated under the revision too.
    engine.hold_drain("maintenance").unwrap();
    let third = read();
    assert!(third.0.draining);
    assert!(third.1.revision > second.1.revision);
    assert_eq!(third.1.view, second.1.view);
    drop(accepted);
    assert!(read().1.revision > third.1.revision);
}

#[test]
fn an_accepted_restore_holds_a_place_of_the_gate_until_it_is_over() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.max_concurrent_restores = 1;
    });
    let engine = node.engine();
    let restore = |restores| PlacedCreate {
        restores,
        ..placed(&node, op())
    };
    let accepted = engine.accept_create(&restore(true)).unwrap();
    assert!(accepted.holds_place());
    let committed = engine.ledger_view().accepts;
    let refused = engine.accept_create(&restore(true)).unwrap_err();
    assert_eq!(refused.code(), RefusalCode::CapacityUnavailable);
    assert_eq!(engine.ledger_view().accepts, committed, "it holds no room");
    // A boot takes no place.
    assert!(!engine.accept_create(&restore(false)).unwrap().holds_place());
    drop(accepted);
    assert_eq!(engine.restores_held(), 0);
    assert!(engine.accept_create(&restore(true)).is_ok());
}
