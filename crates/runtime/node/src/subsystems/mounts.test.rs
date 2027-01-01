#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;

use agentrun_domain::GuestPath;
use agentrun_identity::{ExecutionGeneration, OperationId, Tenancy};
use agentrun_mounts::credential::Credentials;
use agentrun_mounts::declaration::{ScratchFs, ScratchSpec, SnapshotPolicy};
use agentrun_mounts::scratch::{BaseFormatter, ScratchBases, SparseDeltas};
use agentrun_mounts::{
    AttachmentPhase, AttachmentRecord, CaptureKind, Declaration, DeclarationFields, LiveFsCapture,
    MemoryLedger, MountDomain, MountLedger, MountName, MountSet, PlaneSettings, Providers,
    SessionIdentity, SessionPhase, SessionRecord, Source, StartKind, Unattended,
};
use agentrun_vmm_ir::{Backend, CapabilityMatrix, HostPath};

use super::{PlaneMounts, StoreLedger};
use crate::subsystems::{Cut, LiveMounts, MountPlane, MountRefusal};
use crate::testing::FakeNode;

/// A lifecycle that captures nothing with no user present.
const NONE: Unattended = Unattended {
    expiry_pause: false,
    idle_pause: false,
    replicas: false,
};

/// A pause whose checkpoint keeps the scratch disks.
const HERE: Cut = Cut::Pause {
    drops_scratch: false,
};

#[derive(Debug)]
struct NoFormat;

impl BaseFormatter for NoFormat {
    fn format(&self, _fs: ScratchFs, _file: &Path) -> Result<(), String> {
        Ok(())
    }
}

/// The settings of a plane that lets a sandbox mount `shared` of `dir`.
fn sharing(dir: &std::path::Path) -> PlaneSettings {
    let mut settings = PlaneSettings::new(host(dir, "scratch-deltas"), 1 << 40);
    settings.host_paths = vec![host(dir, "shared")];
    settings
}

fn host(dir: &Path, name: &str) -> HostPath {
    HostPath::from_path(&dir.join(name)).unwrap()
}

fn plane_over(dir: &Path, ledger: Arc<dyn MountLedger>, backend: Backend) -> PlaneMounts {
    let mut matrix = CapabilityMatrix::simulated();
    matrix.backend = backend;
    let plane = agentrun_mounts::MountPlane::new(
        ledger,
        Providers::new(Arc::new(ScratchBases::new(
            host(dir, "scratch-bases"),
            Arc::new(NoFormat),
        ))),
        Credentials::new(None),
        Arc::new(SparseDeltas),
        matrix,
        PlaneSettings::new(host(dir, "scratch-deltas"), 1 << 40),
    );
    PlaneMounts::new(Arc::new(plane))
}

/// A plane over an in-memory ledger, reconciled: a device mount is admitted.
fn plane(dir: &Path) -> PlaneMounts {
    let mounts = plane_over(dir, Arc::new(MemoryLedger::new()), Backend::Simulated);
    mounts.plane().reconcile(&|_| false).unwrap();
    mounts
}

