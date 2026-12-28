use std::sync::atomic::Ordering;

use agentrun_domain::MountAccess;
use agentrun_error::{HttpStatus, InternalCode, StatusCode};
use agentrun_identity::{ExecutionGeneration, Tenancy};
use agentrun_vmm_ir::IoEngine;

use super::*;
use crate::declaration::{DeclarationFields, SecretRef};
use crate::test_support::{
    Fixture, fields, foreign, host_directory, in_band, live, live_source, name, sandbox, scratch,
    sibling,
};

fn firecracker() -> CapabilityMatrix {
    CapabilityMatrix::firecracker(IoEngine::Async)
}

fn generation() -> RemountGeneration {
    RemountGeneration::new(Tenancy(0), ExecutionGeneration(1))
}

fn admission<'a>(
    sandbox: SandboxId,
    template: &'a [Declaration],
    request: &'a [Declaration],
) -> AdmissionRequest<'a> {
    AdmissionRequest {
        sandbox,
        start: StartKind::Boot,
        template,
        request,
        live_fs: request
            .iter()
            .chain(template)
            .any(|d| d.kind() == SourceKind::Provider)
            .then_some(LiveFsCapture::DetachOnPause),
        os: GuestOs::Linux,
        networked: true,
        unattended: crate::Unattended::default(),
    }
}

fn reconciled(fixture: &Fixture) {
    fixture.plane.reconcile(&|_| false).unwrap();
}

fn with_secret(mount: &str, path: &str, secret: &str) -> Declaration {
    let mut source = live_source("s3", "bucket", MountAccess::ReadOnly);
    if let Source::Provider(live) = &mut source {
        live.secret_ref = Some(SecretRef::parse(secret).unwrap());
    }
    Declaration::new(fields(mount, path, source)).unwrap()
}

/// Runs a create's flow to `armed`.
fn create(fixture: &Fixture, sandbox: SandboxId, mounts: &[Declaration]) -> Result<ArmedMounts> {
    let admitted = fixture.plane.admit(&admission(sandbox, &[], mounts))?;
    fixture.plane.prepare(sandbox, &admitted.set)?;
    fixture.plane.acquire(sandbox, OperationId::new_create())?;
    fixture.plane.arm(sandbox, generation())
}

#[test]
fn a_device_mount_waits_for_reconciliation_and_a_live_mount_does_not() {
    let fixture = Fixture::new(firecracker(), 4);
    let scratch_only = [scratch("tmp", "/scratch", 1)];
    let error = fixture
        .plane
        .admit(&admission(sandbox(), &[], &scratch_only))
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::MountsUnreconciled)
    );
    let live_only = [live("data", "/data", "v", MountAccess::ReadOnly)];
    assert!(
        fixture
            .plane
            .admit(&admission(sandbox(), &[], &live_only))
            .is_ok()
    );
    assert!(fixture.plane.admit(&admission(sibling(), &[], &[])).is_ok());
    reconciled(&fixture);
    assert!(fixture.plane.is_reconciled());
    let admitted = fixture
        .plane
        .admit(&admission(foreign(), &scratch_only, &[]))
        .unwrap();
    assert_eq!(admitted.scratch_bytes, crate::scratch::GIB);
    assert_eq!(admitted.domain, MountDomain::of_sandbox(&foreign()));
}

