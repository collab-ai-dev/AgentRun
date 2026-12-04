use agentrun_domain::MountAccess;

use super::*;
use crate::test_support::{host, live, sandbox};

#[test]
fn phase_changes_follow_the_table() {
    use AttachmentPhase::{Active, Armed, Degraded, Prepared, Quarantined, Releasing};
    let all = [Prepared, Armed, Active, Degraded, Releasing, Quarantined];
    let allowed = [
        (Prepared, Armed),
        (Prepared, Releasing),
        (Prepared, Quarantined),
        (Armed, Active),
        (Armed, Degraded),
        (Armed, Releasing),
        (Armed, Quarantined),
        (Active, Degraded),
        (Active, Releasing),
        (Active, Quarantined),
        (Degraded, Armed),
        (Degraded, Releasing),
        (Degraded, Quarantined),
        (Releasing, Quarantined),
        (Quarantined, Releasing),
    ];
    for from in all {
        for to in all {
            assert_eq!(
                from.can_become(to),
                allowed.contains(&(from, to)),
                "{from:?} -> {to:?}"
            );
        }
    }
    assert!(Armed.may_hold_device() && Active.may_hold_device() && Degraded.may_hold_device());
    assert!(!Prepared.may_hold_device() && !Releasing.may_hold_device());
}

#[test]
fn a_row_round_trips_with_its_frozen_declaration() {
    let declaration = live("data", "/data", "bucket", MountAccess::ReadOnly);
    let mut row = AttachmentRecord::prepared(
        sandbox(),
        MountDomain::of_sandbox(&sandbox()),
        declaration,
        agentrun_identity::MountSessionId::parse(&format!("prov-{}", "a".repeat(64))).unwrap(),
    );
    assert_eq!(row.phase, AttachmentPhase::Prepared);
    assert_eq!(row.name().as_str(), "data");
    row.endpoint = Some(Endpoint::NfsServer { port: 20000 });
    row.binding = Some(Binding::LiveMount { server_port: 20000 });
    row.files.push(host("/var/lib/x"));
    let armed = row.with_phase(AttachmentPhase::Armed);
    let text = serde_json::to_string(&armed).unwrap();
    assert_eq!(
        serde_json::from_str::<AttachmentRecord>(&text).unwrap(),
        armed
    );
}