fn scratch(name: &str) -> Declaration {
    Declaration::new(DeclarationFields {
        name: MountName::parse(name).unwrap(),
        guest_path: GuestPath::parse(&format!("/{name}")).unwrap(),
        source: Source::Ephemeral(ScratchSpec {
            keeps_versions: false,
            from_version: None,
            size_bytes: 1 << 30,
            fs: ScratchFs::Ext4,
            owner: None,
            mode: None,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap()
}

fn requested(declarations: Vec<Declaration>) -> LiveMounts {
    LiveMounts {
        mounts: declarations,
        live_fs: None,
        hold_budget_ms: None,
    }
}

#[test]
fn a_sandbox_with_no_mount_is_captured_and_released_with_nothing_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let sandbox = crate::testing::sandbox();
    assert!(mounts.capturable(sandbox, CaptureKind::UserPause).is_ok());
    mounts.release(sandbox).unwrap();
}

#[test]
fn a_sandbox_whose_mounts_hold_no_live_mount_is_capturable_and_torn_down() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let sandbox = crate::testing::sandbox();
    mounts.attach(sandbox, MountSet::default(), LiveFsCapture::NoCapture);
    assert!(
        mounts.capturable(sandbox, CaptureKind::UserPause).is_ok(),
        "no live mount: allowed"
    );
    mounts.release(sandbox).unwrap();
    // A second release finds nothing told of the sandbox.
    mounts.release(sandbox).unwrap();
}

#[test]
fn a_scratch_base_goes_only_where_no_session_holds_it_and_nothing_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let bases = dir.path().join("scratch-bases");
    std::fs::create_dir_all(&bases).unwrap();
    for name in ["ext4-1g.img", "ext4-2g.img", "ext4-3g.img"] {
        std::fs::write(bases.join(name), vec![7; 8_192]).unwrap();
    }
    let held = SessionRecord::acquiring(
        SessionIdentity::ScratchBase {
            shape: agentrun_mounts::ScratchShape::new(ScratchFs::Ext4, 1).unwrap(),
        },
        OperationId::new_create(),
        0,
    );
    assert!(mounts.plane().ledger().insert_session(&held).unwrap());

    let evicted = mounts
        .evict_scratch_bases(&|name| name == "ext4-2g.img")
        .unwrap();
    assert_eq!(evicted, (1, 8_192));
    let left = ["ext4-1g.img", "ext4-2g.img", "ext4-3g.img"].map(|name| bases.join(name).exists());
    assert_eq!(left, [true, true, false]);
}

#[test]
fn a_boot_and_a_restore_carry_a_scratch_disk_that_a_take_and_stock_refuse() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let disk = requested(vec![scratch("cache")]);
    let booted = crate::testing::sandbox();
    mounts
        .admit_live(booted, StartKind::Boot, &disk, NONE)
        .expect("a boot carries the request's scratch disk");
    for start in [StartKind::Restore, StartKind::MovedRestore] {
        mounts
            .admit_live(crate::testing::sandbox(), start, &disk, NONE)
            .expect("a restore carries its checkpoint's scratch disk");
    }
    for start in [StartKind::Take, StartKind::WarmStockBuild] {
        let refused = mounts
            .admit_live(crate::testing::sandbox(), start, &disk, NONE)
            .unwrap_err();
        assert!(
            matches!(refused, MountRefusal::Infeasible { .. }),
            "{start:?}: {refused}"
        );
    }
}

#[test]
fn a_device_mount_waits_for_the_ledger_s_reconciliation() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane_over(
        dir.path(),
        Arc::new(MemoryLedger::new()),
        Backend::Simulated,
    );
    let disk = requested(vec![scratch("cache")]);
    let refused = mounts
        .admit_live(crate::testing::sandbox(), StartKind::Boot, &disk, NONE)
        .unwrap_err();
    let MountRefusal::Failed(error) = refused else {
        panic!("{refused}");
    };
    assert!(agentrun_error::ErrorExt::is_retryable(&error), "{error}");
    mounts.plane().reconcile(&|_| false).unwrap();
    mounts
        .admit_live(crate::testing::sandbox(), StartKind::Boot, &disk, NONE)
        .unwrap();
}

#[test]
fn a_firecracker_boot_takes_a_scratch_disk_whose_drive_names_the_shared_base() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane_over(
        dir.path(),
        Arc::new(MemoryLedger::new()),
        Backend::Firecracker,
    );
    mounts.plane().reconcile(&|_| false).unwrap();
    let sandbox = crate::testing::sandbox();
    mounts
        .admit_live(
            sandbox,
            StartKind::Boot,
            &requested(vec![scratch("cache")]),
            NONE,
        )
        .unwrap();
    let mounted = mounts
        .set_up_live(
            sandbox,
            OperationId::new_create(),
            Tenancy(0),
            ExecutionGeneration(1),
        )
        .unwrap();
    assert_eq!(mounted.data_disks.len(), 1);
    let disk = &mounted.data_disks[0];
    assert!(disk.scratch && !disk.read_only);
    assert!(
        disk.path
            .as_path()
            .starts_with(dir.path().join("scratch-bases")),
        "the drive names the shared base: {}",
        disk.path
    );
    // The plane made no delta of its own: the start's assembly lays the sandbox's.
    assert!(
        !dir.path()
            .join("scratch-deltas")
            .join(sandbox.to_string())
            .exists()
    );
    assert_eq!(mounted.scratch.len(), 1);
    assert_eq!(mounted.scratch[0].data_disk, 0);
    // A teardown removes nothing of the base.
    mounts.release(sandbox).unwrap();
    assert!(disk.path.as_path().exists());

    // A restore keeps its checkpoint's drives, which carry the disk fresh over its base: no
    // drive joins, no row is written, and the run's captures drop the disk.
    let restored = crate::testing::sandbox();
    mounts
        .admit_live(
            restored,
            StartKind::Restore,
            &requested(vec![scratch("cache")]),
            NONE,
        )
        .unwrap();
    let mounted = mounts
        .set_up_live(
            restored,
            OperationId::new_create(),
            Tenancy(1),
            ExecutionGeneration(1),
        )
        .unwrap();
    assert!(mounted.data_disks.is_empty());
    assert!(
        mounts
            .plane()
            .ledger()
            .attachments_of(&restored)
            .unwrap()
            .is_empty()
    );
    let dropped = mounts.capture_unmounts(restored, Cut::Source).scratch;
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].data_disk, 0);
    mounts.release(restored).unwrap();
}

