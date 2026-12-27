use std::sync::atomic::Ordering as AtomicOrdering;

use agentrun_domain::MountAccess;
use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use agentrun_identity::{ExecutionGeneration, OperationId, Tenancy};
use agentrun_vmm_ir::{CapabilityMatrix, IoEngine};

use super::*;
use crate::declaration::{Declaration, MountSet};
use crate::ledger::MountLedger;
use crate::live::RemountGeneration;
use crate::plane::AdmissionRequest;
use crate::provider::AcquireDisposition;
use crate::support::StartKind;
use crate::test_support::{
    Fixture, fields, host_directory, live, live_source, name, sandbox, scratch, sibling,
};

fn firecracker() -> CapabilityMatrix {
    CapabilityMatrix::firecracker(IoEngine::Async)
}

fn generation() -> RemountGeneration {
    RemountGeneration::new(Tenancy(0), ExecutionGeneration(1))
}

fn create(fixture: &Fixture, sandbox: SandboxId, mounts: &[Declaration]) {
    let admitted = fixture
        .plane
        .admit(&AdmissionRequest {
            sandbox,
            start: StartKind::Boot,
            template: &[],
            request: mounts,
            live_fs: mounts
                .iter()
                .any(|d| d.live().is_some())
                .then_some(crate::capture::LiveFsCapture::DetachOnPause),
            os: agentrun_vmm_ir::GuestOs::Linux,
            networked: true,
            unattended: crate::Unattended::default(),
        })
        .unwrap();
    fixture.plane.prepare(sandbox, &admitted.set).unwrap();
    fixture
        .plane
        .acquire(sandbox, OperationId::new_create())
        .unwrap();
    fixture.plane.arm(sandbox, generation()).unwrap();
}

fn data() -> [Declaration; 1] {
    [live("data", "/data", "v", MountAccess::ReadOnly)]
}

/// A session a crash left in `acquiring`, named by the row of the sandbox that asked for it.
fn interrupted_acquire(fixture: &Fixture) -> SessionRecord {
    let set = MountSet::new(data().to_vec()).unwrap();
    fixture.plane.prepare(sandbox(), &set).unwrap();
    let (identity, _) = fixture
        .plane
        .session_identities(sandbox(), &data()[0])
        .unwrap()
        .unwrap();
    let acquiring = SessionRecord::acquiring(identity, OperationId::new_create(), 0);
    fixture.ledger.insert_session(&acquiring).unwrap();
    acquiring
}

fn only_session(fixture: &Fixture) -> SessionRecord {
    let sessions = fixture.ledger.sessions().unwrap();
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    sessions.into_iter().next().unwrap()
}

#[test]
fn the_retry_waits_double_from_one_second_to_a_minute() {
    let delays: Vec<u64> = (1..=8)
        .map(|n| reconcile_retry_delay(n).as_secs())
        .collect();
    assert_eq!(delays, [1, 2, 4, 8, 16, 32, 60, 60]);
    assert_eq!(reconcile_retry_delay(0), RECONCILE_RETRY_FIRST);
    assert_eq!(reconcile_retry_delay(u32::MAX), RECONCILE_RETRY_MAX);
}

#[test]
fn only_an_unreadable_ledger_fails_the_pass() {
    let fixture = Fixture::new(firecracker(), 4);
    fixture.ledger.fail_reads(true);
    let error = fixture.plane.reconcile(&|_| false).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::StoreFailed)
    );
    assert!(!fixture.plane.is_reconciled());
    assert_eq!(fixture.metrics.reconciliation_failures(), 1);
    assert!(!fixture.metrics.is_ledger_reconciled());
    fixture.ledger.fail_reads(false);
    fixture.plane.reconcile(&|_| false).unwrap();
    assert!(fixture.plane.is_reconciled());
    assert!(fixture.metrics.is_ledger_reconciled());
}

#[test]
fn a_healthy_session_stays() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture, sandbox(), &data());
    let report = fixture.plane.reconcile(&|_| true).unwrap();
    let session = only_session(&fixture);
    assert_eq!(report.class_of(&session.id), Some(ReconcileClass::Healthy));
    assert_eq!(fixture.metrics.reconciled_as(ReconcileClass::Healthy), 1);
    assert_eq!(fixture.metrics.sessions_in(SessionPhase::Ready), 1);
}

#[test]
fn a_missing_endpoint_under_no_live_device_is_made_again() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture, sandbox(), &data());
    let before = only_session(&fixture);
    fixture.live.servers.lock().clear();
    let report = fixture.plane.reconcile(&|_| false).unwrap();
    assert_eq!(
        report.class_of(&before.id),
        Some(ReconcileClass::Reacquired)
    );
    let after = only_session(&fixture);
    assert_ne!(after.endpoint, before.endpoint);
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("data"))
        .unwrap()
        .unwrap();
    assert_eq!(
        row.endpoint, after.endpoint,
        "the row records the new endpoint"
    );
    let Some(Endpoint::NfsServer { port }) = after.endpoint else {
        panic!("{after:?}");
    };
    assert_eq!(row.binding, Some(Binding::LiveMount { server_port: port }));
}