#[test]
fn admission_refuses_before_any_side_effect() {
    let fixture = Fixture::new(firecracker(), 1);
    reconciled(&fixture);
    // A name in the template and the request.
    let template = [scratch("tmp", "/scratch", 1)];
    let clash = [scratch("tmp", "/other", 1)];
    assert!(
        fixture
            .plane
            .admit(&admission(sandbox(), &template, &clash))
            .is_err()
    );
    // A provider the node does not register.
    let gcs = [Declaration::new(fields(
        "data",
        "/data",
        live_source("gcs", "v", MountAccess::ReadOnly),
    ))
    .unwrap()];
    let error = fixture
        .plane
        .admit(&admission(sandbox(), &[], &gcs))
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::NodeInfeasible)
    );
    // A live mount without a policy.
    let live_only = [live("data", "/data", "v", MountAccess::ReadOnly)];
    let mut no_policy = admission(sandbox(), &[], &live_only);
    no_policy.live_fs = None;
    assert_eq!(
        fixture.plane.admit(&no_policy).unwrap_err().http_status(),
        HttpStatus::BAD_REQUEST
    );
    // An expiry pause the policy cannot capture.
    let mut expiry = admission(sandbox(), &[], &live_only);
    expiry.unattended.expiry_pause = true;
    assert_eq!(
        fixture.plane.admit(&expiry).unwrap_err().http_status(),
        HttpStatus::CONFLICT
    );
    // A restore adds live mounts alone.
    let mut restore = admission(sandbox(), &[], &template);
    restore.start = StartKind::Restore;
    assert!(fixture.plane.admit(&restore).is_err());
    // A live mount without the network.
    let mut offline = admission(sandbox(), &[], &live_only);
    offline.networked = false;
    assert!(fixture.plane.admit(&offline).is_err());
    assert_eq!(
        fixture
            .plane
            .room()
            .held(&crate::test_support::provider("s3")),
        0
    );
    // The last room is taken, then refused to another sandbox.
    fixture
        .plane
        .admit(&admission(sandbox(), &[], &live_only))
        .unwrap();
    let error = fixture
        .plane
        .admit(&admission(sibling(), &[], &live_only))
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::CapacityUnavailable)
    );
    assert!(fixture.ledger.attachments().unwrap().is_empty());
}

#[test]
fn a_create_runs_from_rows_to_active_and_tears_down() {
    let fixture = Fixture::new(firecracker(), 4);
    reconciled(&fixture);
    let mounts = [
        scratch("tmp", "/scratch", 1),
        scratch("build", "/build", 2 * crate::scratch::GIB),
        live("data", "/data", "shared", MountAccess::ReadOnly),
        live("home", "/home/u", "homes", MountAccess::Exclusive),
        in_band("gcs", "/gcs"),
    ];
    let armed = create(&fixture, sandbox(), &mounts).unwrap();

    let rows = fixture.ledger.attachments_of(&sandbox()).unwrap();
    assert_eq!(rows.len(), 4, "an in-band mount takes no row");
    assert!(rows.iter().all(|row| row.phase == AttachmentPhase::Armed));

    // Drives after the root's, in name order, each naming its shape's shared base: the VM's
    // assembly lays the sandbox's delta over it, so the plane makes none and lists no file.
    assert_eq!(armed.data_disks.len(), 2);
    assert!(armed.data_disks[0].path.as_str().ends_with("/ext4-2g.img"));
    assert_eq!(armed.data_disks[0].size_bytes, 2 * crate::scratch::GIB);
    assert!(armed.data_disks.iter().all(|d| d.scratch && !d.read_only));
    assert_eq!(armed.guest.scratch[1].name, name("tmp"));
    assert_eq!(armed.guest.scratch[1].data_disk, 1);
    for disk in &armed.data_disks {
        assert!(disk.path.as_path().exists(), "each base is built");
    }
    assert!(rows.iter().all(|row| row.files.is_empty()));

    // Live mounts in name order at 2049 + i.
    let ports: Vec<u16> = armed.forwards.iter().map(|f| f.gateway_port).collect();
    assert_eq!(ports, [2049, 2050]);
    assert_eq!(armed.guest.live[0].name, name("data"));
    assert!(armed.guest.live[0].cached && armed.guest.live[0].read_only);
    assert!(!armed.guest.live[1].cached);
    assert_eq!(armed.guest.live[1].generation, generation());
    assert!(armed.filesystems.is_empty());
    assert_eq!(fixture.live.running(), 2);

    fixture.plane.activate(sandbox()).unwrap();
    assert!(
        fixture
            .ledger
            .attachments_of(&sandbox())
            .unwrap()
            .iter()
            .all(|row| row.phase == AttachmentPhase::Active)
    );
    assert_eq!(fixture.metrics.sessions_in(SessionPhase::Ready), 4);

    let teardown = fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(teardown.detached.len(), 4);
    assert_eq!(teardown.released.len(), 4);
    assert!(teardown.failed.is_empty());
    assert!(fixture.ledger.attachments().unwrap().is_empty());
    assert!(fixture.ledger.sessions().unwrap().is_empty());
    assert_eq!(fixture.live.running(), 0);
    for disk in &armed.data_disks {
        assert!(disk.path.as_path().exists(), "no teardown deletes a base");
    }
    assert!(!fixture.plane.room().holds(&sandbox()));
    assert_eq!(fixture.metrics.sessions_in(SessionPhase::Ready), 0);
    // The bases stay for the disk guard.
    assert!(
        fixture
            .dir
            .path()
            .join("scratch-bases/ext4-1g.img")
            .exists()
    );
}

