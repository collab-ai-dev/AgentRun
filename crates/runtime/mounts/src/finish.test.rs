use std::sync::atomic::Ordering;

use agentrun_domain::MountAccess;
use agentrun_identity::{ExecutionGeneration, OperationId, Tenancy};
use agentrun_vmm_ir::{CapabilityMatrix, GuestOs, IoEngine};

use super::*;
use crate::capture::LiveFsCapture;
use crate::declaration::{Declaration, MountSet, SecretRef, Source};
use crate::ledger::MountLedger;
use crate::live::RemountGeneration;
use crate::metrics::ReconcileClass;
use crate::plane::AdmissionRequest;
use crate::support::StartKind;
use crate::test_support::{
    Fixture, fields, foreign, host, host_directory, live, live_source, name, provider, sandbox,
    scratch, sibling,
};

/// How often the tests of two calls at once try.
const TURNS: usize = 60;

fn firecracker() -> CapabilityMatrix {
    CapabilityMatrix::firecracker(IoEngine::Async)
}

fn admit(plane: &MountPlane, sandbox: SandboxId, mounts: &[Declaration]) -> Result<MountSet> {
    Ok(plane
        .admit(&AdmissionRequest {
            sandbox,
            start: StartKind::Boot,
            template: &[],
            request: mounts,
            live_fs: mounts
                .iter()
                .any(|d| d.live().is_some())
                .then_some(LiveFsCapture::DetachOnPause),
            os: GuestOs::Linux,
            networked: true,
            unattended: crate::Unattended::default(),
        })?
        .set)
}

fn create(plane: &MountPlane, sandbox: SandboxId, mounts: &[Declaration]) -> Result<()> {
    let set = admit(plane, sandbox, mounts)?;
    plane.prepare(sandbox, &set)?;
    plane.acquire(sandbox, OperationId::new_create())?;
    plane
        .arm(
            sandbox,
            RemountGeneration::new(Tenancy(0), ExecutionGeneration(1)),
        )
        .map(drop)
}

fn exclusive() -> [Declaration; 1] {
    [live("data", "/data", "v", MountAccess::Exclusive)]
}

fn shared() -> [Declaration; 1] {
    [live("data", "/data", "v", MountAccess::ReadOnly)]
}

fn session_of(fixture: &Fixture, sandbox: SandboxId, mount: &str) -> MountSessionId {
    fixture
        .ledger
        .attachment(&sandbox, &name(mount))
        .unwrap()
        .unwrap()
        .session
}

fn places(plane: &MountPlane) -> u32 {
    plane.room().held(&provider("s3"))
}

fn refused_for_room(error: &MountError) -> bool {
    matches!(error, MountError::NoRoom { .. })
}

#[test]
fn a_release_that_fails_three_times_is_done_at_the_fourth_and_gives_the_place_back_then() {
    let fixture = Fixture::new(firecracker(), 1);
    create(&fixture.plane, sandbox(), &exclusive()).unwrap();
    let session = session_of(&fixture, sandbox(), "data");
    *fixture.live.fail_release.lock() = true;
    let teardown = fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(teardown.failed, std::slice::from_ref(&session));
    for _ in 0..2 {
        let left = fixture.plane.finish_releases().unwrap();
        assert_eq!(left.sessions, std::slice::from_ref(&session));
        assert_eq!(fixture.live.running(), 1);
        assert_eq!(places(&fixture.plane), 1);
        let error = create(&fixture.plane, sibling(), &exclusive()).unwrap_err();
        assert!(refused_for_room(&error), "{error:?}");
    }
    assert_eq!(fixture.live.release_calls.load(Ordering::SeqCst), 3);
    *fixture.live.fail_release.lock() = false;
    assert_eq!(
        fixture.plane.finish_releases().unwrap(),
        Unfinished::default()
    );
    assert_eq!(fixture.live.running(), 0);
    assert_eq!(places(&fixture.plane), 0);
    assert!(fixture.ledger.sessions().unwrap().is_empty());
    create(&fixture.plane, sibling(), &exclusive()).unwrap();
}