#[test]
fn a_restarted_process_knows_the_scratch_disks_a_restore_s_checkpoint_carried() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane_over(
        dir.path(),
        Arc::new(MemoryLedger::new()),
        Backend::Firecracker,
    );
    let sandbox = crate::testing::sandbox();
    // The row keeps the disk; the ledger holds no row of it.
    mounts.restore(sandbox, &requested(vec![scratch("cache")]));
    assert_eq!(
        mounts.capture_unmounts(sandbox, Cut::Source).scratch.len(),
        1
    );
    mounts.plane().reconcile(&|_| false).unwrap();
    let mounted = mounts
        .set_up_live(
            sandbox,
            OperationId::new_create(),
            Tenancy(1),
            ExecutionGeneration(2),
        )
        .unwrap();
    assert!(mounted.data_disks.is_empty());
    assert!(
        mounts
            .plane()
            .ledger()
            .attachments_of(&sandbox)
            .unwrap()
            .is_empty()
    );
}

fn session(dir: &Path) -> SessionRecord {
    SessionRecord::acquiring(
        SessionIdentity::Directory {
            path: host(dir, "shared"),
            access: agentrun_domain::MountAccess::ReadOnly,
            domain: MountDomain::of_sandbox(&crate::testing::sandbox()),
        },
        OperationId::new_create(),
        1_000,
    )
}

#[test]
fn an_unbound_store_ledger_fails_as_an_unreadable_store() {
    let ledger = StoreLedger::new();
    assert!(ledger.sessions().is_err());
    assert!(ledger.attachments().is_err());
    assert!(format!("{ledger:?}").contains("bound: false"));
}