#[test]
fn sandboxes_share_a_session_only_where_their_identities_are_equal() {
    let fixture = Fixture::new(firecracker(), 8);
    reconciled(&fixture);
    let shared = [
        live("data", "/data", "shared", MountAccess::ReadOnly),
        live("home", "/home/u", "homes", MountAccess::Exclusive),
    ];
    let one = create(&fixture, sandbox(), &shared).unwrap();
    let two = create(&fixture, sibling(), &shared).unwrap();
    assert_eq!(
        one.forwards[0].server_port, two.forwards[0].server_port,
        "one server per node"
    );
    assert_ne!(
        one.forwards[1].server_port, two.forwards[1].server_port,
        "an exclusive mount's session names its holder"
    );
    let other_tenant = create(&fixture, foreign(), &shared[..1]).unwrap();
    assert_ne!(
        other_tenant.forwards[0].server_port, one.forwards[0].server_port,
        "the domain is part of the identity"
    );
    assert_eq!(fixture.live.running(), 4);

    fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(
        fixture.live.running(),
        3,
        "the shared server keeps its other holder"
    );
    fixture.plane.teardown(sibling()).unwrap();
    fixture.plane.teardown(foreign()).unwrap();
    assert_eq!(fixture.live.running(), 0);
}

/// Two sandboxes that come at once for one shared volume: a server for each would be two caches
/// of one prefix, and one of them would lose its writes.
#[test]
fn two_first_users_of_a_session_start_one_server() {
    let fixture = Fixture::new(firecracker(), 8);
    let shared = [live("data", "/data", "v", MountAccess::SharedWrite)];
    // The first acquire answers once the test counts itself in, when the second is on its way.
    fixture.live.together.store(2, Ordering::SeqCst);
    let ports: Vec<u16> = std::thread::scope(|scope| {
        let (fixture, shared) = (&fixture, &shared);
        let start = |who| scope.spawn(move || create(fixture, who, shared).unwrap());
        let one = start(sandbox());
        while fixture.live.acquires.load(Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let two = start(sibling());
        std::thread::sleep(Duration::from_millis(50));
        fixture.live.together.store(1, Ordering::SeqCst);
        assert!(fixture.live.wait_for_the_others());
        [one, two]
            .map(|start| start.join().unwrap().forwards[0].server_port)
            .to_vec()
    });
    assert_eq!(ports[0], ports[1]);
    assert_eq!(fixture.live.acquires.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.live.running(), 1);
    fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(fixture.live.running(), 1, "the other one uses it");
    fixture.plane.teardown(sibling()).unwrap();
    assert_eq!(fixture.live.running(), 0);
}

#[test]
fn a_replay_builds_nothing() {
    let fixture = Fixture::new(firecracker(), 4);
    reconciled(&fixture);
    let mounts = [
        live("data", "/data", "v", MountAccess::ReadOnly),
        scratch("tmp", "/scratch", 1),
    ];
    let admitted = fixture
        .plane
        .admit(&admission(sandbox(), &[], &mounts))
        .unwrap();
    fixture.plane.prepare(sandbox(), &admitted.set).unwrap();
    fixture.plane.prepare(sandbox(), &admitted.set).unwrap();
    fixture
        .plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap();
    let rows = fixture.ledger.attachments_of(&sandbox()).unwrap();
    fixture
        .plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap();
    assert_eq!(fixture.live.acquires.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.ledger.attachments_of(&sandbox()).unwrap(), rows);
    let first = fixture.plane.arm(sandbox(), generation()).unwrap();
    assert_eq!(fixture.plane.arm(sandbox(), generation()).unwrap(), first);

    let changed =
        MountSet::new(vec![live("data", "/data", "other", MountAccess::ReadOnly)]).unwrap();
    let error = fixture.plane.prepare(sandbox(), &changed).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::Conflict)
    );
}

