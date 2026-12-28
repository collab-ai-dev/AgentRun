use std::sync::atomic::Ordering as AtomicOrdering;

use agentrun_domain::MountAccess;
use agentrun_identity::{ExecutionGeneration, OperationId, Tenancy};
use agentrun_vmm_ir::{CapabilityMatrix, IoEngine};

use super::*;
use crate::attachment::Binding;
use crate::declaration::{Declaration, MountSet};
use crate::ledger::MountLedger;
use crate::live::RemountGeneration;
use crate::test_support::{Fixture, fields, live_source, name, sandbox, sibling};

/// A plane whose ledger is read, with one shared volume in two running sandboxes.
fn two_guests_of_one_server() -> Fixture {
    let fixture = Fixture::new(CapabilityMatrix::firecracker(IoEngine::Async), 4);
    fixture.plane.reconcile(&|_| false).unwrap();
    for guest in [sandbox(), sibling()] {
        start(&fixture, guest).unwrap();
        fixture.plane.activate(guest).unwrap();
    }
    assert_eq!(fixture.live.acquires.load(AtomicOrdering::SeqCst), 1);
    fixture
}

fn mounts() -> Vec<Declaration> {
    let mut source = live_source("s3", "v", MountAccess::ReadOnly);
    if let crate::declaration::Source::Provider(mount) = &mut source {
        mount.secret_ref = Some(crate::declaration::SecretRef::parse("key").unwrap());
    }
    vec![Declaration::new(fields("data", "/data", source)).unwrap()]
}

/// Prepares, acquires and arms the volume for `guest`; the port its network forwards to.
fn start(fixture: &Fixture, guest: SandboxId) -> Result<u16> {
    let set = MountSet::new(mounts()).unwrap();
    let plane = &fixture.plane;
    plane
        .room()
        .restore(guest, &[crate::test_support::provider("s3")]);
    plane.prepare(guest, &set)?;
    plane.acquire(guest, OperationId::new_create())?;
    let armed = plane.arm(
        guest,
        RemountGeneration::new(Tenancy(1), ExecutionGeneration(1)),
    )?;
    Ok(armed.forwards[0].server_port)
}

fn port(fixture: &Fixture) -> u16 {
    let sessions = fixture.ledger.sessions().unwrap();
    match sessions.as_slice() {
        [
            SessionRecord {
                endpoint: Some(Endpoint::NfsServer { port }),
                ..
            },
        ] => *port,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_server_that_serves_is_left_alone() {
    let fixture = two_guests_of_one_server();
    assert_eq!(fixture.plane.revive_servers().unwrap(), Revival::default());
    assert_eq!(fixture.metrics.servers_restarted(), 0);
}

#[test]
fn a_server_that_ended_is_started_again_with_its_credential_where_it_was() {
    let fixture = two_guests_of_one_server();
    let before = port(&fixture);
    *fixture.live.keeps_port.lock() = true;
    fixture.live.servers.lock().clear();
    fixture.live.credentials.lock().clear();
    let revival = fixture.plane.revive_servers().unwrap();
    assert_eq!(
        revival,
        Revival {
            started: 1,
            down: 0
        }
    );
    assert_eq!(port(&fixture), before);
    assert!(
        fixture.plane.take_moved().is_empty(),
        "the networks forward to it as they did"
    );
    let credentials = fixture.live.credentials.lock().clone();
    assert_eq!(credentials, [b"secret=hunter2-hunter2\n".to_vec()]);
    assert_eq!(fixture.metrics.servers_restarted(), 1);
    assert_eq!(fixture.plane.revive_servers().unwrap(), Revival::default());
}

#[test]
fn the_networks_of_all_its_guests_follow_a_server_to_another_port() {
    let fixture = two_guests_of_one_server();
    let before = port(&fixture);
    fixture.live.servers.lock().clear();
    fixture.plane.revive_servers().unwrap();
    let after = port(&fixture);
    assert_ne!(after, before);
    let mut both = vec![sandbox(), sibling()];
    both.sort();
    assert_eq!(fixture.plane.take_moved(), both);
    for guest in both {
        let row = fixture.ledger.attachment(&guest, &name("data"));
        let row = row.unwrap().unwrap();
        assert_eq!(row.phase, AttachmentPhase::Active);
        assert_eq!(row.binding, Some(Binding::LiveMount { server_port: after }));
        assert_eq!(start(&fixture, guest).unwrap(), after);
    }
}

#[test]
fn a_server_that_does_not_start_is_counted_and_tried_again() {
    let fixture = two_guests_of_one_server();
    fixture.live.servers.lock().clear();
    *fixture.live.fail_next.lock() = Some(("the store is away".to_owned(), false));
    let revival = fixture.plane.revive_servers().unwrap();
    assert_eq!(
        revival,
        Revival {
            started: 0,
            down: 1
        }
    );
    assert_eq!(fixture.metrics.servers_down(), 1);
    let revival = fixture.plane.revive_servers().unwrap();
    assert_eq!(
        revival,
        Revival {
            started: 1,
            down: 0
        }
    );
    assert_eq!(fixture.metrics.servers_down(), 0);
}

/// The server ended and nobody saw it yet: the next sandbox that mounts the volume does.
#[test]
fn a_mount_joins_no_server_that_is_gone() {
    let fixture = two_guests_of_one_server();
    fixture.plane.teardown(sibling()).unwrap();
    let before = port(&fixture);
    fixture.live.servers.lock().clear();
    *fixture.live.fail_next.lock() = Some(("the store is away".to_owned(), false));
    assert!(start(&fixture, sibling()).is_err());
    let joined = start(&fixture, sibling()).unwrap();
    assert_ne!(joined, before);
    assert_eq!(joined, port(&fixture));
    assert_eq!(fixture.plane.take_moved(), [sandbox()], "the other guest's");
}

#[test]
fn nothing_is_started_before_the_ledger_is_read() {
    let fixture = two_guests_of_one_server();
    fixture.live.servers.lock().clear();
    let restarted = fixture.restarted(4);
    assert_eq!(restarted.revive_servers().unwrap(), Revival::default());
    assert_eq!(fixture.live.running(), 0);
}