#[test]
fn the_store_ledger_changes_each_row_by_compare_and_set_and_counts_holders() {
    let node = FakeNode::new();
    let ledger = StoreLedger::new();
    assert!(ledger.bind(node.engine()));
    assert!(!ledger.bind(node.engine()), "a ledger is bound once");

    // Sessions.
    let acquiring = session(node.dir.path());
    assert!(ledger.insert_session(&acquiring).unwrap());
    assert!(
        !ledger.insert_session(&acquiring).unwrap(),
        "an ID is written once"
    );
    let ready = acquiring.ready(agentrun_mounts::Endpoint::Directory {
        path: host(node.dir.path(), "shared"),
    });
    assert!(
        !ledger.swap_session(SessionPhase::Ready, &ready).unwrap(),
        "a lost compare-and-set"
    );
    assert!(
        ledger
            .swap_session(SessionPhase::Acquiring, &ready)
            .unwrap()
    );
    assert_eq!(ledger.session(&acquiring.id).unwrap(), Some(ready.clone()));
    assert_eq!(ledger.sessions().unwrap(), vec![ready.clone()]);

    // Attachments of two sandboxes on the session.
    let first = crate::testing::sandbox();
    let second = crate::testing::sandbox();
    let row = |sandbox, name: &str| {
        AttachmentRecord::prepared(
            sandbox,
            MountDomain::of_sandbox(&sandbox),
            scratch(name),
            ready.id.clone(),
        )
    };
    let a = row(first, "data");
    let b = row(first, "cache");
    let c = row(second, "data");
    for record in [&a, &b, &c] {
        assert!(ledger.insert_attachment(record).unwrap());
    }
    assert!(!ledger.insert_attachment(&a).unwrap(), "one row per mount");
    assert_eq!(ledger.holders(&ready.id).unwrap(), 3);
    let of_first = ledger.attachments_of(&first).unwrap();
    assert_eq!(
        of_first
            .iter()
            .map(|r| r.name().as_str())
            .collect::<Vec<_>>(),
        ["cache", "data"],
        "a sandbox's rows in mount order"
    );
    assert_eq!(ledger.attachments().unwrap().len(), 3);
    assert_eq!(ledger.attachments_of_session(&ready.id).unwrap().len(), 3);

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
        ledger.attachment(&first, a.name()).unwrap(),
        Some(armed.clone())
    );
    assert!(
        !ledger
            .delete_attachment(&first, a.name(), AttachmentPhase::Prepared)
            .unwrap()
    );
    assert!(
        ledger
            .delete_attachment(&first, a.name(), AttachmentPhase::Armed)
            .unwrap()
    );
    assert_eq!(ledger.holders(&ready.id).unwrap(), 2);
    assert!(
        !ledger
            .delete_session(&ready.id, SessionPhase::Acquiring)
            .unwrap()
    );
    // A session that a VM's mount stands on stays.
    let active = b.with_phase(AttachmentPhase::Armed);
    let swapped = ledger.swap_attachment(AttachmentPhase::Prepared, &active);
    assert!(swapped.unwrap());
    let delete = || ledger.delete_session(&ready.id, SessionPhase::Ready);
    assert!(!delete().unwrap());
    let ended = ledger.delete_attachment(&first, b.name(), AttachmentPhase::Armed);
    assert!(ended.unwrap());
    assert!(delete().unwrap());
    assert!(ledger.session(&ready.id).unwrap().is_none());

    // The rows are the node store's: the store's own reads see them.
    let held = node
        .engine()
        .store()
        .node()
        .read(|view| view.holds_mounts(&second))
        .unwrap();
    assert!(held, "the store keeps an ended row whose mounts are held");
}

#[test]
fn a_restarted_adapter_reads_its_sandboxes_back_from_the_store_and_tears_them_down() {
    let node = FakeNode::new();
    let ledger = Arc::new(StoreLedger::new());
    assert!(ledger.bind(node.engine()));
    let mounts = plane_over(
        node.dir.path(),
        Arc::clone(&ledger) as Arc<dyn MountLedger>,
        Backend::Simulated,
    );
    mounts.plane().reconcile(&|_| false).unwrap();
    let sandbox = crate::testing::sandbox();
    mounts
        .admit_live(
            sandbox,
            StartKind::Boot,
            &requested(vec![scratch("cache"), scratch("data")]),
            NONE,
        )
        .unwrap();
    let operation = OperationId::new_create();
    let mounted = mounts
        .set_up_live(sandbox, operation, Tenancy(1), ExecutionGeneration(1))
        .unwrap();
    assert!(mounted.guest.is_empty(), "no guest mounts a simulated disk");
    mounts.activate(sandbox).unwrap();
    let rows = ledger.attachments_of(&sandbox).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.phase == AttachmentPhase::Active));
    let deltas: Vec<HostPath> = rows.iter().flat_map(|row| row.files.clone()).collect();
    assert_eq!(deltas.len(), 2);
    assert!(deltas.iter().all(|delta| delta.as_path().exists()));
    // Two disks of one shape share the base's session.
    assert_eq!(ledger.sessions().unwrap().len(), 1);

    // The process restarts: a new adapter over the same store knows the sandbox again.
    let restarted = plane_over(
        node.dir.path(),
        Arc::clone(&ledger) as Arc<dyn MountLedger>,
        Backend::Simulated,
    );
    assert_eq!(restarted.recover().unwrap(), 1);
    assert_eq!(
        restarted.recover().unwrap(),
        0,
        "a sandbox is read back once"
    );
    restarted.release(sandbox).unwrap();
    assert!(ledger.attachments_of(&sandbox).unwrap().is_empty());
    assert!(
        ledger.sessions().unwrap().is_empty(),
        "the base is released"
    );
    assert!(deltas.iter().all(|delta| !delta.as_path().exists()));
}