#[test]
fn a_lost_acquire_answer_is_settled_by_its_disposition() {
    let fixture = Fixture::new(firecracker(), 4);
    let mounts = [with_secret("data", "/data", "key")];

    // Not applied: the identity is free, the failure is answered, scrubbed.
    *fixture.live.fail_next.lock() =
        Some(("auth refused for secret=hunter2-hunter2".to_string(), false));
    let error = create(&fixture, sandbox(), &mounts).unwrap_err();
    let text = error.to_string();
    assert!(!text.contains("hunter2"), "{text}");
    assert!(text.contains(crate::credential::REDACTED), "{text}");
    assert!(fixture.ledger.sessions().unwrap().is_empty());
    assert_eq!(
        fixture.live.credentials.lock()[0],
        b"secret=hunter2-hunter2\n".to_vec(),
        "the credential reaches the call that starts the server"
    );

    // Applied, its answer lost: the endpoint is adopted.
    *fixture.live.fail_next.lock() = Some(("connection reset".to_string(), true));
    fixture
        .plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap();
    let armed = fixture.plane.arm(sandbox(), generation()).unwrap();
    assert_eq!(armed.forwards.len(), 1);
    fixture.plane.teardown(sandbox()).unwrap();

    // It goes on without its caller: the row stays until a release ended what it made.
    *fixture.live.fail_next.lock() = Some(("timed out".to_string(), true));
    *fixture.live.disposition.lock() = Some(AcquireDisposition::Underway);
    let releases = fixture.live.releases.lock().len();
    assert!(create(&fixture, sandbox(), &mounts).is_err());
    let sessions = fixture.ledger.sessions().unwrap();
    assert_eq!(sessions[0].phase, SessionPhase::Releasing);
    *fixture.live.disposition.lock() = None;
    fixture
        .plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap();
    assert_eq!(fixture.live.releases.lock().len(), releases + 1);
    fixture.plane.teardown(sandbox()).unwrap();

    // The provider cannot say: the session is quarantined and refuses the mount.
    *fixture.live.fail_next.lock() = Some(("crashed".to_string(), true));
    *fixture.live.disposition.lock() = Some(AcquireDisposition::Unknown);
    let admitted = fixture
        .plane
        .admit(&admission(sibling(), &[], &mounts))
        .unwrap();
    fixture.plane.prepare(sibling(), &admitted.set).unwrap();
    assert!(
        fixture
            .plane
            .acquire(sibling(), OperationId::new_create())
            .is_err()
    );
    let sessions = fixture.ledger.sessions().unwrap();
    assert_eq!(sessions[0].phase, SessionPhase::Quarantined);
    let error = fixture
        .plane
        .acquire(sibling(), OperationId::new_create())
        .unwrap_err();
    assert!(matches!(error, MountError::Quarantined { .. }), "{error:?}");
    // It is asked again at each mount: once it can say, the server it made is taken.
    *fixture.live.disposition.lock() = None;
    let acquires = fixture.live.acquires.load(Ordering::SeqCst);
    fixture
        .plane
        .acquire(sibling(), OperationId::new_create())
        .unwrap();
    assert_eq!(fixture.live.acquires.load(Ordering::SeqCst), acquires);
    let sessions = fixture.ledger.sessions().unwrap();
    assert_eq!(sessions[0].phase, SessionPhase::Ready);
}

#[test]
fn a_credential_that_cannot_be_used_starts_no_server() {
    let fixture = Fixture::new(firecracker(), 4);
    let mounts = [with_secret("data", "/data", "absent")];
    let error = create(&fixture, sandbox(), &mounts).unwrap_err();
    assert!(matches!(error, MountError::Credential { .. }), "{error:?}");
    assert_eq!(fixture.live.acquires.load(Ordering::SeqCst), 0);
    assert!(fixture.ledger.sessions().unwrap().is_empty());
}