#[test]
fn one_mount_s_failure_holds_back_no_other() {
    let fixture = Fixture::new(firecracker(), 4);
    let mounts = [
        live("a", "/a", "va", MountAccess::Exclusive),
        live("b", "/b", "vb", MountAccess::Exclusive),
    ];
    create(&fixture.plane, sandbox(), &mounts).unwrap();
    let first = session_of(&fixture, sandbox(), "a");
    let second = session_of(&fixture, sandbox(), "b");
    *fixture.live.fail_release_of.lock() = vec![first.clone()];
    let teardown = fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(teardown.released, [second]);
    assert_eq!(teardown.failed, [first]);
    assert_eq!(
        places(&fixture.plane),
        1,
        "the released one's place is back"
    );
}

#[test]
fn a_place_comes_back_at_once_where_another_sandbox_holds_the_session() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture.plane, sandbox(), &shared()).unwrap();
    create(&fixture.plane, sibling(), &shared()).unwrap();
    assert_eq!(fixture.live.running(), 1);
    *fixture.live.fail_release.lock() = true;
    let teardown = fixture.plane.teardown(sandbox()).unwrap();
    assert!(teardown.failed.is_empty(), "{teardown:?}");
    assert_eq!(places(&fixture.plane), 1);
    // The last one's release fails: the server keeps that place.
    fixture.plane.teardown(sibling()).unwrap();
    assert_eq!(places(&fixture.plane), 1);
}

#[test]
fn a_crash_between_an_attachment_s_delete_and_its_session_s_release_leaves_no_server() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture.plane, sandbox(), &exclusive()).unwrap();
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("data"))
        .unwrap()
        .unwrap();
    assert!(fixture.plane.finish_attachment(&row).unwrap());
    // The process dies here: the session is ready, and nothing names it.
    let plane = fixture.restarted(4);
    let report = plane.reconcile(&|_| false).unwrap();
    assert_eq!(
        report.class_of(&row.session),
        Some(ReconcileClass::Releasing)
    );
    assert_eq!(places(&plane), 1, "its server still runs");
    assert_eq!(plane.finish_releases().unwrap(), Unfinished::default());
    assert_eq!(fixture.live.running(), 0);
    assert_eq!(places(&plane), 0);
}

#[test]
fn a_restart_counts_the_places_that_owed_releases_keep() {
    let fixture = Fixture::new(firecracker(), 4);
    for holder in [sandbox(), sibling(), foreign()] {
        create(&fixture.plane, holder, &exclusive()).unwrap();
    }
    *fixture.live.fail_release.lock() = true;
    fixture.plane.teardown(sandbox()).unwrap();
    fixture.plane.teardown(sibling()).unwrap();
    // The third is paused, which keeps its own place; its server could not stop either.
    fixture.plane.release_live(foreign()).unwrap();
    assert_eq!(places(&fixture.plane), 3);

    let plane = fixture.restarted(4);
    // The engine restores the places of the sandboxes it has rows of.
    plane.room().restore(foreign(), &[provider("s3")]);
    plane.reconcile(&|_| false).unwrap();
    assert_eq!(places(&plane), 3);
    *fixture.live.fail_release.lock() = false;
    assert!(plane.finish_releases().unwrap().is_empty());
    assert_eq!(places(&plane), 1, "the paused sandbox keeps its place");
    assert!(plane.room().holds(&foreign()));
}

#[test]
fn the_end_of_a_paused_sandbox_leaves_its_place_to_a_server_that_did_not_stop() {
    let fixture = Fixture::new(firecracker(), 1);
    let set = admit(&fixture.plane, sandbox(), &exclusive()).unwrap();
    create(&fixture.plane, sandbox(), &exclusive()).unwrap();
    let session = session_of(&fixture, sandbox(), "data");
    *fixture.live.fail_release.lock() = true;
    let paused = fixture.plane.release_live(sandbox()).unwrap();
    assert_eq!(paused.failed, std::slice::from_ref(&session));
    let stored = |id: &MountSessionId| fixture.ledger.session(id).unwrap().unwrap();
    assert!(!stored(&session).owes_place, "the sandbox holds the place");

    // Its rows are gone: the mounts it was admitted with name the session.
    let teardown = fixture.plane.teardown_admitted(sandbox(), &set).unwrap();
    assert_eq!(teardown.failed, std::slice::from_ref(&session));
    assert!(stored(&session).owes_place);
    assert!(!fixture.plane.room().holds(&sandbox()));
    assert_eq!(places(&fixture.plane), 1);
    *fixture.live.fail_release.lock() = false;
    assert!(fixture.plane.finish_releases().unwrap().is_empty());
    assert_eq!(places(&fixture.plane), 0);
}

