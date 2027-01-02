//! The mount plane with the simulated backend and an in-memory ledger, as the node drives it: a
//! create's scratch disks join the VM through the driver, a capture sees them, teardown removes
//! them, and a restarted plane reconciles against a VM that still holds its devices.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::{GuestPath, MountAccess, ProviderName, Volume};
use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode};
use agentrun_identity::{ExecutionGeneration, MountSessionKind, OperationId, SandboxId, Tenancy};
use agentrun_mounts::declaration::{
    DeclarationFields, ProviderMount, ScratchFs, ScratchMode, ScratchOwner, ScratchSpec,
    SnapshotPolicy,
};
use agentrun_mounts::scratch::{BaseFormatter, GIB, SparseDeltas};
use agentrun_mounts::{
    AdmissionRequest, AttachmentPhase, Declaration, MemoryLedger, MountLedger, MountName,
    MountPlane, PlaneSettings, Providers, ReconcileClass, RemountGeneration, ScratchBases,
    ScratchShape, Source, StartKind,
};
use agentrun_vmm_driver::{
    CaptureRequest, CreateRequest, Driver, MemoryForm, NetworkAttachment, StartRequest,
};
use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_ir::{DriveRole, GuestOs, HostPath, OwnerClaim, OwnerKey};
use agentrun_vmm_simulated::{SimBackend, SimConfig, SimHost};

/// Writes a marker where a filesystem would be: no `mkfs` on a development host.
#[derive(Debug)]
struct Marker;

impl BaseFormatter for Marker {
    fn format(&self, fs: ScratchFs, file: &Path) -> Result<(), String> {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(file)
            .map_err(|e| e.to_string())?;
        file.write_all(fs.as_str().as_bytes())
            .map_err(|e| e.to_string())
    }
}

struct Node {
    dir: tempfile::TempDir,
    backend: SimBackend,
    key: OwnerKey,
    ledger: Arc<MemoryLedger>,
}

impl Node {
    fn new() -> Self {
        let dir = tempfile::Builder::new().prefix("m").tempdir().unwrap();
        let key = OwnerKey::from_bytes([5; 32]);
        let mut config = SimConfig::new(dir.path(), key.clone());
        config.kill_exit_bound = Duration::from_millis(50);
        let backend = SimBackend::new(config, SimHost::new()).unwrap();
        Node {
            dir,
            backend,
            key,
            ledger: Arc::new(MemoryLedger::new()),
        }
    }

    /// A plane over the node's ledger: a restarted control process makes a new one.
    fn plane(&self) -> MountPlane {
        let bases = ScratchBases::new(self.path("data/scratch-bases"), Arc::new(Marker));
        MountPlane::new(
            Arc::clone(&self.ledger) as Arc<dyn MountLedger>,
            Providers::new(Arc::new(bases)),
            agentrun_mounts::credential::Credentials::default(),
            Arc::new(SparseDeltas),
            self.backend.capabilities().clone(),
            PlaneSettings::new(self.path("data/scratch"), 64 * GIB),
        )
    }

