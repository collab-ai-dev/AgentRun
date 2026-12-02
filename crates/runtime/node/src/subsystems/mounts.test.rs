#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;

use agentrun_domain::GuestPath;
use agentrun_identity::{ExecutionGeneration, OperationId, Tenancy};
use agentrun_mounts::credential::Credentials;
use agentrun_mounts::declaration::{ScratchFs, ScratchSpec, SnapshotPolicy};
use agentrun_mounts::scratch::{BaseFormatter, ScratchBases, SparseDeltas};
use agentrun_mounts::{
    AttachmentPhase, AttachmentRecord, Declaration, DeclarationFields, LiveFsCapture, MemoryLedger,
    MountDomain, MountLedger, MountName, MountSet, PlaneSettings, Providers, SessionIdentity,
    SessionPhase, SessionRecord, Source, StartKind,
};
use agentrun_vmm_ir::{Backend, CapabilityMatrix, HostPath};

use super::{PlaneMounts, StoreLedger};
use crate::subsystems::{LiveMounts, MountPlane, MountRefusal};
use crate::testing::FakeNode;

#[derive(Debug)]
struct NoFormat;

impl BaseFormatter for NoFormat {
    fn format(&self, _fs: ScratchFs, _file: &Path) -> Result<(), String> {
        Ok(())
    }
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
            size_bytes: 1 << 30,
            fs: ScratchFs::Ext4,
            owner: None,
            mode: None,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
    })
    .unwrap()
}

fn requested(declarations: Vec<Declaration>) -> LiveMounts {
    LiveMounts {
        mounts: declarations,
        live_fs: None,
    }
}

#[test]
fn a_sandbox_with_no_mount_is_captured_and_released_with_nothing_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let sandbox = crate::testing::sandbox();
    assert!(mounts.capturable(sandbox).is_ok());
    mounts.detach(sandbox).unwrap();
    mounts.reattach(sandbox).unwrap();
    mounts.release(sandbox).unwrap();
}

#[test]
fn a_sandbox_whose_mounts_hold_no_live_mount_is_capturable_and_torn_down() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let sandbox = crate::testing::sandbox();
    mounts.attach(sandbox, MountSet::default(), LiveFsCapture::NoCapture);
    assert!(mounts.capturable(sandbox).is_ok(), "no live mount: allowed");
    mounts.detach(sandbox).unwrap();
    mounts.reattach(sandbox).unwrap();
    mounts.release(sandbox).unwrap();
    // A second release finds nothing told of the sandbox.
    mounts.release(sandbox).unwrap();
}

#[test]
fn a_boot_carries_a_scratch_disk_that_a_restore_a_take_and_stock_refuse() {
    let dir = tempfile::tempdir().unwrap();
    let mounts = plane(dir.path());
    let disk = requested(vec![scratch("cache")]);
    let booted = crate::testing::sandbox();
    mounts
        .admit_live(booted, StartKind::Boot, &disk)
        .expect("a boot carries the request's scratch disk");
    for start in [
        StartKind::Restore,
        StartKind::Take,
        StartKind::WarmStockBuild,
    ] {
        let refused = mounts
            .admit_live(crate::testing::sandbox(), start, &disk)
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
        .admit_live(crate::testing::sandbox(), StartKind::Boot, &disk)
        .unwrap_err();
    let MountRefusal::Failed(error) = refused else {
        panic!("{refused}");
    };
    assert!(agentrun_error::ErrorExt::is_retryable(&error), "{error}");
    mounts.plane().reconcile(&|_| false).unwrap();
    mounts
        .admit_live(crate::testing::sandbox(), StartKind::Boot, &disk)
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
        .admit_live(sandbox, StartKind::Boot, &requested(vec![scratch("cache")]))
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

    // A restore keeps its checkpoint's drives: a scratch disk is refused before any room.
    let refused = mounts
        .admit_live(
            crate::testing::sandbox(),
            StartKind::Restore,
            &requested(vec![scratch("cache")]),
        )
        .unwrap_err();
    match refused {
        MountRefusal::Infeasible { reason } => assert!(reason.contains("`cache`"), "{reason}"),
        other => panic!("{other}"),
    }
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
    assert!(
        ledger
            .delete_session(&ready.id, SessionPhase::Ready)
            .unwrap()
    );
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
