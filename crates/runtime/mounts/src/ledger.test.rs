use agentrun_domain::MountAccess;
use agentrun_error::ErrorExt;
use agentrun_identity::OperationId;

use super::*;
use crate::domain::MountDomain;
use crate::session::{Endpoint, SessionIdentity};
use crate::test_support::{live, name, sandbox, sibling};

fn session() -> SessionRecord {
    SessionRecord::acquiring(
        SessionIdentity::ScratchBase {
            shape: crate::scratch::ScratchShape::new(crate::declaration::ScratchFs::Ext4, 1)
                .unwrap(),
        },
        OperationId::new_create(),
        0,
    )
}

fn attachment(sandbox: SandboxId, mount: &str, session: &MountSessionId) -> AttachmentRecord {
    AttachmentRecord::prepared(
        sandbox,
        MountDomain::of_sandbox(&sandbox),
        live(mount, &format!("/{mount}"), "v", MountAccess::ReadOnly),
        session.clone(),
    )
}

#[test]
fn sessions_change_by_compare_and_set() {
    let ledger = MemoryLedger::new();
    let s = session();
    assert!(ledger.insert_session(&s).unwrap());
    assert!(!ledger.insert_session(&s).unwrap(), "one row per ID");
    let ready = s.ready(Endpoint::NfsServer { port: 9 });
    assert!(
        !ledger.swap_session(SessionPhase::Ready, &ready).unwrap(),
        "a lost swap"
    );
    assert!(
        ledger
            .swap_session(SessionPhase::Acquiring, &ready)
            .unwrap()
    );
    assert_eq!(ledger.session(&s.id).unwrap().unwrap(), ready);
    assert!(
        !ledger
            .delete_session(&s.id, SessionPhase::Releasing)
            .unwrap()
    );
    assert!(ledger.delete_session(&s.id, SessionPhase::Ready).unwrap());
    assert!(ledger.session(&s.id).unwrap().is_none());
    assert!(
        !ledger.swap_session(SessionPhase::Ready, &ready).unwrap(),
        "no row"
    );
}

#[test]
fn holders_are_counted_from_the_rows() {
    let ledger = MemoryLedger::new();
    let s = session();
    ledger.insert_session(&s).unwrap();
    assert_eq!(ledger.holders(&s.id).unwrap(), 0);
    let a = attachment(sandbox(), "a", &s.id);
    let b = attachment(sibling(), "b", &s.id);
    assert!(ledger.insert_attachment(&a).unwrap());
    assert!(!ledger.insert_attachment(&a).unwrap());
    assert!(ledger.insert_attachment(&b).unwrap());
    assert_eq!(ledger.holders(&s.id).unwrap(), 2);
    assert_eq!(ledger.attachments_of_session(&s.id).unwrap().len(), 2);
    assert_eq!(ledger.attachments_of(&sandbox()).unwrap(), vec![a.clone()]);
    assert_eq!(ledger.attachments().unwrap().len(), 2);

    let armed = a.with_phase(AttachmentPhase::Armed);
    assert!(
        !ledger
            .swap_attachment(AttachmentPhase::Armed, &armed)
            .unwrap()
    );
    assert!(
        ledger
            .swap_attachment(AttachmentPhase::Prepared, &armed)
            .unwrap()
    );
    assert_eq!(
        ledger
            .attachment(&sandbox(), &name("a"))
            .unwrap()
            .unwrap()
            .phase,
        AttachmentPhase::Armed
    );
    assert!(
        !ledger
            .delete_attachment(&sandbox(), &name("a"), AttachmentPhase::Prepared)
            .unwrap()
    );
    assert!(
        ledger
            .delete_attachment(&sandbox(), &name("a"), AttachmentPhase::Armed)
            .unwrap()
    );
    assert_eq!(ledger.holders(&s.id).unwrap(), 1);
}

#[test]
fn an_unreadable_ledger_fails_its_calls() {
    let ledger = MemoryLedger::new();
    ledger.fail_reads(true);
    let error = ledger.sessions().unwrap_err();
    assert_eq!(
        error.status_code(),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::StoreFailed)
    );
    assert!(ledger.attachments().is_err());
    ledger.fail_reads(false);
    ledger.fail_writes(true);
    assert!(ledger.sessions().is_ok());
    assert!(ledger.insert_session(&session()).is_err());
}