#[test]
fn a_host_directory_goes_through_the_exporter() {
    let fixture = Fixture::new(CapabilityMatrix::cloud_hypervisor(), 4);
    reconciled(&fixture);
    let shared = fixture.shared();
    let mounts = [host_directory(
        "data",
        "/data",
        &shared,
        MountAccess::ReadOnly,
    )];
    let admitted = fixture
        .plane
        .admit(&admission(sandbox(), &[], &mounts))
        .unwrap();
    assert!(
        admitted.copy_restore,
        "a live filesystem forces a copy restore"
    );
    fixture.plane.prepare(sandbox(), &admitted.set).unwrap();
    fixture
        .plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap();
    let armed = fixture.plane.arm(sandbox(), generation()).unwrap();
    assert_eq!(armed.filesystems.len(), 1);
    assert_eq!(armed.filesystems[0].tag, "data");
    assert_eq!(armed.filesystems[0].socket, fixture.exporter.socket);
    assert_eq!(armed.guest.filesystems[0].guest_path.as_str(), "/data");
    let kinds: Vec<_> = fixture
        .ledger
        .sessions()
        .unwrap()
        .iter()
        .map(|s| s.id.kind())
        .collect();
    assert_eq!(kinds.len(), 2);
    assert!(kinds.contains(&agentrun_identity::MountSessionKind::Directory));
    assert!(kinds.contains(&agentrun_identity::MountSessionKind::Exporter));

    let teardown = fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(
        teardown.released.len(),
        2,
        "the exporter, then its directory"
    );
    assert_eq!(
        teardown.released[0].kind(),
        agentrun_identity::MountSessionKind::Exporter
    );
    assert_eq!(fixture.exporter.releases.load(Ordering::SeqCst), 1);
    assert!(fixture.ledger.sessions().unwrap().is_empty());
}

/// A tenant names any path; only what the operator lists, spelled as it is listed, is mounted.
#[test]
fn a_path_of_the_host_is_mounted_only_where_the_operator_lists_it() {
    let fixture = Fixture::new(CapabilityMatrix::cloud_hypervisor(), 4);
    reconciled(&fixture);
    let shared = fixture.shared();
    std::fs::create_dir(format!("{shared}/below")).unwrap();
    let link = fixture.dir.path().join("link");
    std::os::unix::fs::symlink(&shared, &link).unwrap();
    let refused = |mount: Declaration| {
        let error = fixture
            .plane
            .admit(&admission(sandbox(), &[], &[mount]))
            .unwrap_err();
        assert!(matches!(error, MountError::Invalid { .. }), "{error:?}");
        assert!(fixture.ledger.sessions().unwrap().is_empty());
    };
    for path in ["/etc", &format!("{shared}/below"), link.to_str().unwrap()] {
        refused(host_directory("data", "/data", path, MountAccess::ReadOnly));
    }
    refused(crate::test_support::socket(
        "data",
        "/data",
        &format!("{shared}/fs.sock"),
        MountAccess::ReadOnly,
    ));
    let listed = host_directory("data", "/data", &shared, MountAccess::ReadOnly);
    fixture
        .plane
        .admit(&admission(sandbox(), &[], &[listed]))
        .unwrap();
}

#[test]
fn two_sandboxes_share_a_directory_session_and_each_has_its_own_exporter() {
    let fixture = Fixture::new(CapabilityMatrix::cloud_hypervisor(), 4);
    reconciled(&fixture);
    let shared = fixture.shared();
    let mounts = [host_directory(
        "data",
        "/data",
        &shared,
        MountAccess::ReadOnly,
    )];
    for holder in [sandbox(), crate::test_support::sibling()] {
        let admitted = fixture
            .plane
            .admit(&admission(holder, &[], &mounts))
            .unwrap();
        fixture.plane.prepare(holder, &admitted.set).unwrap();
        fixture
            .plane
            .acquire(holder, OperationId::new_create())
            .unwrap();
    }
    let sessions = fixture.ledger.sessions().unwrap();
    let count = |kind| sessions.iter().filter(|s| s.id.kind() == kind).count();
    assert_eq!(count(agentrun_identity::MountSessionKind::Directory), 1);
    assert_eq!(
        count(agentrun_identity::MountSessionKind::Exporter),
        2,
        "a daemon serves one frontend"
    );
    // The first sandbox's end releases its exporter alone; the directory stays for the second.
    let teardown = fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(teardown.released.len(), 1);
    assert_eq!(
        teardown.released[0].kind(),
        agentrun_identity::MountSessionKind::Exporter
    );
    let left = fixture
        .plane
        .teardown(crate::test_support::sibling())
        .unwrap();
    assert_eq!(left.released.len(), 2, "its exporter, then the directory");
    assert!(fixture.ledger.sessions().unwrap().is_empty());
}