#[test]
fn a_teardown_and_a_pass_at_the_same_rows_both_succeed() {
    let fixture = Fixture::new(firecracker(), 4);
    fixture.plane.reconcile(&|_| false).unwrap();
    let mounts = [
        live("a", "/a", "va", MountAccess::Exclusive),
        live("b", "/b", "vb", MountAccess::ReadOnly),
        scratch("tmp", "/scratch", 1),
    ];
    for turn in 0..TURNS {
        create(&fixture.plane, sandbox(), &mounts).unwrap();
        std::thread::scope(|scope| {
            let passes = scope.spawn(|| {
                for _ in 0..4 {
                    fixture.plane.finish_releases().unwrap();
                }
            });
            let torn = fixture.plane.teardown(sandbox());
            assert!(torn.is_ok(), "turn {turn}: {torn:?}");
            passes.join().unwrap();
        });
        assert!(fixture.ledger.sessions().unwrap().is_empty(), "turn {turn}");
        assert_eq!(places(&fixture.plane), 0, "turn {turn}");
    }
}

#[test]
fn a_pass_ends_no_session_a_mount_has_just_taken() {
    let fixture = Fixture::new(CapabilityMatrix::cloud_hypervisor(), 4);
    fixture.plane.reconcile(&|_| false).unwrap();
    let shared = fixture.shared();
    let mounts = [host_directory(
        "data",
        "/data",
        &shared,
        MountAccess::ReadOnly,
    )];
    let over = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !over.load(Ordering::SeqCst) {
                fixture.plane.finish_releases().unwrap();
            }
        });
        for turn in 0..TURNS {
            create(&fixture.plane, sandbox(), &mounts).unwrap();
            let sessions = fixture.ledger.sessions().unwrap();
            assert_eq!(
                sessions.len(),
                2,
                "turn {turn}: an exporter and the directory it stands on: {sessions:?}"
            );
            fixture.plane.teardown(sandbox()).unwrap();
        }
        over.store(true, Ordering::SeqCst);
    });
}

fn with_secret() -> [Declaration; 1] {
    with_secret_as(MountAccess::Exclusive)
}

fn with_secret_as(access: MountAccess) -> [Declaration; 1] {
    let mut source = live_source("s3", "v", access);
    if let Source::Provider(live) = &mut source {
        live.secret_ref = Some(SecretRef::parse("key").unwrap());
    }
    [Declaration::new(fields("data", "/data", source)).unwrap()]
}

fn key_of(fixture: &Fixture) -> std::path::PathBuf {
    fixture
        .dir
        .path()
        .join("credentials")
        .join(sandbox().tenant().as_str())
        .join("key")
}

#[test]
fn a_server_that_ended_owing_its_store_is_started_again_to_send_it() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture.plane, sandbox(), &with_secret()).unwrap();
    let session = session_of(&fixture, sandbox(), "data");
    // The provider's daemon died with changes its store never saw.
    fixture.live.servers.lock().clear();
    fixture.live.owes.lock().insert(session.clone(), 3);
    let teardown = fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(teardown.released, [session]);
    assert_eq!(fixture.live.acquires.load(Ordering::SeqCst), 2);
    assert_eq!(fixture.live.credentials.lock().len(), 2);
    assert_eq!(fixture.live.running(), 0);
    assert!(fixture.ledger.sessions().unwrap().is_empty());
}