#[test]
fn a_capture_that_drops_scratch_disks_has_the_guest_unmount_each_in_name_order() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane_over(
        dir.path(),
        Arc::new(MemoryLedger::new()),
        Backend::Firecracker,
    );
    mounts.plane().reconcile(&|_| false).unwrap();
    let sandbox = crate::testing::sandbox();
    mounts
        .admit_live(
            sandbox,
            StartKind::Boot,
            &requested(vec![scratch("data"), scratch("cache")]),
            NONE,
        )
        .unwrap();
    // A memory pause that stays here keeps them.
    assert!(mounts.capture_unmounts(sandbox, HERE).is_empty());
    let dropped = mounts.capture_unmounts(sandbox, Cut::Source);
    assert!(dropped.live.is_empty());
    let names: Vec<_> = dropped.scratch.iter().map(|d| d.name.to_string()).collect();
    assert_eq!(names, ["cache", "data"]);
    assert_eq!(dropped.scratch[1].data_disk, 1);
    assert_eq!(dropped.scratch[1].guest_path.as_str(), "/data");
    // What a capture's unmount parked is held for the guest's mount again, once.
    let block = agentrun_guest_wire::operations::MountBlockRequest {
        generation: 1,
        name: "cache".into(),
        device: "/dev/vdc".into(),
        guest_path: "/cache".into(),
        fs: agentrun_guest_wire::operations::BlockFilesystem::Ext4,
        root: None,
    };
    mounts.hold_remounts(sandbox, vec![block.clone()]);
    assert_eq!(mounts.take_remounts(sandbox), vec![block]);
    assert!(mounts.take_remounts(sandbox).is_empty());
}

#[test]
fn a_simulated_guest_unmounts_nothing_before_a_capture() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let sandbox = crate::testing::sandbox();
    mounts
        .admit_live(
            sandbox,
            StartKind::Boot,
            &requested(vec![scratch("cache")]),
            NONE,
        )
        .unwrap();
    assert!(mounts.capture_unmounts(sandbox, Cut::Source).is_empty());
}

/// An exporter that answers one socket for every directory, as a virtiofsd it started would.
#[derive(Debug)]
struct OneSocket(HostPath);

impl agentrun_mounts::Provider for OneSocket {
    fn acquire(
        &self,
        _request: &agentrun_mounts::provider::AcquireRequest<'_>,
    ) -> Result<agentrun_mounts::Endpoint, agentrun_error::BoxError> {
        Ok(agentrun_mounts::Endpoint::Socket {
            path: self.0.clone(),
        })
    }

    fn disposition(
        &self,
        _session: &SessionRecord,
    ) -> Result<agentrun_mounts::provider::AcquireDisposition, agentrun_error::BoxError> {
        Ok(agentrun_mounts::provider::AcquireDisposition::Applied(
            agentrun_mounts::Endpoint::Socket {
                path: self.0.clone(),
            },
        ))
    }

    fn probe(
        &self,
        _session: &SessionRecord,
    ) -> Result<agentrun_mounts::provider::Health, agentrun_error::BoxError> {
        Ok(agentrun_mounts::provider::Health::Healthy)
    }

    fn reacquire(
        &self,
        request: &agentrun_mounts::provider::AcquireRequest<'_>,
    ) -> Result<agentrun_mounts::Endpoint, agentrun_error::BoxError> {
        self.acquire(request)
    }

    fn release(
        &self,
        _session: &SessionRecord,
        _deadline: std::time::Instant,
    ) -> Result<agentrun_mounts::provider::Release, agentrun_error::BoxError> {
        Ok(agentrun_mounts::provider::Release::Done)
    }
}