#[test]
fn a_host_directory_without_an_exporter_fails_its_acquire() {
    let dir = tempfile::tempdir().unwrap();
    let bases = Arc::new(crate::scratch::ScratchBases::new(
        HostPath::from_path(&dir.path().join("b")).unwrap(),
        Arc::new(crate::test_support::NoFormat),
    ));
    let mut settings =
        PlaneSettings::new(HostPath::from_path(&dir.path().join("d")).unwrap(), 1 << 40);
    settings.host_paths = vec![HostPath::new("/srv/data").unwrap()];
    let plane = MountPlane::new(
        Arc::new(crate::ledger::MemoryLedger::new()),
        Providers::new(bases),
        Credentials::default(),
        Arc::new(crate::scratch::SparseDeltas),
        CapabilityMatrix::cloud_hypervisor(),
        settings,
    );
    plane.reconcile(&|_| false).unwrap();
    let mounts = [host_directory(
        "data",
        "/data",
        "/srv/data",
        MountAccess::ReadOnly,
    )];
    let admitted = plane.admit(&admission(sandbox(), &[], &mounts)).unwrap();
    plane.prepare(sandbox(), &admitted.set).unwrap();
    let error = plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap_err();
    assert!(matches!(error, MountError::NoExporter { .. }), "{error:?}");
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::NodeInfeasible)
    );
}

#[test]
fn a_pause_releases_the_live_servers_and_keeps_the_count() {
    let fixture = Fixture::new(firecracker(), 1);
    reconciled(&fixture);
    let mounts = [
        live("data", "/data", "v", MountAccess::Exclusive),
        scratch("tmp", "/scratch", 1),
    ];
    let before = create(&fixture, sandbox(), &mounts).unwrap();
    fixture.plane.activate(sandbox()).unwrap();

    let released = fixture.plane.release_live(sandbox()).unwrap();
    assert_eq!(released.detached, [name("data")]);
    assert_eq!(fixture.live.running(), 0, "a paused sandbox runs no server");
    assert!(fixture.plane.room().holds(&sandbox()), "the count stays");
    assert_eq!(
        fixture.ledger.attachments_of(&sandbox()).unwrap().len(),
        1,
        "the scratch row stays"
    );
    // No other sandbox takes the room the paused one holds.
    let other = [live("data", "/data", "w", MountAccess::ReadOnly)];
    assert!(
        fixture
            .plane
            .admit(&admission(sibling(), &[], &other))
            .is_err()
    );

    // The resume acquires each live mount again from its frozen declaration.
    let again = MountSet::new(mounts[..1].to_vec()).unwrap();
    fixture.plane.prepare(sandbox(), &again).unwrap();
    fixture
        .plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap();
    let after = fixture
        .plane
        .arm(
            sandbox(),
            RemountGeneration::new(Tenancy(0), ExecutionGeneration(2)),
        )
        .unwrap();
    assert_eq!(fixture.live.running(), 1);
    assert_ne!(
        after.forwards[0].server_port,
        before.forwards[0].server_port
    );
    assert_eq!(after.forwards[0].gateway_port, 2049);
    assert!(after.guest.live[0].generation > before.guest.live[0].generation);
}

#[test]
fn a_dead_backend_degrades_a_live_device() {
    let fixture = Fixture::new(firecracker(), 4);
    reconciled(&fixture);
    let mounts = [scratch("tmp", "/scratch", 1)];
    let admitted = fixture
        .plane
        .admit(&admission(sandbox(), &[], &mounts))
        .unwrap();
    fixture.plane.prepare(sandbox(), &admitted.set).unwrap();
    assert!(
        fixture.plane.degrade(sandbox(), &name("tmp")).is_err(),
        "no device yet"
    );
    assert!(
        fixture.plane.arm(sandbox(), generation()).is_err(),
        "not acquired"
    );
    fixture
        .plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap();
    fixture.plane.arm(sandbox(), generation()).unwrap();
    fixture.plane.degrade(sandbox(), &name("tmp")).unwrap();
    fixture.plane.degrade(sandbox(), &name("tmp")).unwrap();
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("tmp"))
        .unwrap()
        .unwrap();
    assert_eq!(row.phase, AttachmentPhase::Degraded);
    assert!(fixture.plane.degrade(sandbox(), &name("absent")).is_err());
}

