use agentrun_identity::SandboxId;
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
        queue_until: UnixMs(u64::MAX),
        request: ResourceVector::of(&[("sandbox", 1)]).unwrap(),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        workload: Vec::new(),
        kind: CreateKind::Create { stock: None },
    };
    Create::new(request, UnixMs(0)).unwrap()
}

fn cancelled() -> Delivery {
    Err(Reason::Cancelled.into())
}

fn node(n: usize) -> agentrun_scheduling::NodeKey {
    testkit::key(&format!("node-{n}"), 1)
}

fn sandbox(n: u128) -> SandboxId {
    let tag = agentrun_identity::NodeTag::parse("node0001").unwrap();
    SandboxId::new(testkit::tenant(0), n, tag)
}

fn why(waits: &mut oneshot::Receiver<Delivery>) -> Unplaceable {
    waits.try_recv().unwrap().unwrap_err()
}

#[test]
fn a_second_submission_is_refused_and_leaves_the_first_ones_caller() {
    let door = Door::new();
    let mut first = door.submit(create(1, 0)).unwrap();
    assert_eq!(door.submit(create(1, 1)).unwrap_err(), Reason::Duplicate);
    assert_eq!(door.take().creates.len(), 1);
    door.settle(operation(1), cancelled(), true);
    assert_eq!(why(&mut first).reason, Reason::Cancelled);
    // Its ID names the operation until the engine forgets it.
    assert_eq!(door.submit(create(1, 0)).unwrap_err(), Reason::Duplicate);
    door.forget(&[operation(1)]);
    assert!(door.submit(create(1, 0)).is_ok());
}

#[test]
fn a_full_tenant_is_told_before_it_comes_in_and_only_until_the_load_told_next() {
    let door = Door::new();
    let tenant = testkit::tenant(0);
    door.set_terms(
        tenant,
        TenantTerms {
            max_running_sandboxes: 1,
            max_queued_operations: 1,
            ..TenantTerms::default()
        },
    );
    // Asking counts nothing.
    for _ in 0..3 {
        assert_eq!(door.admits(tenant), Ok(()));
    }
    door.submit(create(1, 0)).unwrap();
    assert_eq!(door.admits(tenant), Err(Reason::QueueFull));
    assert_eq!(door.admits(testkit::tenant(1)), Ok(()));
    assert_eq!(door.take().creates.len(), 1);
    door.tell_loads(vec![(
        tenant,
        TenantLoad {
            running: 1,
            ..TenantLoad::default()
        },
    )]);
    assert_eq!(door.admits(tenant), Err(Reason::QuotaExceeded));
    door.tell_loads(vec![(tenant, TenantLoad::default())]);
    assert_eq!(door.admits(tenant), Ok(()));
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
    door.settle(operation(1), cancelled(), true);
    assert_eq!(why(&mut waits).reason, Reason::Cancelled);
}

#[test]
fn the_end_of_a_create_s_attempts_is_told_to_whoever_asks() {
    let door = Door::new();
    let _waits = door.submit(create(1, 0)).unwrap();
    // Asked before its answer, which leaves an attempt in doubt.
    let mut end = door.end_of(operation(1)).unwrap();
    door.settle(operation(1), cancelled(), false);
    assert!(end.try_recv().is_err());
    door.ended(operation(1));
    assert_eq!(end.try_recv(), Ok(()));
    // Known, or nothing known of it: nobody has to wait.
    assert!(door.end_of(operation(1)).is_none());
    assert!(door.end_of(operation(9)).is_none());
    // An engine that ends tells nobody.
    let _waits = door.submit(create(2, 0)).unwrap();
    let mut end = door.end_of(operation(2)).unwrap();
    door.close();
    assert_eq!(end.try_recv(), Err(oneshot::error::TryRecvError::Closed));
}

#[test]
fn a_closed_door_lets_nobody_in_and_tells_whoever_waits() {
    let door = Door::new();
    let mut waits = door.submit(create(1, 0)).unwrap();
    door.close();
    // Nothing was sent for it: another replica may take it at once.
    let ended = why(&mut waits);
    assert_eq!(ended, Reason::Unplaced(Unplaced::NoCapacity).into());
    assert!(ended.leaves_no_sandbox());
    assert_eq!(
        door.submit(create(2, 0)).unwrap_err(),
        Reason::Unplaced(Unplaced::NoCapacity)
    );
    assert!(door.has_left(operation(1)));
}

#[test]
fn a_closed_door_names_what_left_for_whoever_waits() {
    let door = Door::new();
    let mut waits = door.submit(create(1, 0)).unwrap();
    let sandbox = sandbox(7);
    let sent = |n, sandbox| Sent {
        node: node(n),
        sandbox,
    };
    door.sending(operation(1), sent(0, Some(sandbox)));
    door.sending(operation(1), sent(1, None));
    door.sending(operation(9), sent(2, None));
    assert_eq!(door.sent(operation(1)).len(), 2);
    door.close();
    let ended = why(&mut waits);
    assert_eq!(ended.reason, Reason::Unplaced(Unplaced::OutcomeAmbiguous));
    assert_eq!(ended.attempts, [node(0), node(1)]);
    assert_eq!(ended.sandboxes, [sandbox]);
    assert_eq!(ended.unnamed, [node(1)]);
    assert!(!ended.leaves_no_sandbox());
}

#[test]
fn a_create_is_unsettled_from_its_first_attempt_until_the_end_of_each_is_known() {
    let door = Door::new();
    let _waits = [1, 2].map(|n| door.submit(create(n, 0)).unwrap());
    assert_eq!(door.unsettled(), 0, "nothing was sent for them");
    let sent = Sent {
        node: node(0),
        sandbox: None,
    };
    door.sending(operation(1), sent.clone());
    door.sending(operation(2), sent);
    assert_eq!(door.unsettled(), 2);
    // An answer with an attempt in doubt settles nothing.
    door.settle(operation(1), cancelled(), false);
    door.settle(operation(2), cancelled(), true);
    assert_eq!(door.unsettled(), 1);
    door.ended(operation(1));
    assert_eq!(door.unsettled(), 0);
}