#[test]
fn a_missing_endpoint_under_a_live_device_is_degraded_and_never_repaired() {
    let fixture = Fixture::new(CapabilityMatrix::cloud_hypervisor(), 4);
    fixture.plane.reconcile(&|_| false).unwrap();
    let dir = fixture.shared();
    create(
        &fixture,
        sandbox(),
        &[host_directory(
            "home",
            "/home/dev",
            &dir,
            MountAccess::Exclusive,
        )],
    );
    fixture.plane.activate(sandbox()).unwrap();
    fixture.exporter.ended.store(true, AtomicOrdering::SeqCst);
    let before = fixture.ledger.sessions().unwrap();
    let report = fixture.plane.reconcile(&|s| *s == sandbox()).unwrap();
    let exporter = before
        .iter()
        .find(|s| s.id.kind() == agentrun_identity::MountSessionKind::Exporter)
        .unwrap();
    assert_eq!(
        report.class_of(&exporter.id),
        Some(ReconcileClass::Degraded)
    );
    assert_eq!(fixture.ledger.sessions().unwrap(), before);
    assert_eq!(fixture.exporter.reacquires.load(AtomicOrdering::SeqCst), 0);
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("home"))
        .unwrap()
        .unwrap();
    assert_eq!(row.phase, AttachmentPhase::Degraded);
}

/// The node and the mount server died together: the guests that run on get their servers back.
#[test]
fn a_live_mount_s_server_is_started_again_under_its_guest() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture, sandbox(), &data());
    fixture.plane.activate(sandbox()).unwrap();
    let before = only_session(&fixture);
    fixture.live.servers.lock().clear();
    let report = fixture.plane.reconcile(&|s| *s == sandbox()).unwrap();
    assert_eq!(
        report.class_of(&before.id),
        Some(ReconcileClass::Reacquired)
    );
    let after = only_session(&fixture);
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("data"))
        .unwrap()
        .unwrap();
    assert_eq!(
        row.phase,
        AttachmentPhase::Active,
        "the guest's mount stays"
    );
    assert_eq!(row.endpoint, after.endpoint);
    // It listens elsewhere: the network of the run is to follow it, once.
    assert_ne!(after.endpoint, before.endpoint);
    assert_eq!(fixture.plane.take_moved(), [sandbox()]);
    assert!(fixture.plane.take_moved().is_empty());
}

#[test]
fn an_acquire_a_crash_interrupted_asks_its_disposition() {
    let fixture = Fixture::new(firecracker(), 4);
    let admitted_set = MountSet::new(data().to_vec()).unwrap();
    fixture
        .plane
        .room()
        .restore(sandbox(), &[crate::test_support::provider("s3")]);
    fixture.plane.prepare(sandbox(), &admitted_set).unwrap();
    let (identity, _) = fixture
        .plane
        .session_identities(sandbox(), &data()[0])
        .unwrap()
        .unwrap();
    // The process died after writing `acquiring` and after the provider started the server.
    let acquiring = SessionRecord::acquiring(identity.clone(), OperationId::new_create(), 0);
    fixture.ledger.insert_session(&acquiring).unwrap();
    fixture
        .live
        .servers
        .lock()
        .insert(acquiring.id.clone(), 41_000);
    let report = fixture.plane.reconcile(&|_| false).unwrap();
    assert_eq!(
        report.class_of(&acquiring.id),
        Some(ReconcileClass::Adopted)
    );
    assert_eq!(
        only_session(&fixture).endpoint,
        Some(Endpoint::NfsServer { port: 41_000 })
    );
    // The replayed acquire answers the adopted endpoint and builds nothing.
    fixture
        .plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap();
    assert_eq!(fixture.live.acquires.load(AtomicOrdering::SeqCst), 0);
    let armed = fixture.plane.arm(sandbox(), generation()).unwrap();
    assert_eq!(armed.forwards[0].server_port, 41_000);
}

#[test]
fn an_acquire_that_did_not_apply_frees_its_identity() {
    let fixture = Fixture::new(firecracker(), 4);
    let acquiring = interrupted_acquire(&fixture);
    let report = fixture.plane.reconcile(&|_| false).unwrap();
    assert_eq!(report.class_of(&acquiring.id), Some(ReconcileClass::Freed));
    assert!(fixture.ledger.sessions().unwrap().is_empty());
}

#[test]
fn a_provider_that_cannot_say_leaves_the_session_quarantined() {
    let fixture = Fixture::new(firecracker(), 4);
    let acquiring = interrupted_acquire(&fixture);
    *fixture.live.disposition.lock() = Some(AcquireDisposition::Unknown);
    let report = fixture.plane.reconcile(&|_| false).unwrap();
    assert_eq!(
        report.class_of(&acquiring.id),
        Some(ReconcileClass::Unrecoverable)
    );
    assert_eq!(only_session(&fixture).phase, SessionPhase::Quarantined);
    assert_eq!(fixture.metrics.sessions_in(SessionPhase::Quarantined), 1);
    // A later pass whose provider can say makes it ready.
    *fixture.live.disposition.lock() = Some(AcquireDisposition::Applied(Endpoint::NfsServer {
        port: 42_000,
    }));
    let report = fixture.plane.reconcile(&|_| false).unwrap();
    assert_eq!(
        report.class_of(&acquiring.id),
        Some(ReconcileClass::Adopted)
    );
    assert_eq!(only_session(&fixture).phase, SessionPhase::Ready);
}

