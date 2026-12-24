use agentrun_identity::NodeTag;

use super::*;

fn sandbox(tenant: &str, n: u128) -> SandboxId {
    SandboxId::new(
        TenantId::parse(tenant).unwrap(),
        n,
        NodeTag::parse("node0001").unwrap(),
    )
}

const LARGE: &str = "t0a1b2c3";
const SMALL: &str = "t0a1b2c4";

fn admission(relays: usize, sandbox: usize) -> Arc<Admission> {
    Admission::new(AdmissionBounds {
        relays,
        share_from: relays / 2,
        tenant_share: relays / 4,
        sandbox,
    })
}

#[test]
fn a_tenant_takes_half_of_a_replica_and_no_more() {
    let admission = admission(16, 16);
    let mut held: Vec<RelayPermit> = (0..8)
        .map(|n| admission.admit(sandbox(LARGE, n)).unwrap())
        .collect();
    for n in 8..12 {
        let refused = admission.admit(sandbox(LARGE, n)).unwrap_err();
        assert_eq!(refused, AdmissionBound::Tenant);
    }
    // The other half is there for the others, each up to its share.
    held.extend((0..4).map(|n| admission.admit(sandbox(SMALL, n)).unwrap()));
    let refused = admission.admit(sandbox(SMALL, 4)).unwrap_err();
    assert_eq!(refused, AdmissionBound::Tenant);
    assert_eq!(admission.open(), 12);
    // Below half of the replica the bound is gone again.
    held.drain(..5);
    assert!(admission.admit(sandbox(SMALL, 5)).is_ok());
}

#[test]
fn a_full_replica_refuses_everybody() {
    let admission = Admission::new(AdmissionBounds {
        relays: 2,
        share_from: 2,
        tenant_share: 2,
        sandbox: 2,
    });
    let _held = [
        admission.admit(sandbox(LARGE, 1)).unwrap(),
        admission.admit(sandbox(LARGE, 2)).unwrap(),
    ];
    let refused = admission.admit(sandbox(SMALL, 1)).unwrap_err();
    assert_eq!(refused, AdmissionBound::Replica);
}

#[test]
fn a_sandbox_at_its_bound_stops_no_other_of_its_tenant() {
    let admission = admission(64, 2);
    let _held = [
        admission.admit(sandbox(LARGE, 1)).unwrap(),
        admission.admit(sandbox(LARGE, 1)).unwrap(),
    ];
    let refused = admission.admit(sandbox(LARGE, 1)).unwrap_err();
    assert_eq!(refused, AdmissionBound::Sandbox);
    assert!(admission.admit(sandbox(LARGE, 2)).is_ok());
}

/// A refusal at one bound gives back what the bounds before it counted.
#[test]
fn every_count_is_given_back() {
    let admission = admission(64, 1);
    let held: Vec<_> = (0..2_000)
        .map(|n| {
            let tenant = if n % 2 == 0 { LARGE } else { SMALL };
            admission.admit(sandbox(tenant, n % 100))
        })
        .collect();
    assert!(held.iter().any(Result::is_err));
    drop(held);
    assert_eq!(admission.open(), 0);
    assert_eq!(admission.tenants.keys(), 0);
    assert_eq!(admission.sandboxes.keys(), 0);
}