    fn path(&self, below: &str) -> HostPath {
        HostPath::from_path(&self.dir.path().join(below)).unwrap()
    }
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn scratch(name: &str, path: &str, gib: u64) -> Declaration {
    Declaration::new(DeclarationFields {
        name: MountName::parse(name).unwrap(),
        guest_path: GuestPath::parse(path).unwrap(),
        source: Source::Ephemeral(ScratchSpec {
            keeps_versions: false,
            from_version: None,
            size_bytes: gib * GIB - 1,
            fs: ScratchFs::Ext4,
            owner: Some(ScratchOwner::parse("1000").unwrap()),
            mode: Some(ScratchMode::new(0o1777).unwrap()),
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap()
}

fn admission<'a>(request: &'a [Declaration]) -> AdmissionRequest<'a> {
    AdmissionRequest {
        sandbox: sandbox(),
        start: StartKind::Boot,
        template: &[],
        request,
        live_fs: None,
        os: GuestOs::Linux,
        networked: false,
        unattended: agentrun_mounts::Unattended::default(),
    }
}

fn generation() -> RemountGeneration {
    RemountGeneration::new(Tenancy(0), ExecutionGeneration(1))
}

#[test]
fn scratch_disks_join_the_vm_through_the_driver_and_leave_with_the_sandbox() {
    let node = Node::new();
    let plane = node.plane();
    let mounts = [scratch("work", "/work", 1), scratch("cache", "/cache", 2)];

    let refused = plane.admit(&admission(&mounts)).unwrap_err();
    assert_eq!(
        refused.status_code(),
        StatusCode::Internal(InternalCode::MountsUnreconciled)
    );
    assert!(refused.is_retryable());
    plane.reconcile(&|_| false).unwrap();

    let admitted = plane.admit(&admission(&mounts)).unwrap();
    assert_eq!(admitted.scratch_bytes, 3 * GIB);
    plane.prepare(sandbox(), &admitted.set).unwrap();
    plane.acquire(sandbox(), OperationId::new_create()).unwrap();
    let armed = plane.arm(sandbox(), generation()).unwrap();
    assert!(
        armed.guest.scratch.is_empty(),
        "no simulated guest mounts a scratch disk"
    );
    assert_eq!(armed.data_disks.len(), 2);

    let mut spec = linux_spec(node.dir.path().to_str().unwrap()).unwrap();
    spec.cpu_template = node.backend.cpu_template();
    let description = armed.describe(spec).unwrap();
    let scratch_drives: Vec<_> = description
        .layout()
        .drives()
        .iter()
        .filter(|drive| matches!(drive.role, DriveRole::DataDisk { .. }))
        .cloned()
        .collect();
    assert_eq!(scratch_drives.len(), 2);
    assert!(
        scratch_drives[0].path.as_str().ends_with("/cache.delta"),
        "name order"
    );
    assert!(scratch_drives.iter().all(|drive| !drive.read_only));

    let claim = OwnerClaim::sign(&node.key, sandbox(), Some(sandbox().tenant()), 1, [8; 32]);
    let vm = node
        .backend
        .create(
            OperationId::new_create(),
            CreateRequest {
                start: StartRequest {
                    description: &description,
                    owner: &claim,
                    template: "t0a1b2c3/base:1",
                    network_adapter_profile_version: 1,
                    network: NetworkAttachment::None,
                    devices: Vec::new(),
                    deadline: Instant::now() + Duration::from_secs(30),
                    process: None,
                    steps: None,
                },
                kernel: None,
                boot_args: "console=off",
                boot_line: agentrun_vmm_driver::BootLine::default(),
            },
        )
        .unwrap();
    plane.activate(sandbox()).unwrap();

    // A capture sees each scratch drive as a writable disk of the VM.
    let snapshots = node.dir.path().join("snapshots/one");
    std::fs::create_dir_all(&snapshots).unwrap();
    let capture = node
        .backend
        .snapshot(
            OperationId::new_create(),
            &vm,
            CaptureRequest {
                dir: &snapshots,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(30),
            },
        )
        .unwrap();
    for drive in &scratch_drives {
        assert!(capture.disks.iter().any(|disk| disk.drive == drive.index));
    }
    assert_eq!(capture.description.spec().data_disks.len(), 2);
    assert!(
        capture
            .description
            .spec()
            .data_disks
            .iter()
            .all(|d| d.scratch)
    );

    node.backend.kill(OperationId::new_create(), vm).unwrap();
    let teardown = plane.teardown(sandbox()).unwrap();
    assert_eq!(teardown.detached.len(), 2);
    for drive in &scratch_drives {
        assert!(
            !drive.path.as_path().exists(),
            "the deltas go with the sandbox"
        );
    }
    assert!(node.ledger.sessions().unwrap().is_empty());
    assert!(
        node.dir
            .path()
            .join("data/scratch-bases/ext4-2g.img")
            .exists(),
        "a teardown removes nothing of a base"
    );
}

/// The base of a scratch disk can stand before any sandbox mounts one, and no session holds it.
#[test]
fn a_base_is_prepared_ahead_of_its_first_disk() {
    let node = Node::new();
    let plane = node.plane();
    let shape = |gib| ScratchShape::new(ScratchFs::Ext4, gib).unwrap();
    let base = |gib: u32| (node.dir.path()).join(format!("data/scratch-bases/ext4-{gib}g.img"));
    assert!(plane.prepare_scratch(shape(2)).unwrap());
    assert!(plane.prepare_scratch(shape(2)).unwrap(), "it stands");
    assert!(base(2).is_file());
    assert!(node.ledger.sessions().unwrap().is_empty());
    // The node sells 64 GiB: no disk of more comes here.
    assert!(!plane.prepare_scratch(shape(65)).unwrap());
    assert!(!base(65).exists());
}

#[test]
fn the_simulated_backend_refuses_what_it_does_not_serve() {
    let node = Node::new();
    let plane = node.plane();
    plane.reconcile(&|_| false).unwrap();
    let live = Declaration::new(DeclarationFields {
        name: MountName::parse("data").unwrap(),
        guest_path: GuestPath::parse("/data").unwrap(),
        source: Source::Provider(ProviderMount {
            provider: ProviderName::parse("s3").unwrap(),
            volume: Volume::parse("bucket").unwrap(),
            subpath: None,
            secret_ref: None,
            access: MountAccess::ReadOnly,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap();
    let mut request = admission(std::slice::from_ref(&live));
    request.networked = true;
    let error = plane.admit(&request).unwrap_err();
    assert!(matches!(
        error.status_code(),
        StatusCode::Public(answer) if answer.code == PublicCode::UnsupportedCombination
    ));
}

#[test]
fn a_restarted_plane_reconciles_against_the_vms_that_still_hold_their_devices() {
    let node = Node::new();
    let first = node.plane();
    first.reconcile(&|_| false).unwrap();
    let mounts = [scratch("work", "/work", 1)];
    let admitted = first.admit(&admission(&mounts)).unwrap();
    first.prepare(sandbox(), &admitted.set).unwrap();
    first.acquire(sandbox(), OperationId::new_create()).unwrap();
    first.arm(sandbox(), generation()).unwrap();
    first.activate(sandbox()).unwrap();
    drop(first);

    // The base vanished while the process was down; the VM still runs on its delta.
    std::fs::remove_file(node.dir.path().join("data/scratch-bases/ext4-1g.img")).unwrap();
    let restarted = node.plane();
    assert!(!restarted.is_reconciled());
    assert!(
        restarted
            .admit(&admission(&[scratch("more", "/more", 1)]))
            .is_err()
    );
    let report = restarted.reconcile(&|s| *s == sandbox()).unwrap();
    let base = node.ledger.sessions().unwrap()[0].clone();
    assert_eq!(base.id.kind(), MountSessionKind::ScratchBase);
    assert_eq!(report.class_of(&base.id), Some(ReconcileClass::Degraded));
    let row = node
        .ledger
        .attachment(&sandbox(), &MountName::parse("work").unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(row.phase, AttachmentPhase::Degraded);
    assert!(restarted.is_reconciled());

    // Once the VM is gone, the next pass builds the base again for the next start.
    let report = restarted.reconcile(&|_| false).unwrap();
    assert_eq!(report.class_of(&base.id), Some(ReconcileClass::Reacquired));
    assert!(
        node.dir
            .path()
            .join("data/scratch-bases/ext4-1g.img")
            .exists()
    );
    restarted.teardown(sandbox()).unwrap();
    assert!(node.ledger.attachments().unwrap().is_empty());
}