#[test]
fn a_teardown_a_crash_left_is_finished() {
    let fixture = Fixture::new(firecracker(), 4);
    fixture.plane.reconcile(&|_| false).unwrap();
    create(&fixture, sandbox(), &[scratch("tmp", "/scratch", 1)]);
    create(&fixture, sibling(), &data());
    // The process died after recording the teardowns.
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("tmp"))
        .unwrap()
        .unwrap();
    // A per-sandbox file the row lists (a Firecracker drive names the shared base, so this one
    // stands for what an earlier teardown left), deleted by the finished teardown.
    let delta = crate::test_support::host(fixture.dir.path().join("left.delta").to_str().unwrap());
    std::fs::write(delta.as_path(), b"").unwrap();
    let mut row = row;
    row.files.push(delta.clone());
    fixture
        .ledger
        .swap_attachment(AttachmentPhase::Armed, &row)
        .unwrap();
    fixture
        .ledger
        .swap_attachment(
            AttachmentPhase::Armed,
            &row.with_phase(AttachmentPhase::Releasing),
        )
        .unwrap();
    let live_row = fixture
        .ledger
        .attachment(&sibling(), &name("data"))
        .unwrap()
        .unwrap();
    fixture
        .ledger
        .delete_attachment(&sibling(), &name("data"), AttachmentPhase::Armed)
        .unwrap();
    let session = fixture.ledger.session(&live_row.session).unwrap().unwrap();
    fixture
        .ledger
        .swap_session(
            SessionPhase::Ready,
            &session.with_phase(SessionPhase::Releasing),
        )
        .unwrap();

    let report = fixture.plane.reconcile(&|_| false).unwrap();
    assert_eq!(report.attachments_removed, 1);
    assert!(!delta.as_path().exists());
    assert_eq!(
        report.class_of(&session.id),
        Some(ReconcileClass::Releasing)
    );
    assert!(report.releases_owed);
    assert_eq!(
        fixture.live.release_calls.load(AtomicOrdering::SeqCst),
        0,
        "the node's start waits for no upload"
    );
    assert!(fixture.plane.finish_releases().unwrap().is_empty());
    assert_eq!(fixture.live.running(), 0);
    assert!(fixture.ledger.sessions().unwrap().is_empty());
}

#[test]
fn a_session_of_an_unregistered_provider_is_unrecoverable_and_the_walk_goes_on() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture, sandbox(), &data());
    let gcs = Declaration::new(fields(
        "x",
        "/x",
        live_source("gcs", "v", MountAccess::ReadOnly),
    ))
    .unwrap();
    let orphan = SessionRecord::acquiring(
        crate::session::SessionIdentity::Provider {
            provider: crate::test_support::provider("gcs"),
            driver: "gcs".to_string(),
            volume: crate::test_support::volume("v"),
            subpath: None,
            access: MountAccess::ReadOnly,
            credential: None,
            domain: crate::domain::MountDomain::of_sandbox(&sandbox()),
            holder: None,
        },
        OperationId::new_create(),
        0,
    );
    assert!(gcs.live().is_some());
    fixture.ledger.insert_session(&orphan).unwrap();
    let report = fixture.plane.reconcile(&|_| true).unwrap();
    assert_eq!(
        report.class_of(&orphan.id),
        Some(ReconcileClass::Unrecoverable)
    );
    assert_eq!(report.sessions.len(), 2);
    assert!(
        report
            .sessions
            .iter()
            .any(|(_, class)| *class == ReconcileClass::Healthy)
    );
    assert!(fixture.plane.is_reconciled());
}

#[test]
fn a_probe_past_its_budget_is_unrecoverable() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture, sandbox(), &data());
    *fixture.live.probe_delay.lock() = Some(std::time::Duration::from_secs(4));
    let started = Instant::now();
    let report = fixture.plane.reconcile(&|_| true).unwrap();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(4),
        "the budget bounds the wait"
    );
    let session = only_session(&fixture);
    assert_eq!(
        report.class_of(&session.id),
        Some(ReconcileClass::Unrecoverable)
    );
    assert_eq!(session.phase, SessionPhase::Ready);
}

#[test]
fn the_sessions_by_phase_and_the_sandboxes_are_read_from_the_ledger() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture, sandbox(), &data());
    create(&fixture, sibling(), &data());
    let phases = fixture.plane.sessions_by_phase().unwrap();
    assert_eq!(phases.get("ready"), Some(&1));
    let sandboxes = fixture.plane.sandboxes().unwrap();
    assert_eq!(sandboxes.len(), 2);
}