#[test]
fn a_failed_release_is_kept_and_the_sandbox_still_ends() {
    let fixture = Fixture::new(firecracker(), 4);
    let mounts = [live("data", "/data", "v", MountAccess::ReadOnly)];
    create(&fixture, sandbox(), &mounts).unwrap();
    *fixture.live.fail_release.lock() = true;
    let teardown = fixture.plane.teardown(sandbox()).unwrap();
    assert_eq!(teardown.detached, [name("data")]);
    assert_eq!(teardown.failed.len(), 1);
    assert!(
        fixture
            .ledger
            .attachments_of(&sandbox())
            .unwrap()
            .is_empty()
    );
    let sessions = fixture.ledger.sessions().unwrap();
    assert_eq!(sessions[0].phase, SessionPhase::Releasing);
    assert!(!fixture.plane.room().holds(&sandbox()));

    // A later acquire of the same identity finishes the release and starts afresh.
    *fixture.live.fail_release.lock() = false;
    create(&fixture, sibling(), &mounts).unwrap();
    assert_eq!(
        fixture.ledger.sessions().unwrap()[0].phase,
        SessionPhase::Ready
    );
}

#[test]
fn a_lost_compare_and_set_is_the_host_s_failure() {
    let fixture = Fixture::new(firecracker(), 4);
    let mounts = [live("data", "/data", "v", MountAccess::ReadOnly)];
    create(&fixture, sandbox(), &mounts).unwrap();
    let row = fixture
        .ledger
        .attachment(&sandbox(), &name("data"))
        .unwrap()
        .unwrap();
    // Another writer moved the row.
    fixture
        .ledger
        .swap_attachment(
            AttachmentPhase::Armed,
            &row.with_phase(AttachmentPhase::Releasing),
        )
        .unwrap();
    let error = fixture.plane.arm(sandbox(), generation()).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::BackingFailed)
    );
    let stale = row.with_phase(AttachmentPhase::Active);
    let error = fixture
        .plane
        .swap_attachment(AttachmentPhase::Armed, &stale)
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::BackingFailed)
    );
    let error = fixture
        .plane
        .swap_attachment(
            AttachmentPhase::Releasing,
            &row.with_phase(AttachmentPhase::Active),
        )
        .unwrap_err();
    assert!(error.to_string().contains("no such phase change"));
}

#[test]
fn an_unwritable_ledger_fails_the_flow() {
    let fixture = Fixture::new(firecracker(), 4);
    let mounts = [live("data", "/data", "v", MountAccess::ReadOnly)];
    let admitted = fixture
        .plane
        .admit(&admission(sandbox(), &[], &mounts))
        .unwrap();
    fixture.ledger.fail_writes(true);
    let error = fixture.plane.prepare(sandbox(), &admitted.set).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::StoreFailed)
    );
    assert_eq!(fixture.live.acquires.load(Ordering::SeqCst), 0);
}

#[test]
fn many_mounts_are_acquired_at_once_within_the_workers() {
    let fixture = Fixture::new(firecracker(), 64);
    // One after another would never end.
    fixture
        .live
        .together
        .store(ACQUIRE_PARALLELISM, Ordering::SeqCst);
    let mounts: Vec<Declaration> = (0..20)
        .map(|i| {
            live(
                &format!("m{i:02}"),
                &format!("/m{i:02}"),
                &format!("v{i}"),
                MountAccess::ReadOnly,
            )
        })
        .collect();
    let armed = create(&fixture, sandbox(), &mounts).unwrap();
    assert_eq!(armed.forwards.len(), 20);
    assert_eq!(armed.forwards[19].gateway_port, 2049 + 19);
    assert_eq!(fixture.live.running(), 20);
}

#[test]
fn the_described_vm_takes_the_scratch_drives_after_the_root() {
    let fixture = Fixture::new(firecracker(), 4);
    reconciled(&fixture);
    let mounts = [
        scratch("b", "/b", 2 * crate::scratch::GIB),
        scratch("a", "/a", 1),
    ];
    let armed = create(&fixture, sandbox(), &mounts).unwrap();
    let spec = agentrun_vmm_ir::test_support::linux_spec("/vm").unwrap();
    let description = armed.describe(spec).unwrap();
    let drives = description.layout();
    let data: Vec<_> = drives
        .drives()
        .iter()
        .filter(|d| matches!(d.role, agentrun_vmm_ir::DriveRole::DataDisk { .. }))
        .map(|d| d.path.clone())
        .collect();
    assert_eq!(data.len(), 2);
    // In name order: `a` (1 GiB) first, then `b`.
    assert!(data[0].as_str().ends_with("/ext4-1g.img"), "{data:?}");
    assert!(data[1].as_str().ends_with("/ext4-2g.img"), "{data:?}");
}