#[test]
fn changes_whose_credential_is_gone_wait_for_an_operator() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture.plane, sandbox(), &with_secret()).unwrap();
    let session = session_of(&fixture, sandbox(), "data");
    fixture.live.servers.lock().clear();
    fixture.live.owes.lock().insert(session.clone(), 3);
    let key = key_of(&fixture);
    let aside = key.with_extension("aside");
    std::fs::rename(&key, &aside).unwrap();
    fixture.plane.teardown(sandbox()).unwrap();
    let stored = fixture.ledger.session(&session).unwrap().unwrap();
    assert_eq!(stored.phase, SessionPhase::Quarantined);
    let reason = stored.reason.unwrap();
    assert!(
        reason.contains("3 changes") && reason.contains("no credential file"),
        "{reason}"
    );
    assert_eq!(
        fixture.live.owes.lock().get(&session),
        Some(&3),
        "the changes are still there"
    );
    let left = fixture.plane.finish_releases().unwrap();
    assert_eq!(left.parked, std::slice::from_ref(&session));
    assert!(left.is_empty(), "no pass is due for it: {left:?}");
    // A node that starts again without the credential forgets nothing.
    let plane = fixture.restarted(4);
    plane.reconcile(&|_| false).unwrap();
    assert_eq!(places(&plane), 1);
    assert_eq!(plane.finish_releases().unwrap().parked.len(), 1);
    // The operator gives it back.
    std::fs::rename(&aside, &key).unwrap();
    assert_eq!(plane.finish_releases().unwrap(), Unfinished::default());
    assert!(fixture.live.owes.lock().is_empty());
    assert_eq!(places(&plane), 0);
}

/// A credential that ended while its volume was mounted: the tenant's file holds the next one.
#[test]
fn what_a_store_refused_is_sent_with_the_credential_of_now() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture.plane, sandbox(), &with_secret()).unwrap();
    let session = session_of(&fixture, sandbox(), "data");
    let key = key_of(&fixture);
    *fixture.live.ended_credential.lock() = Some(std::fs::read(&key).unwrap());
    // The file still holds the one that ended.
    fixture.plane.teardown(sandbox()).unwrap();
    let stored = fixture.ledger.session(&session).unwrap().unwrap();
    assert_eq!(stored.phase, SessionPhase::Quarantined);
    let reason = stored.reason.unwrap();
    assert!(reason.contains("the store refuses"), "{reason}");
    assert_eq!(fixture.live.running(), 1, "the server keeps the changes");
    // Written in place, so that the file stays the node's own and private.
    std::fs::write(&key, b"the next credential").unwrap();
    let plane = fixture.restarted(4);
    plane.reconcile(&|_| false).unwrap();
    assert_eq!(plane.finish_releases().unwrap(), Unfinished::default());
    assert_eq!(fixture.live.running(), 0);
    assert_eq!(places(&plane), 0);
}

#[test]
fn a_store_that_refuses_the_credential_quarantines_what_it_is_owed() {
    let fixture = Fixture::new(firecracker(), 4);
    let shared = with_secret_as(MountAccess::SharedWrite);
    create(&fixture.plane, sandbox(), &shared).unwrap();
    let session = session_of(&fixture, sandbox(), "data");
    fixture.live.servers.lock().clear();
    fixture.live.owes.lock().insert(session.clone(), 1);
    *fixture.live.refuse_credential.lock() = true;
    fixture.plane.teardown(sandbox()).unwrap();
    let stored = fixture.ledger.session(&session).unwrap().unwrap();
    assert_eq!(stored.phase, SessionPhase::Quarantined);
    assert!(
        stored
            .reason
            .unwrap()
            .contains("the store refuses the credential")
    );

    // The next mount of the volume tries again, and has it once the credential serves.
    fixture.live.owes.lock().insert(session.clone(), 1);
    let error = create(&fixture.plane, sibling(), &shared).unwrap_err();
    assert!(matches!(error, MountError::Quarantined { .. }), "{error:?}");
    fixture.plane.teardown(sibling()).unwrap();
    assert_eq!(fixture.live.owes.lock().get(&session), Some(&1));
    *fixture.live.refuse_credential.lock() = false;
    create(&fixture.plane, sibling(), &shared).unwrap();
    assert!(fixture.live.owes.lock().is_empty());
    let stored = fixture.ledger.session(&session).unwrap().unwrap();
    assert_eq!(stored.phase, SessionPhase::Ready);
}