#[test]
fn a_cloud_hypervisor_boot_joins_a_host_directory_as_a_virtio_fs_device_detached_around_a_capture()
{
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    let plane = agentrun_mounts::MountPlane::new(
        Arc::new(MemoryLedger::new()),
        Providers::new(Arc::new(ScratchBases::new(
            host(dir.path(), "scratch-bases"),
            Arc::new(NoFormat),
        )))
        .with_exporter(Arc::new(OneSocket(host(dir.path(), "fs.sock")))),
        Credentials::new(None),
        Arc::new(SparseDeltas),
        CapabilityMatrix::cloud_hypervisor(),
        sharing(dir.path()),
    );
    let mounts = PlaneMounts::new(Arc::new(plane));
    mounts.plane().reconcile(&|_| false).unwrap();
    let directory = Declaration::new(DeclarationFields {
        name: MountName::parse("work").unwrap(),
        guest_path: GuestPath::parse("/workspace").unwrap(),
        source: Source::HostDirectory(agentrun_mounts::declaration::HostDirectory {
            path: HostPath::from_path(&shared).unwrap(),
            access: agentrun_domain::MountAccess::Exclusive,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap();
    let sandbox = crate::testing::sandbox();
    mounts
        .admit_live(
            sandbox,
            StartKind::Boot,
            &requested(vec![directory.clone()]),
            NONE,
        )
        .expect("a boot carries a live filesystem");
    let mounted = mounts
        .set_up_live(
            sandbox,
            OperationId::new_create(),
            Tenancy(1),
            ExecutionGeneration(1),
        )
        .unwrap();
    assert_eq!(mounted.filesystems.len(), 1);
    assert_eq!(mounted.filesystems[0].tag, "work");
    assert_eq!(
        mounted.filesystems[0].socket.as_path(),
        dir.path().join("fs.sock")
    );
    assert_eq!(mounted.guest_filesystems.len(), 1);
    assert_eq!(
        mounted.guest_filesystems[0].guest_path.as_str(),
        "/workspace"
    );
    // A checkpoint detaches its device around the capture: the sandbox is captured, and the
    // plane names the device and where the guest mounts it.
    mounts.capturable(sandbox, CaptureKind::UserPause).unwrap();
    let filesystems = mounts.checkpoint_filesystems(sandbox);
    assert_eq!(filesystems.len(), 1);
    assert_eq!(filesystems[0].device.tag, "work");
    assert_eq!(filesystems[0].guest_path.as_str(), "/workspace");
    // What a capture detached is held for the run that goes on, once.
    mounts.hold_detached(sandbox, filesystems.clone());
    assert_eq!(mounts.take_detached(sandbox), filesystems);
    assert!(mounts.take_detached(sandbox).is_empty());
    // A restore keeps its checkpoint's devices: refused before any room.
    let other = crate::testing::sandbox();
    assert!(matches!(
        mounts.admit_live(other, StartKind::Restore, &requested(vec![directory]), NONE),
        Err(MountRefusal::Infeasible { .. })
    ));
    mounts.release(sandbox).unwrap();
}

/// A backend without hotplug of vhost-user-fs cannot detach a live filesystem around a
/// checkpoint: the sandbox is not captured.
#[test]
fn a_live_filesystem_on_a_backend_without_hotplug_refuses_the_capture() {
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    let mut matrix = CapabilityMatrix::cloud_hypervisor();
    matrix.hotplug = agentrun_vmm_ir::Feature::NO;
    let plane = agentrun_mounts::MountPlane::new(
        Arc::new(MemoryLedger::new()),
        Providers::new(Arc::new(ScratchBases::new(
            host(dir.path(), "scratch-bases"),
            Arc::new(NoFormat),
        )))
        .with_exporter(Arc::new(OneSocket(host(dir.path(), "fs.sock")))),
        Credentials::new(None),
        Arc::new(SparseDeltas),
        matrix,
        sharing(dir.path()),
    );
    let mounts = PlaneMounts::new(Arc::new(plane));
    mounts.plane().reconcile(&|_| false).unwrap();
    let directory = Declaration::new(DeclarationFields {
        name: MountName::parse("work").unwrap(),
        guest_path: GuestPath::parse("/workspace").unwrap(),
        source: Source::HostDirectory(agentrun_mounts::declaration::HostDirectory {
            path: HostPath::from_path(&shared).unwrap(),
            access: agentrun_domain::MountAccess::Exclusive,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap();
    let sandbox = crate::testing::sandbox();
    mounts
        .admit_live(sandbox, StartKind::Boot, &requested(vec![directory]), NONE)
        .unwrap();
    let refused = mounts
        .capturable(sandbox, CaptureKind::UserPause)
        .unwrap_err();
    assert!(refused.contains("live_fs_checkpoint"), "{refused}");
}