#[test]
fn the_unused_fields_of_declarations_stay_unused() {
    let fixture = Fixture::new(firecracker(), 4);
    let f: DeclarationFields = fields("x", "/x", live_source("s3", "v", MountAccess::ReadOnly));
    let declaration = Declaration::new(f).unwrap();
    let (identity, inner) = fixture
        .plane
        .session_identities(sandbox(), &declaration)
        .unwrap()
        .unwrap();
    assert!(inner.is_none());
    assert_eq!(identity.provider().unwrap().as_str(), "s3");
    assert!(
        fixture
            .plane
            .session_identities(sandbox(), &in_band("b", "/b"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_capture_reads_each_live_mounts_locality_from_its_provider() {
    let set = MountSet::new(vec![live("data", "/data", "v", MountAccess::ReadOnly)]).unwrap();
    let local = Fixture::node_local(firecracker(), 4);
    let error = local
        .plane
        .check_capture(
            &set,
            LiveFsCapture::RemountOnResume,
            CaptureKind::PausedMove,
        )
        .unwrap_err();
    assert_eq!(
        error.not_capturable().unwrap().reason(),
        crate::capture::NotCapturableReason::LiveFsNodeLocal
    );
    let remote = Fixture::new(firecracker(), 4);
    assert_eq!(
        remote
            .plane
            .check_capture(
                &set,
                LiveFsCapture::RemountOnResume,
                CaptureKind::PausedMove
            )
            .unwrap(),
        Verdict::Allowed
    );
    assert_eq!(
        remote
            .plane
            .check_capture(&set, LiveFsCapture::DetachOnPause, CaptureKind::UserPause)
            .unwrap(),
        Verdict::AllowedOnceUnheld
    );
}

#[test]
fn an_exporter_whose_daemon_ended_is_started_again_before_a_run_attaches_its_device() {
    let fixture = Fixture::new(CapabilityMatrix::cloud_hypervisor(), 4);
    reconciled(&fixture);
    let shared = fixture.shared();
    let mounts = [host_directory(
        "data",
        "/data",
        &shared,
        MountAccess::ReadOnly,
    )];
    let admitted = fixture
        .plane
        .admit(&admission(sandbox(), &[], &mounts))
        .unwrap();
    fixture.plane.prepare(sandbox(), &admitted.set).unwrap();
    fixture
        .plane
        .acquire(sandbox(), OperationId::new_create())
        .unwrap();
    fixture.plane.arm(sandbox(), generation()).unwrap();

    // A daemon that serves starts nothing.
    assert_eq!(fixture.plane.rebind_filesystems(sandbox()).unwrap(), 0);
    assert_eq!(fixture.exporter.reacquires.load(Ordering::SeqCst), 0);

    // The device detached and the daemon ended with its one connection.
    fixture.exporter.ended.store(true, Ordering::SeqCst);
    assert_eq!(fixture.plane.rebind_filesystems(sandbox()).unwrap(), 1);
    assert_eq!(fixture.exporter.reacquires.load(Ordering::SeqCst), 1);
    let exporter = fixture
        .ledger
        .sessions()
        .unwrap()
        .into_iter()
        .find(|s| s.id.kind() == agentrun_identity::MountSessionKind::Exporter)
        .unwrap();
    assert_eq!(exporter.phase, crate::session::SessionPhase::Ready);
    assert_eq!(
        exporter.endpoint,
        Some(crate::session::Endpoint::Socket {
            path: fixture.exporter.socket.clone()
        }),
        "the daemon serves the same socket"
    );
    // Started once: a second call finds it serving.
    assert_eq!(fixture.plane.rebind_filesystems(sandbox()).unwrap(), 0);
    // A sandbox with no filesystem starts nothing.
    assert_eq!(fixture.plane.rebind_filesystems(sibling()).unwrap(), 0);
}
