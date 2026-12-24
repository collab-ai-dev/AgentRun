use agentrun_scheduling::{PlacementConstraints, ResourceVector, UnixMs};

use super::*;
use crate::engine::{CreateKind, PlaceRequest};
use crate::testkit;

fn operation(n: u8) -> OperationId {
    OperationId::from_uuid(agentrun_identity::Uuid::from_bytes([n; 16]))
}

fn create(n: u8, tenant: usize) -> Create {
    let request = PlaceRequest {
        operation: operation(n),
        tenant: testkit::tenant(tenant),
        arrival: UnixMs(0),
        not_after: UnixMs(1_000),
        request: ResourceVector::of(&[("sandbox", 1)]).unwrap(),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        workload: Vec::new(),
        kind: CreateKind::Create { stock: None },
    };
    Create::new(request, UnixMs(0)).unwrap()
}

fn cancelled() -> Outcome {
    Err(Reason::Cancelled.into())
}

#[test]
fn a_second_submission_is_refused_and_leaves_the_first_ones_caller() {
    let door = Door::new();
    let mut first = door.submit(create(1, 0)).unwrap();
    assert_eq!(door.submit(create(1, 1)).unwrap_err(), Reason::Duplicate);
    assert_eq!(door.take().creates.len(), 1);
    door.settle(operation(1), cancelled());
    assert_eq!(first.try_recv().unwrap(), cancelled());
    // Its ID names the operation until the engine forgets it.
    assert_eq!(door.submit(create(1, 0)).unwrap_err(), Reason::Duplicate);
    door.forget(&[operation(1)]);
    assert!(door.submit(create(1, 0)).is_ok());
}

#[test]
fn a_tenants_queue_counts_what_came_in_what_was_taken_and_what_the_engine_holds() {
    let door = Door::new();
    let (tenant, other) = (testkit::tenant(0), testkit::tenant(1));
    let terms = TenantTerms {
        max_queued_operations: 3,
        ..TenantTerms::default()
    };
    door.set_terms(tenant, terms);
    door.submit(create(1, 0)).unwrap();
    door.submit(create(2, 0)).unwrap();
    // Taken and not told of: they are in nobody's count but this one.
    assert_eq!(door.take().creates.len(), 2);
    door.submit(create(3, 0)).unwrap();
    assert_eq!(door.submit(create(4, 0)).unwrap_err(), Reason::QueueFull);
    assert!(door.submit(create(5, 1)).is_ok());
    let queued = |queued| TenantLoad {
        queued,
        ..TenantLoad::default()
    };
    door.tell_loads(vec![(tenant, queued(2)), (other, queued(0))]);
    assert_eq!(door.submit(create(4, 0)).unwrap_err(), Reason::QueueFull);
    door.tell_loads(vec![(tenant, queued(1))]);
    assert!(door.submit(create(4, 0)).is_ok());
    // A refused create is in no count, and no engine hears of it.
    assert_eq!(door.take().creates.len(), 3);
}

#[test]
fn the_running_limit_is_read_under_the_terms_installed_last() {
    let door = Door::new();
    let tenant = testkit::tenant(0);
    door.tell_loads(vec![(
        tenant,
        TenantLoad {
            running: 4,
            ..TenantLoad::default()
        },
    )]);
    let limit = |max_running_sandboxes| TenantTerms {
        max_running_sandboxes,
        ..TenantTerms::default()
    };
    door.set_terms(tenant, limit(4));
    assert_eq!(
        door.submit(create(1, 0)).unwrap_err(),
        Reason::QuotaExceeded
    );
    door.set_terms(tenant, limit(5));
    door.set_terms(tenant, limit(5));
    assert!(door.submit(create(1, 0)).is_ok());
    // The engine installs each change once.
    assert_eq!(door.take().terms.len(), 2);
}

#[test]
fn a_caller_that_leaves_is_told_after_its_create() {
    let door = Door::new();
    let mut waits = door.submit(create(1, 0)).unwrap();
    assert!(!door.has_left(operation(1)));
    door.leave(operation(1), Left::Expired);
    door.leave(operation(9), Left::Cancelled);
    assert!(door.has_left(operation(1)));
    let came_in = door.take();
    assert_eq!(came_in.creates.len(), 1);
    assert_eq!(came_in.left, vec![(operation(1), Left::Expired)]);
    // One whose time ended still waits to hear what its create left.
    door.settle(operation(1), cancelled());
    assert_eq!(waits.try_recv().unwrap(), cancelled());
}

#[test]
fn a_closed_door_lets_nobody_in_and_tells_whoever_waits() {
    let door = Door::new();
    let mut waits = door.submit(create(1, 0)).unwrap();
    door.close();
    assert!(matches!(
        waits.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    ));
    assert_eq!(
        door.submit(create(2, 0)).unwrap_err(),
        Reason::Unplaced(Unplaced::NoCapacity)
    );
    assert!(door.has_left(operation(1)));
}