#[test]
fn a_file_that_cannot_be_deleted_keeps_its_row_until_a_pass_deletes_it() {
    let fixture = Fixture::new(CapabilityMatrix::simulated(), 4);
    fixture.plane.reconcile(&|_| false).unwrap();
    let mounts = [scratch("a", "/a", 1), scratch("tmp", "/scratch", 1)];
    create(&fixture.plane, sandbox(), &mounts).unwrap();
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("tmp"))
        .unwrap()
        .unwrap();
    let delta = row.files[0].clone();
    std::fs::remove_file(delta.as_path()).unwrap();
    std::fs::create_dir(delta.as_path()).unwrap();
    let teardown = fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(teardown.kept, [name("tmp")]);
    assert_eq!(teardown.detached, [name("a")]);
    assert_eq!(fixture.plane.finish_releases().unwrap().attachments, 1);
    std::fs::remove_dir(delta.as_path()).unwrap();
    assert!(fixture.plane.finish_releases().unwrap().is_empty());
    assert!(fixture.ledger.attachments().unwrap().is_empty());
    assert!(fixture.ledger.sessions().unwrap().is_empty());
}

#[test]
fn a_ledger_that_fails_under_a_teardown_is_answered_and_a_pass_ends_the_sandbox() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture.plane, sandbox(), &exclusive()).unwrap();
    fixture.ledger.fail_writes(true);
    let error = fixture.plane.teardown(sandbox()).unwrap_err();
    assert!(matches!(error, MountError::Ledger { .. }), "{error:?}");
    assert_eq!(places(&fixture.plane), 1, "its server still runs");
    assert_eq!(fixture.plane.finish_releases().unwrap().attachments, 1);
    fixture.ledger.fail_writes(false);
    assert!(fixture.plane.finish_releases().unwrap().is_empty());
    assert_eq!(fixture.live.running(), 0);
    assert_eq!(places(&fixture.plane), 0);
    fixture.ledger.fail_reads(true);
    assert!(fixture.plane.finish_releases().is_err());
}

#[test]
fn a_thread_finishes_what_is_owed_and_ends_with_it() {
    let fixture = Fixture::new(firecracker(), 4);
    create(&fixture.plane, sandbox(), &exclusive()).unwrap();
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("data"))
        .unwrap()
        .unwrap();
    fixture.plane.finish_attachment(&row).unwrap();
    let plane = Arc::new(fixture.restarted(4));
    plane.finish_in_background();
    // A node with nothing owed has no thread; one whose start finds a server of no sandbox has.
    assert!(!plane.is_finishing());
    *fixture.live.fail_release.lock() = true;
    plane.reconcile(&|_| false).unwrap();
    wait(|| fixture.live.release_calls.load(Ordering::SeqCst) == 1);
    assert!(plane.is_finishing());
    assert_eq!(fixture.live.running(), 1);
    *fixture.live.fail_release.lock() = false;
    wait(|| !plane.is_finishing());
    assert_eq!(fixture.live.running(), 0);
    assert_eq!(places(&plane), 0);
}

fn wait(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "it did not happen in time");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_pass_leaves_the_files_of_a_later_start_alone() {
    // A row another call finished, whose mount a later start made again.
    let fixture = Fixture::new(CapabilityMatrix::simulated(), 4);
    fixture.plane.reconcile(&|_| false).unwrap();
    let mounts = [scratch("tmp", "/scratch", 1)];
    create(&fixture.plane, sandbox(), &mounts).unwrap();
    let mut stale = fixture
        .ledger
        .attachment(&sandbox(), &name("tmp"))
        .unwrap()
        .unwrap()
        .with_phase(AttachmentPhase::Releasing);
    stale.files = vec![host(
        fixture.dir.path().join("gone.delta").to_str().unwrap(),
    )];
    assert!(fixture.plane.finish_attachment(&stale).unwrap());
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("tmp"))
        .unwrap()
        .unwrap();
    assert_eq!(row.phase, AttachmentPhase::Armed, "the later row stands");
}
