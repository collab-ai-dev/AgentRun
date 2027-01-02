//! The Firecracker driver through the driver interface, against a fake Firecracker API server on
//! a Unix socket: every request the driver sends, its order and body, and how each error answer
//! and each bound that passes maps to a disposition.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_chains::{BaseSource, DataDirectory, Drive, WriterOptions};
use agentrun_domain::{SandboxLimits, Size, TokenRate};
use agentrun_identity::{OperationId, SandboxId};
use agentrun_vmm_driver::cpu_template::derived_set;
use agentrun_vmm_driver::discovery::AdoptionExpectation;
use agentrun_vmm_driver::endpoint::{EndpointKind, EndpointOwner};
use agentrun_vmm_driver::jail::cgroup::{CpuShare, MemoryOverhead};
use agentrun_vmm_driver::timeouts::Timeouts;
use agentrun_vmm_driver::{
    Capture, CaptureForm, CaptureRequest, CreateRequest, CutBase, DiskCutRequest, DiskFate,
    Disposition, Driver, DriverError, ExitStatus, MemoryForm, MemorySource, NetworkAttachment,
    ResizeRequest, RestoreRequest, RoundRequest, StartRequest, Vm,
};
use agentrun_vmm_firecracker::config::{
    BinaryFacts, CaptureWrites, FirecrackerConfig, NodeFeatures,
};
use agentrun_vmm_firecracker::manifest::{
    CheckpointManifest, MEMORY_FILE, MemoryForm as ManifestForm, STATE_FILE,
};
use agentrun_vmm_firecracker::process::VmmHost as _;
use agentrun_vmm_firecracker::{FirecrackerDriver, FirecrackerVm, Phase};
use agentrun_vmm_ir::test_support::{linux_spec, networked_spec, resizable_spec};
use agentrun_vmm_ir::{
    HostPath, HostProofs, IoEngine, KvmAbiClass, OwnerClaim, OwnerKey, OwnerManifest, RestoreMode,
    Root, RootBacking, VmDescription, VmSpec,
};
use support::{Behavior, FakeHost, HostCall};

const GENERATION: u64 = 4;

struct Node {
    dir: tempfile::TempDir,
    rt: tokio::runtime::Runtime,
    host: Arc<FakeHost>,
    driver: FirecrackerDriver,
    key: OwnerKey,
    writer: PathBuf,
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn features() -> NodeFeatures {
    NodeFeatures {
        rounds: true,
        proofs: HostProofs::ALL,
        ..NodeFeatures::minimal()
    }
}

fn timeouts() -> Timeouts {
    Timeouts {
        control: Duration::from_secs(2),
        boot: Duration::from_secs(2),
        snapshot_floor: Duration::from_secs(5),
        pause_resume: Duration::from_millis(300),
        api_ready: Duration::from_secs(2),
        kill_exit: Duration::from_millis(300),
    }
}

fn config(
    dir: &Path,
    host: &FakeHost,
    key: &OwnerKey,
    rt: &tokio::runtime::Runtime,
    features: NodeFeatures,
) -> FirecrackerConfig {
    FirecrackerConfig {
        system_dir: dir.to_path_buf(),
        binary: "/opt/firecracker".into(),
        template_helper: None,
        owner_key: key.clone(),
        host_cpu_identity: b"test-cpu".to_vec(),
        facts: BinaryFacts::pinned("1.18.0-dev"),
        kvm_abi: KvmAbiClass::Linux {
            major: 6,
            minor: 8,
            pvm: false,
        },
        guest_mark: None,
        features,
        track_dirty_pages: true,
        capture_writes: CaptureWrites::Direct,
        guest_disk_read_ahead_kib: 1024,
        disk_queues: 4,
        burst_restores_at: 10,
        netns_path: HostPath::from_path(&host.netns).unwrap(),
        timeouts: timeouts(),
        overhead: MemoryOverhead::default(),
        runtime: rt.handle().clone(),
    }
}

fn node_with(features: NodeFeatures) -> Node {
    node_timed(features, timeouts())
}

fn node_timed(features: NodeFeatures, timeouts: Timeouts) -> Node {
    node_configured(features, |settings, _| settings.timeouts = timeouts)
}

/// A node whose driver's settings `change` edits, given the node's directory.
fn node_configured(
    features: NodeFeatures,
    change: impl FnOnce(&mut FirecrackerConfig, &Path),
) -> Node {
    let dir = tempfile::Builder::new()
        .prefix("f")
        .tempdir_in("/tmp")
        .unwrap();
    let rt = runtime();
    let key = OwnerKey::from_bytes([9; 32]);
    let host = FakeHost::new(dir.path());
    let mut settings = config(dir.path(), &host, &key, &rt, features);
    change(&mut settings, dir.path());
    let driver = FirecrackerDriver::new(settings, host.clone()).unwrap();
    // A drive chain: a raw base and the root's first writer over it.
    let data = DataDirectory::open(&dir.path().join("data")).unwrap();
    let vm = data.delta_root().unwrap().vm("vm1").unwrap();
    let base = dir.path().join("base.img");
    fs::File::create(&base).unwrap().set_len(1 << 30).unwrap();
    let drive = Drive::new(vm.clone(), 1, &dir.path().join("setup-link"));
    drive
        .create(
            BaseSource::File(&base),
            1 << 30,
            WriterOptions {
                allocate_ahead: 0,
                ..WriterOptions::default()
            },
        )
        .unwrap();
    let images = dir.path().join("images");
    fs::create_dir(&images).unwrap();
    Node {
        writer: vm.file("drive-1.cow"),
        dir,
        rt,
        host,
        driver,
        key,
    }
}

fn node() -> Node {
    node_with(features())
}

impl Node {
    fn spec(&self, spec: VmSpec) -> VmDescription {
        let mut spec = spec;
        spec.cpu_template = derived_set(b"test-cpu").pinned;
        if let Root::Block { backing, .. } = &mut spec.root {
            *backing = RootBacking::LocalChain {
                writer: HostPath::from_path(&self.writer).unwrap(),
                size_bytes: 1 << 30,
            };
        }
        VmDescription::new(spec).unwrap()
    }

    fn description(&self) -> VmDescription {
        self.spec(linux_spec(self.images().to_str().unwrap()).unwrap())
    }

    fn images(&self) -> PathBuf {
        self.dir.path().join("images")
    }

    fn claim(&self) -> OwnerClaim {
        OwnerClaim::sign(
            &self.key,
            sandbox(),
            Some(sandbox().tenant()),
            GENERATION,
            [7; 32],
        )
    }

    fn checkpoint_dir(&self, name: &str) -> PathBuf {
        let dir = self.dir.path().join("checkpoints").join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn create(&self, description: &VmDescription) -> Result<FirecrackerVm, DriverError> {
        let claim = self.claim();
        let kernel = HostPath::new("/kernels/vmlinux").unwrap();
        self.driver.create(
            op(),
            CreateRequest {
                start: start(description, &claim),
                kernel: Some(&kernel),
                boot_args: "console=off quiet",
                boot_line: agentrun_vmm_driver::BootLine {
                    reclaim_min_age_ms: 5_000,
                    ..agentrun_vmm_driver::BootLine::default()
                },
            },
        )
    }

    fn vmm(&self, vm: &FirecrackerVm) -> Arc<support::FakeVmm> {
        self.host.vmm(vm.pid())
    }
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn op() -> OperationId {
    OperationId::new_create()
}

fn start<'a>(description: &'a VmDescription, claim: &'a OwnerClaim) -> StartRequest<'a> {
    StartRequest {
        description,
        owner: claim,
        template: "t0a1b2c3/base:1",
        network_adapter_profile_version: 1,
        network: NetworkAttachment::None,
        devices: Vec::new(),
        deadline: Instant::now() + Duration::from_secs(30),
        process: None,
        steps: None,
    }
}

fn capture(dir: &Path, memory: MemoryForm) -> CaptureRequest<'_> {
    CaptureRequest {
        dir,
        memory,
        discards: None,
        deadline: Instant::now() + Duration::from_secs(30),
    }
}

// ---- create

#[test]
fn a_create_configures_the_vm_in_order_and_starts_it() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    assert_eq!(
        vmm.lines(),
        [
            "PUT /machine-config",
            "PUT /boot-source",
            "PUT /drives/d0",
            "PUT /drives/d1",
            "PUT /drives/d2",
            "PUT /drives/d3",
            "PUT /vsock",
            "PUT /balloon",
            "PUT /actions",
        ]
    );
    let requests = vmm.requests();
    assert_eq!(requests[0].body["track_dirty_pages"], true);
    assert_eq!(requests[0].body["vcpu_count"], 2);
    let line = requests[1].body["boot_args"].as_str().unwrap();
    assert!(
        line.starts_with("console=off quiet init=/agentrun/init agentrun_root=block:/dev/vdb"),
        "{line}"
    );
    assert!(line.contains(" damon_reclaim.min_age=5000000 "), "{line}");
    assert!(
        line.ends_with(
            " page_reporting.page_reporting_order=6 mitigations=off nowatchdog selinux=0 \
             debugfs=off nopvspin"
        ),
        "{line}"
    );
    assert_eq!(requests[3].body["io_engine"], "LocalCow");
    assert_eq!(requests[3].body["path_on_host"], "d1");
    assert_eq!(requests[2].body["io_engine"], "Sync");
    assert_eq!(
        requests[8].body,
        serde_json::json!({"action_type": "InstanceStart"})
    );
    assert_eq!(vm.phase(), Phase::Running);
    // The links, the moved files and the owner manifest.
    let run_dir = vm.run_dir().to_path_buf();
    assert_eq!(fs::read_link(run_dir.join("d1")).unwrap(), node.writer);
    assert!(run_dir.join("api.sock").exists() && run_dir.join("vsock.sock").exists());
    assert!(!run_dir.join("vmm").exists());
    let manifest = OwnerManifest::decode(&fs::read(run_dir.join("owner.json")).unwrap()).unwrap();
    assert_eq!(manifest.pid, vm.pid());
    assert_eq!(manifest.io_engine, Some(IoEngine::Sync));
    assert_eq!(manifest.track_dirty_pages, Some(true));
    assert!(matches!(node.host.calls()[1], HostCall::MemoryMax(_)));
    // The VMM was made to reach the writer's chain directory.
    assert_eq!(
        node.host.chain_dirs.lock().as_slice(),
        [fs::canonicalize(&node.writer)
            .unwrap()
            .parent()
            .map(Path::to_path_buf)]
    );
    // The writable disk's writer is the VMM account's before the VMM opens it.
    assert!(
        node.host
            .given
            .lock()
            .iter()
            .any(|path| fs::canonicalize(path).ok() == fs::canonicalize(&node.writer).ok()),
        "the writer was not given: {:?}",
        node.host.given.lock()
    );
}

#[test]
fn a_create_with_a_nic_passes_its_queue() {
    let node = node();
    let description = node.spec(networked_spec(node.images().to_str().unwrap()).unwrap());
    let tap = EndpointOwner::from_fd(
        "tap",
        EndpointKind::TapQueue,
        fs::File::open("/dev/null").unwrap().into(),
    )
    .unwrap();
    let ns = EndpointOwner::from_path("ns", EndpointKind::Namespace, &node.host.netns).unwrap();
    let epoch = agentrun_identity::ProcessEpoch::new_v7();
    let claim = node.claim();
    let mut request = start(&description, &claim);
    request.network = NetworkAttachment::JailTaps {
        queues: vec![tap.lend(epoch).unwrap()],
        namespace: ns.lend(epoch).unwrap(),
    };
    let kernel = HostPath::new("/kernels/vmlinux").unwrap();
    let vm = node
        .driver
        .create(
            op(),
            CreateRequest {
                start: request,
                kernel: Some(&kernel),
                boot_args: "",
                boot_line: agentrun_vmm_driver::BootLine::default(),
            },
        )
        .unwrap();
    assert_eq!(
        node.host.calls()[0],
        HostCall::Launch {
            taps: 1,
            resizable: false
        }
    );
    let nic = node
        .vmm(&vm)
        .requests()
        .into_iter()
        .find(|r| r.path == "/network-interfaces/eth0")
        .unwrap();
    assert_eq!(nic.body["host_dev_name"], "fd:3");
    assert_eq!(nic.body["guest_mac"], "02:00:00:00:00:01");
    assert_eq!(vm.manifest().tap_queue_fds, vec![3]);
    let taken = node.driver.tap_queues(&vm).unwrap();
    assert_eq!(taken.len(), 1);
    assert_eq!(*node.host.process(vm.pid()).taken.lock(), vec![3]);
}

#[test]
fn a_vm_started_on_a_pooled_process_records_the_queue_its_run_was_lent() {
    use agentrun_vmm_ir::{JailNetwork, JailShape};
    let node = node();
    // A VM with no writer of its own is laid out in its process's own directory: its root is a
    // device.
    let mut spec = networked_spec(node.images().to_str().unwrap()).unwrap();
    if let Root::Block { backing, .. } = &mut spec.root {
        let size_bytes = backing.size_bytes();
        *backing = RootBacking::LocalChain {
            writer: HostPath::new("/dev/null").unwrap(),
            size_bytes,
        };
    }
    spec.cpu_template = derived_set(b"test-cpu").pinned;
    let description = VmDescription::new(spec).unwrap();
    *node.host.jailed.lock() = vec![7];
    let taken = node
        .driver
        .claim_pooled(op(), JailShape::new(JailNetwork::Jailed, false), &|_| true)
        .unwrap();
    let tap = EndpointOwner::from_fd(
        "tap",
        EndpointKind::TapQueue,
        fs::File::open("/dev/null").unwrap().into(),
    )
    .unwrap();
    let ns = EndpointOwner::from_path("ns", EndpointKind::Namespace, &node.host.netns).unwrap();
    let epoch = agentrun_identity::ProcessEpoch::new_v7();
    let claim = node.claim();
    let mut request = start(&description, &claim);
    request.process = Some(taken);
    request.network = NetworkAttachment::JailTaps {
        queues: vec![tap.lend(epoch).unwrap()],
        namespace: ns.lend(epoch).unwrap(),
    };
    let kernel = HostPath::new("/kernels/vmlinux").unwrap();
    let vm = node
        .driver
        .create(
            op(),
            CreateRequest {
                start: request,
                kernel: Some(&kernel),
                boot_args: "",
                boot_line: agentrun_vmm_driver::BootLine::default(),
            },
        )
        .unwrap();
    assert_eq!(vm.backend_id(), taken);
    // The process was born holding the queue at the same descriptor a restarted node takes it
    // back from.
    assert_eq!(vm.manifest().tap_queue_fds, vec![3]);
}

#[test]
fn a_request_refused_during_a_boot_ends_the_process_not_applied() {
    let node = node();
    node.host.arm(
        "PUT /drives/d2",
        Behavior::Fail(400, "Unable to open the drive".into()),
        1,
    );
    let error = node.create(&node.description()).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    let pid = *node.host.processes.lock().keys().next().unwrap();
    let process = node.host.process(pid);
    assert_eq!(
        agentrun_vmm_firecracker::process::VmmProcess::exit(process.as_ref()).status(),
        Some(ExitStatus::KILLED)
    );
    assert_eq!(process.vmm.lines().last().unwrap(), "PUT /drives/d2");
    assert_eq!(
        fs::read_dir(node.dir.path().join("vms")).unwrap().count(),
        0
    );
}

#[test]
fn a_boot_request_past_its_bound_ends_the_process_not_applied() {
    let node = node_timed(
        features(),
        Timeouts {
            control: Duration::from_millis(200),
            ..timeouts()
        },
    );
    node.host.arm(
        "PUT /boot-source",
        Behavior::Hang(Duration::from_millis(600)),
        1,
    );
    let error = node.create(&node.description()).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    assert!(
        format!("{error:?}").contains("no answer within 200 ms"),
        "{error:?}"
    );
}

/// The start of a booted guest reads its kernel from the node's disk: a disk that others keep busy
/// may take longer than a control request has.
#[test]
fn a_guest_s_start_has_a_bound_of_its_own() {
    let node = node_timed(
        features(),
        Timeouts {
            control: Duration::from_millis(200),
            boot: Duration::from_secs(5),
            ..timeouts()
        },
    );
    let slow = || Behavior::Hang(Duration::from_millis(600));
    node.host.arm("PUT /actions", slow(), 1);
    node.create(&node.description()).unwrap();
}

#[test]
fn a_load_the_vmm_refuses_is_not_applied() {
    let node = node();
    let dir = checkpointed(&node, "vmm-refuses");
    node.host.arm(
        "PUT /snapshot/load",
        Behavior::Fail(400, "Snapshot version mismatch".into()),
        1,
    );
    let description = node.description();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    let error = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    assert_eq!(
        fs::read_dir(node.dir.path().join("vms")).unwrap().count(),
        0
    );
}

#[test]
fn a_refused_drive_fails_the_create_not_applied_and_removes_the_run_directory() {
    let node = node();
    let description = node.description();
    // A preflight refusal first: a VM whose template is not qualified starts nothing.
    let mut spec = description.clone().into_spec();
    spec.cpu_template = agentrun_identity::ObjectDigest::from_bytes([1; 32]);
    let error = node.create(&VmDescription::new(spec).unwrap()).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(node.host.calls().is_empty());
    // A spawn that fails is retryable and not applied.
    node.host.fail_launch.store(true, Ordering::Relaxed);
    let error = node.create(&description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    node.host.fail_launch.store(false, Ordering::Relaxed);
    // memory.max that cannot be written ends the process.
    node.host.fail_memory_max.store(true, Ordering::Relaxed);
    let error = node.create(&description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    node.host.fail_memory_max.store(false, Ordering::Relaxed);
    let vms = node.dir.path().join("vms");
    assert_eq!(fs::read_dir(&vms).unwrap().count(), 0);
    assert!(node.host.calls().contains(&HostCall::Retire));
}

#[test]
fn a_create_whose_vmm_survives_its_kill_is_indeterminate() {
    let node = node();
    node.host.fail_memory_max.store(true, Ordering::Relaxed);
    node.host.survive_kill.store(true, Ordering::Relaxed);
    let error = node.create(&node.description()).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
}

// ---- lifecycle

#[test]
fn suspend_and_unsuspend_patch_the_vm() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    node.driver.suspend(op(), &vm).unwrap();
    assert_eq!(vm.phase(), Phase::Suspended);
    node.driver.unsuspend(op(), &vm).unwrap();
    let requests = vmm.requests();
    assert_eq!(requests[0].line(), "PATCH /vm");
    assert_eq!(requests[0].body, serde_json::json!({"state": "Paused"}));
    assert_eq!(requests[1].body, serde_json::json!({"state": "Resumed"}));
    // A guest that runs already is resumed: the VMM is not asked, and the caller goes on to what
    // it still owes the guest.
    let asked = vmm.requests().len();
    node.driver.unsuspend(op(), &vm).unwrap();
    assert_eq!(vmm.requests().len(), asked);
    assert_eq!(vm.phase(), Phase::Running);
    // A suspend of a suspended VM changes nothing.
    node.driver.suspend(op(), &vm).unwrap();
    let error = node.driver.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
}

#[test]
fn a_failed_pause_is_settled_by_the_state_the_vm_reports() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    // Refused, and the VM reports running: still running.
    vmm.on(
        "PATCH /vm",
        Behavior::Fail(400, "vCPUs did not ack".into()),
        1,
    );
    let error = node.driver.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert_eq!(vm.phase(), Phase::Running);
    // No answer within the bound, and the VM reports paused: the pause is done.
    vmm.on("PATCH /vm", Behavior::Hang(Duration::from_millis(600)), 1);
    vmm.set_vm_state("Paused");
    node.driver.suspend(op(), &vm).unwrap();
    assert_eq!(vm.phase(), Phase::Suspended);
    let lines = vmm.lines();
    assert_eq!(lines.last().unwrap(), "GET /");
}

#[test]
fn a_failed_pause_with_an_unreadable_state_is_indeterminate() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.on("PATCH /vm", Behavior::Fail(400, "no".into()), 1);
    vmm.on("GET /", Behavior::Fail(400, "no".into()), 1);
    let error = node.driver.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
}

#[test]
fn a_kill_ends_the_vmm_and_releases_its_run_directory() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let run_dir = vm.run_dir().to_path_buf();
    let watch = node.driver.when_ended(&vm);
    let ended = node.driver.kill(op(), vm).unwrap();
    assert_eq!(ended.status, ExitStatus::KILLED);
    assert!(!ended.already_exited);
    assert_eq!(watch.status(), Some(ExitStatus::KILLED));
    assert!(!run_dir.exists());
}

#[test]
fn a_kill_the_vmm_survives_gives_the_handle_back() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    node.host.survive_kill.store(true, Ordering::Relaxed);
    let back = node.driver.kill(op(), vm).unwrap_err();
    assert_eq!(back.disposition(), Disposition::StillRunning);
    let vm = back.vm.unwrap();
    assert!(vm.run_dir().exists());
    node.host.survive_kill.store(false, Ordering::Relaxed);
    node.driver.end(op(), &vm).unwrap();
    assert_eq!(
        node.driver.wait_ended(&vm, Duration::from_secs(1)),
        Some(ExitStatus::KILLED)
    );
    let ended = node.driver.kill(op(), vm).unwrap();
    assert!(ended.already_exited);
}

// ---- captures

#[test]
fn a_snapshot_pauses_writes_a_diff_cuts_each_disk_and_resumes() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let dir = node.checkpoint_dir("snap1");
    let capture = node
        .driver
        .snapshot(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap();
    let lines = vmm.lines();
    assert_eq!(
        lines,
        [
            "PATCH /vm",
            "PUT /snapshot/create",
            "PATCH /drives/d1",
            "PATCH /vm"
        ],
        "{lines:?}"
    );
    let requests = vmm.requests();
    let create = &requests[1].body;
    assert_eq!(create["snapshot_type"], "Diff");
    assert_eq!(create["sync_snapshot_files"], false);
    assert_eq!(create["mem_file_direct"], true);
    // A diff's hole means the page beneath: every page it names is written.
    assert!(create.get("mem_file_skip_zero").is_none());
    // The VMM writes the outputs through `capture/` of the VM's delta directory, on the
    // checkpoint's filesystem, never through the run directory.
    let staging = fs::canonicalize(&node.writer)
        .unwrap()
        .parent()
        .unwrap()
        .join("capture");
    assert_eq!(
        create["snapshot_path"],
        staging.join(STATE_FILE).to_string_lossy().as_ref()
    );
    assert_eq!(
        create["mem_file_path"],
        staging.join(MEMORY_FILE).to_string_lossy().as_ref()
    );
    // The cut: the writer sealed under the capture's name, the guest on a new writer.
    let child = requests[2].body["path_on_host"].as_str().unwrap();
    assert!(child.ends_with("drive-1.1.cow"), "{child}");
    assert_eq!(
        fs::read_link(vm.run_dir().join("d1")).unwrap(),
        PathBuf::from(child)
    );
    // The sealed delta is named for its hold, the checkpoint directory's name.
    let chain_dir = fs::canonicalize(&node.writer)
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    assert!(
        chain_dir.join("snap1.d1.cow").exists(),
        "no snap1.d1.cow in {:?}",
        fs::read_dir(&chain_dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect::<Vec<_>>()
    );
    // The new writer is the VMM account's before the VMM opens it.
    assert!(
        node.host
            .given
            .lock()
            .iter()
            .any(|path| path.ends_with("drive-1.1.cow")),
        "the new writer was not given: {:?}",
        node.host.given.lock()
    );
    assert_eq!(vm.phase(), Phase::Running);
    assert_eq!(capture.disks.len(), 1);
    assert_eq!(capture.disks[0].fate, DiskFate::Cut);
    // The checkpoint's files.
    assert!(dir.join(STATE_FILE).exists() && dir.join(MEMORY_FILE).exists());
    let manifest = CheckpointManifest::read(&dir).unwrap().unwrap();
    assert_eq!(manifest.memory_form, ManifestForm::Diff);
    assert_eq!(manifest.memory_size, 2 << 30);
    assert_eq!(manifest.state_size, "fake vm state".len() as u64);
    assert_eq!(manifest.template, "t0a1b2c3/base:1");
    assert_eq!(fs::metadata(dir.join(MEMORY_FILE)).unwrap().len(), 2 << 30);
    // The links went once the request answered; the checkpoint holds each file alone.
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);
    assert_eq!(fs::metadata(dir.join(STATE_FILE)).unwrap().nlink(), 1);
    assert_eq!(fs::metadata(dir.join(MEMORY_FILE)).unwrap().nlink(), 1);
    assert!(
        !fs::read_dir(vm.run_dir())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("capture"))
    );
    let described = node.driver.describe_snapshot(&dir).unwrap().unwrap();
    assert_eq!(described.memory_bytes, 2 << 30);
    node.driver.validate_snapshot(&dir).unwrap();
}

#[test]
fn a_capture_into_a_checkpoint_on_another_filesystem_is_refused_before_the_pause() {
    let node = node();
    let chain = fs::canonicalize(&node.writer)
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let device = |path: &Path| fs::metadata(path).map(|meta| meta.dev()).ok();
    // A directory on another filesystem than the VM's delta directory, where the host has one
    // (the build's temporary directory, or `/dev/shm`); none on a host of one filesystem.
    let Some(apart) = [
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
        PathBuf::from("/dev/shm"),
    ]
    .into_iter()
    .find(|dir| device(dir).is_some() && device(dir) != device(&chain)) else {
        return;
    };
    let apart = tempfile::tempdir_in(apart).unwrap();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let error = node
        .driver
        .snapshot(op(), &vm, capture(apart.path(), MemoryForm::Diff))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(
        error.to_string().contains("not on the filesystem"),
        "{error}"
    );
    // Nothing stopped and nothing was written.
    assert!(vmm.lines().is_empty(), "{:?}", vmm.lines());
    assert_eq!(fs::read_dir(apart.path()).unwrap().count(), 0);
    assert_eq!(fs::read_dir(chain.join("capture")).unwrap().count(), 0);
    assert_eq!(vm.phase(), Phase::Running);
}

#[test]
fn a_snapshot_that_fails_after_the_pause_resumes_still_running() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    vmm.on(
        "PUT /snapshot/create",
        Behavior::Fail(400, "no space".into()),
        1,
    );
    let dir = node.checkpoint_dir("snap-fail");
    let error = node
        .driver
        .snapshot(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert_eq!(
        vmm.lines(),
        ["PATCH /vm", "PUT /snapshot/create", "PATCH /vm"]
    );
    assert_eq!(vmm.vm_state(), "Running");
    assert!(!dir.join(STATE_FILE).exists());
    // The resume fails too: indeterminate.
    vmm.on(
        "PUT /snapshot/create",
        Behavior::Fail(400, "no space".into()),
        1,
    );
    vmm.on_after("PATCH /vm", 1, Behavior::Fail(400, "stuck".into()), 1);
    let dir = node.checkpoint_dir("snap-fail-2");
    let error = node
        .driver
        .snapshot(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate, "{error:?}");
}

#[test]
fn a_full_image_is_refused_after_the_first_capture() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let first = node.checkpoint_dir("img1");
    let capture_one = node
        .driver
        .snapshot(op(), &vm, capture(&first, MemoryForm::Image))
        .unwrap();
    assert_eq!(capture_one.memory, MemoryForm::Image);
    // An image is a new file of holes: the VMM leaves each page that reads as zero one.
    let requests = vmm.requests();
    let create = requests
        .iter()
        .find(|request| request.method == "PUT" && request.path == "/snapshot/create")
        .unwrap();
    assert_eq!(create.body["mem_file_skip_zero"], true);
    let manifest = CheckpointManifest::read(&first).unwrap().unwrap();
    assert_eq!(manifest.memory_form, ManifestForm::Image);
    let second = node.checkpoint_dir("img2");
    let error = node
        .driver
        .snapshot(op(), &vm, capture(&second, MemoryForm::Image))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    let error = node
        .driver
        .snapshot(op(), &vm, capture(&second, MemoryForm::Layered))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
}

#[test]
fn a_booted_guest_that_runs_on_after_its_image_writes_its_next_capture_into_a_layer() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let first = node.checkpoint_dir("img1");
    node.driver
        .snapshot(op(), &vm, capture(&first, MemoryForm::Image))
        .unwrap();
    // The node stands the writer of the next layer on the image, in the VM's chain directory.
    let chain = node.writer.parent().unwrap().to_path_buf();
    let image = first.join("memory.diff");
    fs::hard_link(&image, chain.join("memory.base")).unwrap();
    let size = fs::metadata(&image).unwrap().len();
    agentrun_chains::Writer::create(
        &chain,
        "memory.cow",
        agentrun_cow::delta::ParentKind::RawFile,
        "memory.base",
        size,
        WriterOptions {
            allocate_ahead: 0,
            ..WriterOptions::default()
        },
    )
    .unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let second = node.checkpoint_dir("layer2");
    let captured = node
        .driver
        .snapshot(op(), &vm, capture(&second, MemoryForm::Layered))
        .unwrap();
    assert_eq!(captured.memory, MemoryForm::Layered);
    let requests = vmm.requests();
    let create = &requests[1].body;
    // The driver names the writer by its canonical path (`/tmp` is a link on macOS).
    assert_eq!(
        create["mem_file_path"].as_str().unwrap(),
        fs::canonicalize(&chain)
            .unwrap()
            .join("memory.cow")
            .to_str()
            .unwrap()
    );
    assert_eq!(
        create["mem_file_offset"].as_u64().unwrap(),
        agentrun_cow::delta::payload_offset(size)
    );
    // A layer's hole means the page beneath: every page it names is written.
    assert!(create.get("mem_file_skip_zero").is_none());
    let manifest = CheckpointManifest::read(&second).unwrap().unwrap();
    assert_eq!(manifest.memory_form, ManifestForm::Layered);
    // The guest runs on: its next capture is a layer again, into the writer the node stands.
    let third = node.checkpoint_dir("layer3");
    node.driver
        .snapshot(op(), &vm, capture(&third, MemoryForm::Layered))
        .unwrap();
}

#[test]
fn a_checkpoint_seals_each_disk_in_place_and_its_caller_ends_the_vmm() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    let run_dir = vm.run_dir().to_path_buf();
    vmm.clear();
    let dir = node.checkpoint_dir("ckpt");
    let done = node
        .driver
        .checkpoint(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap();
    assert_eq!(
        vmm.lines(),
        ["PATCH /vm", "PUT /snapshot/create", "PATCH /drives/d1"]
    );
    assert_eq!(vmm.requests()[2].body["path_on_host"], "d1");
    assert_eq!(done.disks[0].fate, DiskFate::SealedInPlace);
    assert_eq!(vm.phase(), Phase::Held);
    assert!(
        node.driver.wait_ended(&vm, Duration::ZERO).is_none(),
        "the VMM is its caller's to end"
    );
    let ended = node.driver.kill(op(), vm).unwrap();
    assert_eq!(ended.status, ExitStatus::KILLED);
    for _ in 0..200 {
        if !run_dir.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!run_dir.exists());
    let manifest = CheckpointManifest::read(&dir).unwrap().unwrap();
    match manifest.writable_rootfs.unwrap() {
        agentrun_vmm_firecracker::manifest::WritableRootfs::File { path, .. } => {
            assert_eq!(PathBuf::from(path), node.writer);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_checkpoint_whose_vmm_dies_in_its_seal_is_sealed_by_the_node_and_stands() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    let process = node.host.process(vm.pid());
    vmm.clear();
    vmm.on(
        "PATCH /drives/d1",
        Behavior::Fail(500, "the drive update failed".into()),
        1,
    );
    // The VMM dies as its seal fails, its writer left unsealed.
    let killer = {
        let vmm = Arc::clone(&vmm);
        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(10);
            while !vmm.lines().iter().any(|line| line == "PATCH /drives/d1") {
                assert!(Instant::now() < until, "the seal was never asked");
                std::thread::sleep(Duration::from_millis(1));
            }
            agentrun_vmm_firecracker::process::VmmProcess::kill(process.as_ref()).unwrap();
        })
    };
    let dir = node.checkpoint_dir("ckpt");
    let done = node
        .driver
        .checkpoint(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap();
    killer.join().unwrap();
    assert_eq!(done.disks[0].fate, DiskFate::SealedInPlace);
    assert!(
        agentrun_chains::writer::is_sealed(&node.writer).unwrap(),
        "the node sealed the writer"
    );
    assert_eq!(fs::metadata(&node.writer).unwrap().mode() & 0o777, 0o440);
    assert!(CheckpointManifest::read(&dir).unwrap().is_some());
    assert!(node.driver.kill(op(), vm).unwrap().already_exited);
}

/// The guest of `vm` runs, on a writer that takes its writes, after its VMM was asked `lines`
/// last.
fn assert_runs_on(node: &Node, vm: &FirecrackerVm, vmm: &support::FakeVmm, lines: &[&str]) {
    assert_eq!(vm.phase(), Phase::Running);
    assert_eq!(vmm.vm_state(), "Running");
    let all = vmm.lines();
    assert_eq!(all[all.len() - lines.len()..], *lines, "{all:?}");
    let chain = node.writer.parent().unwrap();
    let writer = chain.join(agentrun_chains::names::newest_writer_name(chain, 1));
    assert!(
        !agentrun_chains::writer::is_sealed(&writer).unwrap(),
        "the guest runs on the sealed {}",
        writer.display()
    );
}

#[test]
fn a_checkpoint_whose_seal_fails_gives_the_guest_its_pages_back() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    vmm.on(
        "PATCH /drives/d1",
        Behavior::Fail(500, "the drive update failed".into()),
        1,
    );
    let dir = node.checkpoint_dir("unsealed");
    let error = node
        .driver
        .checkpoint(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error}");
    assert_runs_on(&node, &vm, &vmm, &["PUT /dirty-pages/restore", "PATCH /vm"]);
    assert!(!dir.join(MEMORY_FILE).exists());
    // Nothing of it is in the way of the next one.
    let dir = node.checkpoint_dir("next");
    node.driver
        .checkpoint(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap();
}

#[test]
fn a_checkpoint_with_no_manifest_moves_each_drive_off_its_seal() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    // A directory in the place of the manifest: its write fails after the disks were sealed.
    let dir = node.checkpoint_dir("unwritten");
    fs::create_dir(dir.join(agentrun_vmm_firecracker::manifest::MANIFEST_FILE)).unwrap();
    let error = node
        .driver
        .checkpoint(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error}");
    assert_runs_on(
        &node,
        &vm,
        &vmm,
        &["PUT /dirty-pages/restore", "PATCH /drives/d1", "PATCH /vm"],
    );
}

#[test]
fn a_guest_whose_drive_stays_on_its_seal_is_not_run_again() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    let dir = node.checkpoint_dir("unmoved");
    fs::create_dir(dir.join(agentrun_vmm_firecracker::manifest::MANIFEST_FILE)).unwrap();
    // The seal is made, and the move after the manifest's failure is refused.
    vmm.on_after(
        "PATCH /drives/d1",
        1,
        Behavior::Fail(500, "the drive update failed".into()),
        1,
    );
    let error = node
        .driver
        .checkpoint(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate, "{error}");
    assert_eq!(vmm.vm_state(), "Paused");
    assert!(dir.join(MEMORY_FILE).exists(), "the guest's pages are kept");
}

#[test]
fn a_stop_for_the_disks_alone_seals_them_and_the_guest_can_run_again() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let dir = node.checkpoint_dir("disks");
    node.driver.checkpoint_disks(op(), &vm, &dir).unwrap();
    assert_eq!(vmm.lines(), ["PATCH /vm", "PATCH /drives/d1"]);
    assert_eq!(vm.phase(), Phase::Held);
    assert!(agentrun_chains::writer::is_sealed(&node.writer).unwrap());
    let taken = Capture {
        form: CaptureForm::Ends,
        dir: dir.clone(),
        files: Vec::new(),
        memory: MemoryForm::Image,
        memory_bytes: 0,
        disks: Vec::new(),
        description: node.description(),
        given_back: Vec::new(),
        drops_scratch: true,
    };
    vmm.clear();
    node.driver.resume_held(op(), &vm, &taken).unwrap();
    // No page left the VMM's record: none goes back.
    assert_eq!(vmm.lines(), ["PATCH /drives/d1", "PATCH /vm"]);
    assert_runs_on(&node, &vm, &vmm, &[]);
}

#[test]
fn a_held_checkpoint_stays_paused_and_runs_again() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let dir = node.checkpoint_dir("held");
    let held = node
        .driver
        .checkpoint_held(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap();
    assert_eq!(vm.phase(), Phase::Held);
    assert_eq!(vmm.vm_state(), "Paused");
    assert_eq!(
        vmm.lines(),
        ["PATCH /vm", "PUT /snapshot/create", "PATCH /drives/d1"]
    );
    vmm.clear();
    // A suspend of a held VM changes nothing.
    assert_eq!(
        node.driver.suspend(op(), &vm).unwrap_err().disposition(),
        Disposition::NotApplied
    );
    node.driver.resume_held(op(), &vm, &held).unwrap();
    assert_eq!(
        vmm.lines(),
        ["PUT /dirty-pages/restore", "PATCH /drives/d1", "PATCH /vm"]
    );
    // The capture's own page was given back.
    let given = vmm.restored_sets();
    // Page 1 is the page the capture wrote; a filesystem reports data at its own granularity.
    let pages: Vec<u64> = given[0]
        .slots
        .iter()
        .flat_map(|s| s.written_pages().collect::<Vec<_>>())
        .collect();
    assert!(
        pages.contains(&1) && pages.iter().all(|page| *page < 64),
        "{pages:?}"
    );
    // The guest runs on a new writer over the sealed one.
    let child = vmm.requests()[1].body["path_on_host"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(child.ends_with("drive-1.1.cow"), "{child}");
    assert_eq!(vm.phase(), Phase::Running);
    assert!(!dir.join(STATE_FILE).exists());
}

/// A node whose VMMs write their captures through the page cache.
fn node_buffered() -> Node {
    node_configured(features(), |settings, _| {
        settings.capture_writes = CaptureWrites::Buffered;
    })
}

/// The limit of the VMM's memory that the node wrote at its start, and forgets what it was asked.
fn limit_of_the_start(node: &Node) -> u64 {
    let calls = std::mem::take(&mut *node.host.calls.lock());
    let mut limits = calls.iter().filter_map(|call| match call {
        HostCall::MemoryMax(bytes) => Some(*bytes),
        _ => None,
    });
    limits.next_back().unwrap()
}

/// The kernel ends a VMM whose limit comes down over pages it cannot take back, and a page that a
/// capture left dirty is one.
#[test]
fn a_capture_through_the_page_cache_is_on_the_disk_before_its_limit_comes_down() {
    let node = node_buffered();
    let vm = node.create(&node.description()).unwrap();
    let limit = limit_of_the_start(&node);
    let raised = limit + node.description().memory_bytes();
    let dir = node.checkpoint_dir("buffered");
    let taken = |dir: &Path| {
        node.driver
            .snapshot(op(), &vm, capture(dir, MemoryForm::Diff))
            .unwrap();
        fs::metadata(dir.join(MEMORY_FILE)).unwrap().ino()
    };
    let inode = taken(&dir);
    let written = |inode| HostCall::WriteBack {
        inode,
        running: true,
    };
    let limits = |bytes| HostCall::MemoryMax(bytes);
    assert_eq!(
        node.host.calls(),
        [limits(raised), written(inode), limits(limit)]
    );
    // A disk that refuses the write leaves the limit up: the next capture takes both files down.
    node.host.calls.lock().clear();
    node.host.fail_write_back.store(true, Ordering::Relaxed);
    let refused = taken(&node.checkpoint_dir("refused"));
    assert_eq!(node.host.calls(), [limits(raised), written(refused)]);
    node.host.calls.lock().clear();
    node.host.fail_write_back.store(false, Ordering::Relaxed);
    let next = taken(&node.checkpoint_dir("next"));
    assert_eq!(
        node.host.calls(),
        [
            limits(raised),
            written(refused),
            written(next),
            limits(limit)
        ]
    );
}

#[test]
fn a_guest_held_by_a_buffered_capture_waits_for_no_disk_until_it_runs_again() {
    let node = node_buffered();
    let vm = node.create(&node.description()).unwrap();
    let limit = limit_of_the_start(&node);
    let raised = limit + node.description().memory_bytes();
    let staged = node.checkpoint_dir(".placed.tmp");
    let mut held = node
        .driver
        .checkpoint_held(op(), &vm, capture(&staged, MemoryForm::Diff))
        .unwrap();
    assert_eq!(node.host.calls(), [HostCall::MemoryMax(raised)]);
    let inode = fs::metadata(staged.join(MEMORY_FILE)).unwrap().ino();
    // The node places a held capture under its final name before the guest runs again.
    let placed = staged.with_file_name("placed");
    fs::rename(&staged, &placed).unwrap();
    held.dir = placed;
    node.driver.resume_held(op(), &vm, &held).unwrap();
    let calls = node.host.calls();
    let given_back = [
        HostCall::WriteBack {
            inode,
            running: true,
        },
        HostCall::MemoryMax(limit),
    ];
    assert_eq!(calls.last_chunk(), Some(&given_back), "{calls:?}");
}

/// A booted guest's first capture is an image of every page it wrote, and the guest run again
/// after it has them all as written pages once more: its next capture is an image again, not a
/// refusal that leaves the sandbox unable to be captured for the rest of its run.
#[test]
fn a_booted_guest_run_again_after_a_held_image_is_captured_as_an_image_again() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    let memory_state = || {
        let bytes = fs::read(vm.run_dir().join("owner.json")).unwrap();
        OwnerManifest::decode(&bytes).unwrap().memory
    };
    let booted = memory_state();
    for name in ["first", "second", "third"] {
        let dir = node.checkpoint_dir(name);
        let held = node
            .driver
            .checkpoint_held(op(), &vm, capture(&dir, MemoryForm::Image))
            .unwrap();
        assert_eq!(held.memory, MemoryForm::Image, "{name}");
        assert_ne!(memory_state(), booted, "{name}: it stands on the image");
        node.driver.resume_held(op(), &vm, &held).unwrap();
        assert_eq!(vm.phase(), Phase::Running, "{name}");
        // The image is gone, and the record names no file that is.
        assert!(!dir.join(MEMORY_FILE).exists(), "{name}");
        assert_eq!(memory_state(), booted, "{name}");
    }
    assert_eq!(vmm.restored_sets().len(), 3);
    // A guest whose first capture stood stands on its image: a full dump is refused as before.
    node.driver
        .snapshot(
            op(),
            &vm,
            capture(&node.checkpoint_dir("stands"), MemoryForm::Image),
        )
        .unwrap();
    let error = node
        .driver
        .checkpoint_held(
            op(),
            &vm,
            capture(&node.checkpoint_dir("refused"), MemoryForm::Image),
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
}

#[test]
fn a_held_vm_that_cannot_take_its_pages_back_does_not_run() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    let dir = node.checkpoint_dir("held-fail");
    let held = node
        .driver
        .checkpoint_held(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap();
    vmm.on(
        "PUT /dirty-pages/restore",
        Behavior::Fail(400, "unknown slot".into()),
        1,
    );
    let error = node.driver.resume_held(op(), &vm, &held).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(vm.phase(), Phase::Held);
    assert_eq!(vmm.vm_state(), "Paused");
}

// ---- restore

/// A booted guest's first capture as an image, the memory a restore maps as it is.
fn checkpointed(node: &Node, name: &str) -> PathBuf {
    checkpointed_as(node, name, MemoryForm::Image)
}

fn checkpointed_as(node: &Node, name: &str, memory: MemoryForm) -> PathBuf {
    let vm = node.create(&node.description()).unwrap();
    let run_dir = vm.run_dir().to_path_buf();
    let dir = node.checkpoint_dir(name);
    let done = node
        .driver
        .checkpoint(op(), &vm, capture(&dir, memory))
        .unwrap();
    assert_eq!(done.form, CaptureForm::Ends);
    node.driver.kill(op(), vm).unwrap();
    // The exit's watcher releases the run directory after the exit: a test that counts the run
    // directories a restore leaves starts from none.
    for _ in 0..200 {
        if !run_dir.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!run_dir.exists());
    dir
}

#[test]
fn a_restore_that_maps_its_checkpoint_s_own_diff_is_refused_before_a_vmm_is_taken() {
    let node = node();
    let dir = checkpointed_as(&node, "own-diff", MemoryForm::Diff);
    let manifest = CheckpointManifest::read(&dir).unwrap().unwrap();
    assert_eq!(manifest.memory_form, ManifestForm::Diff);
    let description = node.description();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    let launches = || {
        node.host
            .calls()
            .iter()
            .filter(|c| matches!(c, HostCall::Launch { .. }))
            .count()
    };
    let before = launches();
    // Its own file answers zeros for every page it does not hold: as an image or as a base.
    for source in [
        MemorySource::LocalImage {
            path: &memory,
            lineage: &[],
        },
        MemorySource::Layers {
            base: &memory,
            layers: &[],
            runs: None,
        },
    ] {
        let error = node
            .driver
            .restore(
                op(),
                RestoreRequest {
                    start: start(&description, &claim),
                    checkpoint: &dir,
                    memory: source,
                    mode: RestoreMode::Mmap,
                },
            )
            .unwrap_err();
        assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    }
    assert_eq!(launches(), before);
    assert_eq!(
        fs::read_dir(node.dir.path().join("vms")).unwrap().count(),
        0
    );
}

#[test]
fn a_diff_whose_chain_was_laid_out_whole_into_its_file_is_an_image_from_then_on() {
    let node = node();
    let dir = checkpointed_as(&node, "laid-whole", MemoryForm::Diff);
    assert!(node.driver.memory_diff_layout(&dir).unwrap().is_some());
    node.driver.memory_laid_whole(op(), &dir).unwrap();
    let manifest = CheckpointManifest::read(&dir).unwrap().unwrap();
    assert_eq!(manifest.memory_form, ManifestForm::Image);
    assert!(node.driver.memory_diff_layout(&dir).unwrap().is_none());
    // An image, or a checkpoint of no Firecracker, is no diff to lay out.
    for dir in [dir, node.checkpoint_dir("none")] {
        let error = node.driver.memory_laid_whole(op(), &dir).unwrap_err();
        assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    }
}

#[test]
fn a_restore_links_its_files_loads_and_runs_after_reconnect() {
    let node = node();
    let dir = checkpointed(&node, "for-restore");
    // A sealed delta the chain directory links under the writer.
    let sealed = node.writer.parent().unwrap().join("for-restore.d1.cow");
    fs::write(&sealed, b"sealed").unwrap();
    // The restored VM runs on a new writer over the sealed one.
    let description = node.description();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let vmm = node.vmm(&vm);
    assert_eq!(vmm.lines(), ["PUT /snapshot/load"]);
    // The sealed deltas under the new writer are readable by the new VMM; the writer is its.
    let shared = node.host.shared.lock().clone();
    assert!(
        shared
            .iter()
            .any(|path| fs::canonicalize(path).ok() == fs::canonicalize(&sealed).ok()),
        "the sealed delta was not shared: {shared:?}"
    );
    assert!(
        !shared
            .iter()
            .any(|path| fs::canonicalize(path).ok() == fs::canonicalize(&node.writer).ok()),
        "the writer was shared: {shared:?}"
    );
    // The checkpoint's files are linked into the VM's delta directory, on their filesystem.
    let load = &vmm.requests()[0].body;
    let delta = fs::canonicalize(&node.writer)
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    assert_eq!(
        load["snapshot_path"],
        delta.join("restore.vmstate").to_string_lossy().as_ref()
    );
    assert_eq!(
        load["mem_backend"],
        serde_json::json!({
            "backend_type": "File",
            "backend_path": delta.join("restore.memory").to_string_lossy(),
        })
    );
    assert_eq!(load["resume_vm"], false);
    assert_eq!(load["huge_pages"], "None");
    assert_eq!(load["track_dirty_pages"], true);
    assert_eq!(load["vsock_override"]["uds_path"], "vmm/vsock.sock");
    assert!(load["mem_runs"].is_array(), "{load}");
    assert_eq!(vm.phase(), Phase::Restored);
    assert!(!delta.join("restore.vmstate").exists());
    assert!(!delta.join("restore.memory").exists());
    // Nothing was linked into the run directory.
    assert!(!vm.run_dir().join("restore.vmstate").exists());
    assert!(!vm.run_dir().join("restore.memory").exists());
    assert_eq!(node.driver.unanswered_restores(), 1);
    node.driver.reconnect_io(op(), &vm).unwrap();
    node.driver.resume_restored(op(), &vm).unwrap();
    assert_eq!(vmm.lines(), ["PUT /snapshot/load", "PATCH /vm"]);
    assert_eq!(vm.phase(), Phase::Running);
    node.driver.guest_answered(&vm);
    assert_eq!(node.driver.unanswered_restores(), 0);
}

#[test]
fn a_claim_s_share_waits_for_the_guest_s_answer_and_a_best_effort_one_for_nothing() {
    let node = node();
    let shares = || -> Vec<HostCall> {
        let calls = node.host.calls();
        (calls.into_iter())
            .filter(|call| matches!(call, HostCall::Share(_)))
            .collect()
    };
    let vm = node.create(&node.description()).unwrap();
    assert!(!node.host.leaves().run_pass(), "its guest starts yet");
    node.driver.guest_answered(&vm);
    assert!(node.host.leaves().run_pass());
    assert_eq!(shares(), [HostCall::Share(CpuShare::Weight(200))]);
    // The next guest takes the first one's disk.
    node.driver.kill(op(), vm).unwrap();

    let mut spec = node.description().into_spec();
    spec.priority = agentrun_domain::SandboxClass::BestEffort;
    let vm = node.create(&VmDescription::new(spec).unwrap()).unwrap();
    assert!(node.host.leaves().run_pass());
    assert_eq!(shares().last(), Some(&HostCall::Share(CpuShare::Idle)));
    node.driver.guest_answered(&vm);
    while node.host.leaves().run_pass() {}
    assert_eq!(shares().len(), 2, "it is written once");
}

#[test]
fn a_restore_of_a_burst_is_told_to_read_normally_once_it_is_over_and_only_while_it_lives() {
    let node = node_configured(
        NodeFeatures {
            read_advice: true,
            ..features()
        },
        |settings, _| settings.burst_restores_at = 1,
    );
    let dir = checkpointed(&node, "advised");
    let description = node.description();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    let restored = || {
        let request = RestoreRequest {
            start: start(&description, &claim),
            checkpoint: &dir,
            memory: MemorySource::LocalImage {
                path: &memory,
                lineage: &[],
            },
            mode: RestoreMode::Mmap,
        };
        let vm = node.driver.restore(op(), request).unwrap();
        node.driver.reconnect_io(op(), &vm).unwrap();
        node.driver.resume_restored(op(), &vm).unwrap();
        vm
    };
    let advice = |vm: &FirecrackerVm| -> Vec<serde_json::Value> {
        let requests = node.vmm(vm).requests();
        (requests.into_iter())
            .filter(|request| request.line() == "PUT /memory-read-advice")
            .map(|request| request.body["advice"].clone())
            .collect()
    };
    let (first, second) = (restored(), restored());
    assert_eq!(advice(&first), ["random"]);
    node.driver.guest_answered(&first);
    let normal = node.driver.read_advice();
    assert_eq!(normal.waiting(), 1);
    let due = Instant::now() + agentrun_vmm_driver::advice::NORMAL_AFTER;
    // The other's guest has not answered: the burst runs on, and nobody is told.
    normal.pass(due);
    assert_eq!(advice(&first), ["random"]);
    node.driver.guest_answered(&second);
    normal.pass(due);
    assert_eq!(advice(&first), ["random", "normal"]);
    // One that ends waits no longer.
    assert_eq!(normal.waiting(), 1);
    node.driver.kill(op(), second).unwrap();
    assert_eq!(normal.waiting(), 0);
}

#[test]
fn a_node_whose_vms_load_untracked_takes_no_written_pages_from_pagemap() {
    let node = node();
    let dir = checkpointed(&node, "untracked");
    // A node whose start proved pagemap, in a snapshot mode that tracks no booted VM.
    let mut settings = config(
        node.dir.path(),
        &node.host,
        &node.key,
        &node.rt,
        NodeFeatures {
            pagemap: true,
            ..features()
        },
    );
    settings.track_dirty_pages = false;
    let driver = FirecrackerDriver::new(settings, node.host.clone()).unwrap();
    let description = node.description();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    let vm = driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let vmm = node.vmm(&vm);
    assert_eq!(vmm.lines(), ["PUT /snapshot/load"]);
    assert_eq!(vmm.requests()[0].body["track_dirty_pages"], false);
    assert_eq!(
        vm.manifest().written_pages,
        Some(agentrun_vmm_ir::WrittenPages::DirtyLog)
    );
}

#[test]
fn a_restore_writes_the_limiters_before_the_vcpus_run() {
    let node = node();
    let dir = checkpointed(&node, "limits");
    let mut spec = node.description().into_spec();
    spec.limits = SandboxLimits::new(Some(TokenRate::new(Some(1 << 20), None, 2).unwrap()), None);
    let description = VmDescription::new(spec).unwrap();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    node.driver.reconnect_io(op(), &vm).unwrap();
    let vmm = node.vmm(&vm);
    let patch = vmm
        .requests()
        .into_iter()
        .find(|r| r.line() == "PATCH /drives/d1")
        .unwrap();
    assert_eq!(
        patch.body["rate_limiter"]["bandwidth"],
        serde_json::json!({"size": 2 << 20, "refill_time": 2000})
    );
}

#[test]
fn a_restores_calls_from_its_load_through_its_resume_share_one_connection() {
    let node = node();
    let dir = checkpointed(&node, "one-connection");
    // Limits the checkpoint does not have, so a limiter is written between the load and the
    // resume.
    let mut spec = node.description().into_spec();
    spec.limits = SandboxLimits::new(Some(TokenRate::new(Some(1 << 20), None, 2).unwrap()), None);
    let description = VmDescription::new(spec).unwrap();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    node.driver.reconnect_io(op(), &vm).unwrap();
    node.driver.resume_restored(op(), &vm).unwrap();
    let requests = node.vmm(&vm).requests();
    let lines: Vec<String> = requests.iter().map(|r| r.line()).collect();
    assert_eq!(
        lines,
        ["PUT /snapshot/load", "PATCH /drives/d1", "PATCH /vm"]
    );
    let connections: Vec<u64> = requests.iter().map(|r| r.connection).collect();
    assert!(
        connections.iter().all(|c| *c == connections[0]),
        "one accepted connection carried them all: {connections:?}"
    );
    // Once the guest runs, a call takes a connection of its own.
    node.driver.suspend(op(), &vm).unwrap();
    let pause = node.vmm(&vm).requests().last().unwrap().connection;
    assert_ne!(pause, connections[0]);
}

#[test]
fn a_call_after_a_refused_one_goes_over_the_restores_kept_connection() {
    let node = node();
    let dir = checkpointed(&node, "refused-limiter");
    let mut spec = node.description().into_spec();
    spec.limits = SandboxLimits::new(Some(TokenRate::new(Some(1 << 20), None, 2).unwrap()), None);
    let description = VmDescription::new(spec).unwrap();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let vmm = node.vmm(&vm);
    vmm.on("PATCH /drives/d1", Behavior::Fail(400, "not now".into()), 1);
    let refused = node.driver.reconnect_io(op(), &vm).unwrap_err();
    assert_eq!(refused.disposition(), Disposition::NotApplied);
    // The refusal was a whole answer: the connection carries the next calls.
    node.driver.reconnect_io(op(), &vm).unwrap();
    node.driver.resume_restored(op(), &vm).unwrap();
    let requests = vmm.requests();
    let lines: Vec<String> = requests.iter().map(|r| r.line()).collect();
    assert_eq!(
        lines,
        [
            "PUT /snapshot/load",
            "PATCH /drives/d1",
            "PATCH /drives/d1",
            "PATCH /vm"
        ]
    );
    assert!(
        requests
            .iter()
            .all(|r| r.connection == requests[0].connection),
        "{:?}",
        requests.iter().map(|r| r.connection).collect::<Vec<_>>()
    );
}

#[test]
fn a_failed_load_ends_the_process_not_applied() {
    let node = node();
    let dir = checkpointed(&node, "bad-load");
    // The fake refuses the next load of whatever process comes next: arm it on launch.
    fs::remove_file(dir.join(STATE_FILE)).unwrap();
    fs::write(dir.join(STATE_FILE), b"").unwrap();
    let description = node.description();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    // A checkpoint this node does not read is refused before anything starts.
    let mut manifest = CheckpointManifest::read(&dir).unwrap().unwrap();
    manifest.format_key = agentrun_vmm_ir::RestoreFormatKey::firecracker(
        IoEngine::Sync,
        KvmAbiClass::Linux {
            major: 6,
            minor: 8,
            pvm: false,
        },
        15,
        0,
    )
    .unwrap();
    manifest.write(&dir).unwrap();
    let launches = node
        .host
        .calls()
        .iter()
        .filter(|c| matches!(c, HostCall::Launch { .. }))
        .count();
    let error = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(
        node.host
            .calls()
            .iter()
            .filter(|c| matches!(c, HostCall::Launch { .. }))
            .count(),
        launches
    );
    // A mode Firecracker refuses at start.
    let error = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Copy,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
}

#[test]
fn a_load_the_vmm_refuses_ends_the_process_and_its_run_directory() {
    let node = node();
    let dir = checkpointed(&node, "refused-load");
    let description = node.description();
    let claim = node.claim();
    // A layered restore whose run table names more layers than are lent is refused first.
    let base = dir.join(MEMORY_FILE);
    let runs = dir.join("x.runs");
    fs::write(
        &runs,
        agentrun_cow::RunTable {
            layers: 2,
            file_size: 2 << 30,
            runs: Vec::new(),
        }
        .encode()
        .unwrap(),
    )
    .unwrap();
    let layers = vec![dir.join(STATE_FILE)];
    let error = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::Layers {
                    base: &base,
                    layers: &layers,
                    runs: Some(&runs),
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    // A table that matches: the table and the layer ride as two descriptors.
    fs::write(
        &runs,
        agentrun_cow::RunTable {
            layers: 1,
            file_size: 2 << 30,
            runs: Vec::new(),
        }
        .encode()
        .unwrap(),
    )
    .unwrap();
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::Layers {
                    base: &base,
                    layers: &layers,
                    runs: Some(&runs),
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let vmm = node.vmm(&vm);
    let requests = vmm.requests();
    assert_eq!(requests[0].line(), "PUT /memory-layers");
    assert_eq!(requests[0].body, serde_json::json!({"layers": 1}));
    assert_eq!(requests[0].fds, 2);
    assert_eq!(
        requests[1].body["mem_backend"]["backend_path"],
        base.to_str().unwrap()
    );
    assert_eq!(vm.manifest().track_dirty_pages, Some(true));
}

// ---- rounds

#[test]
fn rounds_are_harvested_journaled_and_given_back() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    assert!(node.driver.takes_rounds(&vm));
    let vmm = node.vmm(&vm);
    vmm.clear();
    let round_dir = node.checkpoint_dir("round1");
    let round = node
        .driver
        .take_round(
            op(),
            &vm,
            RoundRequest {
                dir: &round_dir,
                deadline: Instant::now() + Duration::from_secs(5),
            },
        )
        .unwrap();
    assert_eq!(round.number, 1);
    assert_eq!(vmm.lines(), ["PUT /dirty-pages/harvest"]);
    assert_eq!(
        vmm.requests()[0].body,
        serde_json::json!({"bitmap_path": "round-set/set"})
    );
    assert_eq!(vm.rounds().journal.len(), 1);
    assert!(round_dir.join("round.set").exists());
    assert!(!vm.run_dir().join("round-set").exists());
    node.driver.give_back_rounds(op(), &vm).unwrap();
    assert_eq!(vmm.lines().last().unwrap(), "PUT /dirty-pages/restore");
    let given: Vec<u64> = vmm.restored_sets()[0].slots[0].written_pages().collect();
    assert_eq!(given, vec![1, 2]);
    assert!(vm.rounds().journal.is_empty());
}

#[test]
fn a_held_capture_after_rounds_is_a_diff_over_them_whatever_form_was_asked() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    for (number, name) in [(1, "round-a"), (2, "round-b")] {
        let round = node
            .driver
            .take_round(
                op(),
                &vm,
                RoundRequest {
                    dir: &node.checkpoint_dir(name),
                    deadline: Instant::now() + Duration::from_secs(5),
                },
            )
            .unwrap();
        assert_eq!(round.number, number);
    }
    vmm.clear();
    // A booted guest's first capture is asked as an image; after rounds it holds only the pages
    // written since the last one, so it is a diff whatever the node asked.
    let dir = node.checkpoint_dir("stop");
    let held = node
        .driver
        .checkpoint_held(op(), &vm, capture(&dir, MemoryForm::Image))
        .unwrap();
    assert_eq!(held.memory, MemoryForm::Diff);
    assert_eq!(
        vmm.lines(),
        [
            "PATCH /vm",
            "PUT /dirty-pages/harvest",
            "PUT /snapshot/create",
            "PATCH /drives/d1"
        ]
    );
    let manifest = CheckpointManifest::read(&dir).unwrap().unwrap();
    assert_eq!(manifest.memory_form, ManifestForm::Diff);
    assert_eq!(manifest.rounds, 2, "the stop's own harvest is not a round");
    assert!(node.driver.memory_image(&dir).unwrap().is_none());
    assert!(node.driver.memory_diff_layout(&dir).unwrap().is_some());
}

#[test]
fn a_harvest_with_no_answer_is_indeterminate_and_settled_before_the_next_exchange() {
    let node = node_timed(
        features(),
        Timeouts {
            control: Duration::from_millis(500),
            snapshot_floor: Timeouts::FIRECRACKER.snapshot_floor,
            ..timeouts()
        },
    );
    // A harvest is bounded by the control bound, not the snapshot's floor of two minutes.
    let mut spec = linux_spec(node.images().to_str().unwrap()).unwrap();
    spec.boot = agentrun_domain::BootShape::new(2, 32, false, None, false).unwrap();
    spec.size = Size::new(2, 32).unwrap();
    let vm = node.create(&node.spec(spec)).unwrap();
    let vmm = node.vmm(&vm);
    vmm.on(
        "PUT /dirty-pages/harvest",
        Behavior::Hang(Duration::from_millis(1500)),
        1,
    );
    let round_dir = node.checkpoint_dir("round-hang");
    let error = node
        .driver
        .take_round(
            op(),
            &vm,
            RoundRequest {
                dir: &round_dir,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate, "{error:?}");
    assert!(!node.driver.takes_rounds(&vm));
    // The next exchange settles first: the VMM answered the harvest in the end, and its set
    // joins the journal before it is given back.
    node.driver.give_back_rounds(op(), &vm).unwrap();
    let lines = vmm.lines();
    assert!(
        lines.ends_with(&["GET /".to_string(), "PUT /dirty-pages/restore".to_string()]),
        "{lines:?}"
    );
    assert!(vm.rounds().journal.is_empty());
}

#[test]
fn a_vm_that_tracks_nothing_takes_no_round() {
    let node = node_with(NodeFeatures {
        proofs: HostProofs::ALL,
        ..NodeFeatures::minimal()
    });
    let vm = node.create(&node.description()).unwrap();
    assert!(!node.driver.takes_rounds(&vm));
    let round_dir = node.checkpoint_dir("no-round");
    let error = node
        .driver
        .take_round(
            op(),
            &vm,
            RoundRequest {
                dir: &round_dir,
                deadline: Instant::now() + Duration::from_secs(5),
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
}

// ---- resize, balloon

#[test]
fn a_resizable_vm_is_capped_at_its_size_when_it_is_claimed() {
    let node = node();
    let description = node.spec(resizable_spec(node.images().to_str().unwrap()).unwrap());
    let vm = node.create(&description).unwrap();
    // Built with four vCPUs and running two: the cap follows the leaf's limit, before the VM is
    // configured and its vCPU threads move into the child.
    let calls = node.host.calls();
    let limit = calls
        .iter()
        .position(|call| matches!(call, HostCall::MemoryMax(_)))
        .unwrap();
    assert_eq!(calls[limit + 1], HostCall::VcpuCap(2), "{calls:?}");
    // A restore takes its cap the same way.
    let run_dir = vm.run_dir().to_path_buf();
    let dir = node.checkpoint_dir("resizable");
    let done = node
        .driver
        .checkpoint(op(), &vm, capture(&dir, MemoryForm::Image))
        .unwrap();
    assert_eq!(done.form, CaptureForm::Ends);
    node.driver.kill(op(), vm).unwrap();
    for _ in 0..200 {
        if !run_dir.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let before = node.host.calls().len();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    node.driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let calls = node.host.calls()[before..].to_vec();
    let limit = calls
        .iter()
        .position(|call| matches!(call, HostCall::MemoryMax(_)))
        .unwrap();
    assert_eq!(calls[limit + 1], HostCall::VcpuCap(2), "{calls:?}");
    // A fixed VM's leaf has no child to cap.
    let fixed = self::node();
    fixed.create(&fixed.description()).unwrap();
    assert!(
        fixed
            .host
            .calls()
            .iter()
            .all(|call| !matches!(call, HostCall::VcpuCap(_)))
    );
}

#[test]
fn a_resizable_vm_whose_cap_is_refused_does_not_start() {
    let node = node();
    let description = node.spec(resizable_spec(node.images().to_str().unwrap()).unwrap());
    node.host.fail_vcpu_cap.store(true, Ordering::Relaxed);
    let error = node.create(&description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    assert_eq!(
        fs::read_dir(node.dir.path().join("vms")).unwrap().count(),
        0
    );
    assert!(node.host.calls().contains(&HostCall::Retire));
}

#[test]
fn an_adopted_resizable_vm_is_capped_at_the_size_its_manifest_records() {
    let node = node();
    let description = node.spec(resizable_spec(node.images().to_str().unwrap()).unwrap());
    let vm = node.create(&description).unwrap();
    node.driver
        .resize(
            op(),
            &vm,
            ResizeRequest {
                target: Size::new(3, 2048).unwrap(),
                deadline: Instant::now() + Duration::from_secs(5),
                limits: None,
            },
        )
        .unwrap();
    let host = FakeHost::restarted(&node.host);
    let driver = FirecrackerDriver::new(
        config(node.dir.path(), &host, &node.key, &node.rt, features()),
        host.clone(),
    )
    .unwrap();
    let found = driver.discover().unwrap();
    let expect = AdoptionExpectation {
        sandbox_id: sandbox(),
        tenant: Some(sandbox().tenant()),
        generation: GENERATION,
        io_engine: Some(IoEngine::Sync),
        track_dirty_pages: Some(true),
        vmm_uid: None,
        to_end: false,
    };
    driver.adopt(&found.owned[0], &expect).unwrap();
    assert!(
        host.calls().contains(&HostCall::VcpuCap(3)),
        "{:?}",
        host.calls()
    );
    // A cap the host refuses is logged; the VM is adopted all the same.
    let host = FakeHost::restarted(&node.host);
    host.fail_vcpu_cap.store(true, Ordering::Relaxed);
    let driver = FirecrackerDriver::new(
        config(node.dir.path(), &host, &node.key, &node.rt, features()),
        host.clone(),
    )
    .unwrap();
    let found = driver.discover().unwrap();
    driver.adopt(&found.owned[0], &expect).unwrap();
}

#[test]
fn a_memory_grow_raises_the_limit_then_plugs_and_records_the_size() {
    let node = node();
    let description = node.spec(resizable_spec(node.images().to_str().unwrap()).unwrap());
    let vm = node.create(&description).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let before = node.host.calls().len();
    let target = Size::new(4, 3072).unwrap();
    let resized = node
        .driver
        .resize(
            op(),
            &vm,
            ResizeRequest {
                target,
                deadline: Instant::now() + Duration::from_secs(5),
                limits: None,
            },
        )
        .unwrap();
    assert_eq!(resized.reached, target);
    let calls = node.host.calls()[before..].to_vec();
    assert!(matches!(calls[0], HostCall::MemoryMax(_)), "{calls:?}");
    assert_eq!(calls[1], HostCall::VcpuCap(4));
    assert_eq!(calls[2], HostCall::Share(CpuShare::Weight(400)));
    assert_eq!(
        vmm.lines(),
        ["PATCH /hotplug/memory", "GET /hotplug/memory"]
    );
    assert_eq!(
        vmm.requests()[0].body,
        serde_json::json!({"requested_size_mib": 1024})
    );
    assert_eq!(vm.manifest().spec.spec().size, target);
    assert_eq!(node.driver.vm_shape(&vm).size, target);
}

#[test]
fn a_grow_the_guest_does_not_plug_is_indeterminate() {
    let node = node();
    let description = node.spec(resizable_spec(node.images().to_str().unwrap()).unwrap());
    let vm = node.create(&description).unwrap();
    node.vmm(&vm).stall_plug();
    let error = node
        .driver
        .resize(
            op(),
            &vm,
            ResizeRequest {
                target: Size::new(2, 3072).unwrap(),
                deadline: Instant::now() + Duration::from_millis(100),
                limits: None,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
}

#[test]
fn a_shrink_waits_for_a_guest_that_is_still_moving_pages() {
    let node = node();
    let description = node.spec(resizable_spec(node.images().to_str().unwrap()).unwrap());
    let vm = node.create(&description).unwrap();
    let resize = |mem_mib| {
        node.driver.resize(
            op(),
            &vm,
            ResizeRequest {
                target: Size::new(2, mem_mib).unwrap(),
                deadline: Instant::now() + Duration::from_secs(60),
                limits: None,
            },
        )
    };
    resize(3072).unwrap();
    // One full block of a slow host: nothing is counted unplugged until all of it moved.
    node.vmm(&vm).unplug_takes(Duration::from_millis(2500));
    assert_eq!(resize(2048).unwrap().reached, Size::new(2, 2048).unwrap());
    assert_eq!(vm.manifest().spec.spec().size, Size::new(2, 2048).unwrap());
}

#[test]
fn a_resize_refused_before_the_cap_moves_is_not_applied() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let error = node
        .driver
        .resize(
            op(),
            &vm,
            ResizeRequest {
                target: Size::new(1, 2048).unwrap(),
                deadline: Instant::now() + Duration::from_secs(1),
                limits: None,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(
        node.vmm(&vm)
            .lines()
            .iter()
            .all(|line| !line.contains("hotplug"))
    );
}

#[test]
fn a_balloon_target_is_patched() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    node.driver
        .balloon(
            op(),
            &vm,
            agentrun_vmm_driver::BalloonRequest { target_mib: 256 },
        )
        .unwrap();
    let last = node.vmm(&vm).requests().pop().unwrap();
    assert_eq!(last.line(), "PATCH /balloon");
    assert_eq!(last.body, serde_json::json!({"amount_mib": 256}));
}

fn shed(within: Duration) -> agentrun_vmm_driver::ShedRequest {
    agentrun_vmm_driver::ShedRequest {
        deadline: Instant::now() + within,
    }
}

#[test]
fn a_shed_runs_one_hinting_run_until_the_vmm_reads_it_done() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    node.driver
        .shed(op(), &vm, shed(Duration::from_secs(5)))
        .unwrap();
    let requests = vmm.requests();
    let lines: Vec<String> = requests.iter().map(support::Request::line).collect();
    assert_eq!(
        lines,
        [
            "PATCH /balloon/hinting/start",
            "GET /balloon/hinting/status",
            "GET /balloon/hinting/status",
            "GET /balloon/hinting/status",
        ]
    );
    assert_eq!(
        requests[0].body,
        serde_json::json!({"acknowledge_on_stop": true})
    );
}

#[test]
fn a_shed_past_its_bound_stops_the_run_not_applied() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.stall_hinting();
    vmm.clear();
    let error = node
        .driver
        .shed(op(), &vm, shed(Duration::from_millis(40)))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    let lines = vmm.lines();
    assert_eq!(lines.first().unwrap(), "PATCH /balloon/hinting/start");
    assert_eq!(lines.last().unwrap(), "PATCH /balloon/hinting/stop");
}

#[test]
fn a_shed_of_a_vm_whose_balloon_hints_nothing_is_refused_before_any_request() {
    let node = node();
    let mut spec = linux_spec(node.images().to_str().unwrap()).unwrap();
    spec.free_page_hinting = false;
    let vm = node.create(&node.spec(spec)).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let error = node
        .driver
        .shed(op(), &vm, shed(Duration::from_secs(5)))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(vmm.lines().is_empty());
}

#[test]
fn a_shed_of_a_guest_restored_from_a_local_image_is_refused_before_any_request() {
    let node = node();
    let dir = checkpointed(&node, "for-shed");
    let description = node.description();
    let claim = node.claim();
    let memory = dir.join(MEMORY_FILE);
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let error = node
        .driver
        .shed(op(), &vm, shed(Duration::from_secs(5)))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(vmm.lines().is_empty());
}

// ---- inventory

#[test]
fn a_restarted_node_discovers_and_adopts_its_vmms() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let id = vm.backend_id();
    let host = FakeHost::restarted(&node.host);
    let driver = FirecrackerDriver::new(
        config(node.dir.path(), &host, &node.key, &node.rt, features()),
        host.clone(),
    )
    .unwrap();
    let found = driver.discover().unwrap();
    assert_eq!(found.owned.len(), 1, "{found:?}");
    assert_eq!(found.owned[0].backend_id, id);
    let expect = AdoptionExpectation {
        sandbox_id: sandbox(),
        tenant: Some(sandbox().tenant()),
        generation: GENERATION,
        io_engine: Some(IoEngine::Sync),
        track_dirty_pages: Some(true),
        vmm_uid: None,
        to_end: false,
    };
    let adopted = driver.adopt(&found.owned[0], &expect).unwrap();
    assert_eq!(adopted.phase(), Phase::Running);
    driver.suspend(op(), &adopted).unwrap();
    // The share it is owed is written at the keeper's next pass.
    assert!(host.leaves().run_pass());
    assert!(
        host.calls()
            .contains(&HostCall::Share(CpuShare::Weight(200)))
    );
    // Another generation is not adopted.
    let wrong = AdoptionExpectation {
        generation: GENERATION + 1,
        ..expect
    };
    let error = driver.adopt(&found.owned[0], &wrong).unwrap_err();
    assert!(
        matches!(error, DriverError::AdoptionRefused { .. }),
        "{error}"
    );
}

#[test]
fn a_vmm_that_does_not_answer_is_asked_again_and_ends_when_it_is_to_end() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let host = FakeHost::restarted(&node.host);
    let driver = FirecrackerDriver::new(
        config(node.dir.path(), &host, &node.key, &node.rt, features()),
        host.clone(),
    )
    .unwrap();
    let found = driver.discover().unwrap();
    let expect = AdoptionExpectation {
        sandbox_id: sandbox(),
        tenant: Some(sandbox().tenant()),
        generation: GENERATION,
        io_engine: None,
        track_dirty_pages: None,
        vmm_uid: None,
        to_end: false,
    };
    node.vmm(&vm).stop();
    let error = driver.adopt(&found.owned[0], &expect).unwrap_err();
    assert!(
        matches!(&error, DriverError::Failed { reason, .. } if reason.contains("does not answer")),
        "nothing is proved of its guest: {error}"
    );
    let to_end = AdoptionExpectation {
        to_end: true,
        ..expect
    };
    let bound = driver.adopt(&found.owned[0], &to_end).unwrap();
    driver.kill(op(), bound).unwrap();
    assert!(driver.discover().unwrap().owned.is_empty());
}

#[test]
fn a_guest_that_a_dead_node_left_in_a_capture_runs_again_with_its_pages() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    // The node dies after its capture, before anything named it.
    let dir = node.checkpoint_dir("cut-short");
    node.driver
        .checkpoint(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap();
    let host = FakeHost::restarted(&node.host);
    let driver = FirecrackerDriver::new(
        config(node.dir.path(), &host, &node.key, &node.rt, features()),
        host.clone(),
    )
    .unwrap();
    let found = driver.discover().unwrap();
    let expect = AdoptionExpectation {
        sandbox_id: sandbox(),
        tenant: Some(sandbox().tenant()),
        generation: GENERATION,
        io_engine: Some(IoEngine::Sync),
        track_dirty_pages: Some(true),
        vmm_uid: None,
        to_end: false,
    };
    let adopted = driver.adopt(&found.owned[0], &expect).unwrap();
    assert_eq!(adopted.phase(), Phase::Suspended);
    vmm.clear();
    driver.resume_stopped(op(), &adopted, &dir).unwrap();
    assert_runs_on(
        &node,
        &adopted,
        &vmm,
        &["PUT /dirty-pages/restore", "PATCH /drives/d1", "PATCH /vm"],
    );
    assert!(!dir.join(MEMORY_FILE).exists());
}

#[test]
fn snapshot_artifacts_are_described_rebound_and_deleted() {
    let node = node();
    let dir = checkpointed(&node, "artifacts");
    node.driver
        .rebind_snapshot_template(op(), &dir, "t0a1b2c3/other:2")
        .unwrap();
    let described = node.driver.describe_snapshot(&dir).unwrap().unwrap();
    assert_eq!(described.template, "t0a1b2c3/other:2");
    assert_eq!(described.format_key, node.driver.restore_format_key());
    node.driver.delete_snapshot(op(), &dir).unwrap();
    assert!(node.driver.describe_snapshot(&dir).unwrap().is_none());
    assert!(node.driver.validate_snapshot(&dir).is_err());
    node.driver.delete_snapshot(op(), &dir).unwrap();
}

#[test]
fn facts_name_the_backend() {
    let node = node();
    assert_eq!(node.driver.capabilities().layout_tag, "fc-v1/sync");
    assert_eq!(node.driver.restore_format_key().layout_tag(), "fc-v1/sync");
    let set = node.driver.cpu_templates(None).unwrap();
    assert!(set.derived);
    let report = node.driver.probe();
    assert!(
        report
            .lines
            .iter()
            .any(|l| l.feature == "firecracker_vm_ahead" && l.available)
    );
}

#[test]
fn a_cut_of_the_root_runs_while_the_guest_runs() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.clear();
    let cut = node.driver.cut_root(op(), &vm).unwrap();
    assert_eq!(vmm.lines(), ["PATCH /drives/d1"]);
    assert!(
        cut.sealed
            .as_str()
            .starts_with(node.writer.parent().unwrap().to_str().unwrap())
    );
    assert!(cut.writer.as_str().ends_with("drive-1.1.cow"));
    node.driver.index_disks(op(), &vm).unwrap();
}

/// The node's description with a writable data disk on a chain of its own in the VM's
/// directory, over the base name that a disk that keeps versions has; and that drive's index.
fn with_versioned_disk(node: &Node) -> (VmDescription, usize) {
    let mut spec = linux_spec(node.images().to_str().unwrap()).unwrap();
    let dir = node.writer.parent().unwrap();
    let disk = |path: &Path| agentrun_vmm_ir::DataDisk {
        path: HostPath::from_path(path).unwrap(),
        size_bytes: 1 << 26,
        read_only: false,
        scratch: false,
        keeps_versions: false,
        block_size: agentrun_vmm_ir::BlockSize::B4096,
    };
    // The drive's place is the layout's: read it before the writer gets its name.
    spec.data_disks.push(disk(&dir.join("placeholder")));
    let index = node
        .spec(spec.clone())
        .layout()
        .drives()
        .iter()
        .find(|slot| matches!(slot.role, agentrun_vmm_ir::DriveRole::DataDisk { .. }))
        .unwrap()
        .index;
    let base = node.dir.path().join("data.img");
    fs::File::create(&base).unwrap().set_len(1 << 26).unwrap();
    let drive = Drive::new(
        agentrun_chains::VmDir::at(dir),
        u32::try_from(index).unwrap(),
        &node.dir.path().join("setup-data-link"),
    );
    let writer = drive
        .create_versioned(
            &base,
            1 << 26,
            WriterOptions {
                allocate_ahead: 0,
                ..WriterOptions::default()
            },
        )
        .unwrap();
    spec.data_disks[0] = disk(&writer.path);
    (node.spec(spec), index)
}

fn disk_cut(drive: usize, sealed: &str) -> DiskCutRequest {
    DiskCutRequest {
        drive,
        sealed: sealed.to_owned(),
    }
}

#[test]
fn a_list_of_disks_is_cut_under_the_names_given_while_the_guest_runs() {
    let node = node();
    assert!(node.driver.capabilities().disk_versions);
    let (description, data) = with_versioned_disk(&node);
    let vm = node.create(&description).unwrap();
    let vmm = node.vmm(&vm);
    let chain = fs::canonicalize(node.writer.parent().unwrap()).unwrap();
    vmm.clear();
    // The data disk alone: one update of its drive, and no stop of the guest.
    let cuts = node
        .driver
        .cut_disks(op(), &vm, &[disk_cut(data, "v1.data.cow")])
        .unwrap();
    assert_eq!(vmm.lines(), [format!("PATCH /drives/d{data}")]);
    assert_eq!(vm.phase(), Phase::Running);
    let [cut] = cuts.as_slice() else {
        panic!("one disk was asked for");
    };
    assert_eq!(cut.drive, data);
    assert_eq!(
        fs::canonicalize(cut.sealed.as_path()).unwrap(),
        chain.join("v1.data.cow")
    );
    assert!(agentrun_chains::writer::is_sealed(cut.sealed.as_path()).unwrap());
    assert!(
        cut.writer
            .as_str()
            .ends_with(&format!("drive-{data}.1.cow"))
    );
    assert_eq!(cut.size_bytes, 1 << 26);
    assert!(
        matches!(&cut.base, CutBase::File(base) if base.as_str().ends_with("/versioned.base")),
        "{:?}",
        cut.base
    );
    assert!(cut.takes_folds);
    // Both disks in one call, in the order given.
    vmm.clear();
    let both = node
        .driver
        .cut_disks(
            op(),
            &vm,
            &[disk_cut(1, "v2.root.cow"), disk_cut(data, "v2.data.cow")],
        )
        .unwrap();
    // Two disks are cut under one stop of the vCPUs, which run again after the last cut.
    assert_eq!(
        vmm.lines(),
        [
            "PATCH /vm".to_owned(),
            "PATCH /drives/d1".to_owned(),
            format!("PATCH /drives/d{data}"),
            "PATCH /vm".to_owned()
        ]
    );
    assert!(both[0].writer.as_str().ends_with("drive-1.1.cow"));
    assert!(
        both[1]
            .writer
            .as_str()
            .ends_with(&format!("drive-{data}.2.cow"))
    );
    assert!(
        matches!(&both[0].base, CutBase::File(base) if base.as_str().ends_with("/drive-1.base"))
    );
    // A name that was used, a drive named twice, and a drive that is no chain are refused
    // before the VMM is asked for anything.
    vmm.clear();
    for refused in [
        vec![disk_cut(1, "v3.root.cow"), disk_cut(data, "v1.data.cow")],
        vec![disk_cut(data, "v3.a.cow"), disk_cut(data, "v3.b.cow")],
        vec![disk_cut(1, "v3.root.cow"), disk_cut(0, "v3.tools.cow")],
    ] {
        let error = node.driver.cut_disks(op(), &vm, &refused).unwrap_err();
        assert_ne!(error.disposition(), Disposition::Indeterminate, "{error:?}");
    }
    assert_eq!(vmm.lines(), Vec::<String>::new());
    assert!(!chain.join("v3.root.cow").exists());
}

#[test]
fn a_refusal_of_the_second_disk_keeps_the_first_cut_and_the_guest_runs() {
    let node = node();
    let (description, data) = with_versioned_disk(&node);
    let vm = node.create(&description).unwrap();
    let vmm = node.vmm(&vm);
    let chain = fs::canonicalize(node.writer.parent().unwrap()).unwrap();
    vmm.on(
        &format!("PATCH /drives/d{data}"),
        Behavior::Fail(400, "a request is held".into()),
        1,
    );
    let request = [disk_cut(1, "w1.root.cow"), disk_cut(data, "w1.data.cow")];
    let error = node.driver.cut_disks(op(), &vm, &request).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate, "{error:?}");
    assert_eq!(vm.phase(), Phase::Running);
    assert_eq!(vmm.vm_state(), "Running");
    // The root's cut stands, and the data disk's writer is not sealed. The fake VMM holds no
    // file open, so nobody can say which writer it serves: every file of the move is kept.
    assert!(agentrun_chains::writer::is_sealed(&chain.join("w1.root.cow")).unwrap());
    let writer = chain.join(format!("drive-{data}.cow"));
    assert!(!agentrun_chains::writer::is_sealed(&writer).unwrap());
    assert!(chain.join(format!("drive-{data}.1.cow")).exists());
    // Until that move is settled no cut touches the guest: the next call is refused first.
    vmm.clear();
    let request = [disk_cut(1, "w2.root.cow"), disk_cut(data, "w2.data.cow")];
    let error = node.driver.cut_disks(op(), &vm, &request).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    assert!(!vmm.lines().iter().any(|line| line.starts_with("PATCH")));
    assert!(!chain.join("w2.root.cow").exists());
    assert_eq!(vm.phase(), Phase::Running);
}

#[test]
fn a_seal_the_vmm_refuses_runs_the_guest_again_not_applied() {
    let node = node();
    let vm = node.create(&node.description()).unwrap();
    let vmm = node.vmm(&vm);
    vmm.on(
        "PATCH /drives/d1",
        Behavior::Fail(400, "a request is held".into()),
        1,
    );
    let dir = node.checkpoint_dir("seal-fails");
    let error = node
        .driver
        .checkpoint_held(op(), &vm, capture(&dir, MemoryForm::Diff))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    assert_eq!(vm.phase(), Phase::Running);
    assert_eq!(vmm.vm_state(), "Running");
    assert!(!dir.join(STATE_FILE).exists());
    // The writer is not sealed: the next capture seals it.
    let again = node.checkpoint_dir("seal-again");
    node.driver
        .checkpoint_held(op(), &vm, capture(&again, MemoryForm::Diff))
        .unwrap();
}

// ---- CPU templates

/// A bitmap of 32 bits with `value` at `bit` and every other bit unspecified.
fn one_bit(bit: u32, value: char) -> String {
    (0..32u32)
        .rev()
        .map(|b| if b == bit { value } else { 'x' })
        .collect()
}

#[test]
fn a_catalog_qualified_through_the_helper_boots_under_its_file() {
    // A stand-in helper whose dump is a host with RDSEED (`cpuid(0x7,0,ebx)` bit 18).
    let dump = format!(
        r#"{{"cpuid_modifiers":[{{"leaf":"0x7","subleaf":"0x0","flags":1,"modifiers":[{{"register":"ebx","bitmap":"0b{:032b}"}}]}}]}}"#,
        1u32 << 18
    );
    let node = node_configured(features(), |settings, dir| {
        use std::os::unix::fs::PermissionsExt;
        let helper = dir.join("cpu-template-helper");
        fs::write(
            &helper,
            format!("#!/bin/sh\nprintf '%s' '{dump}' > \"$4\"\n"),
        )
        .unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
        settings.template_helper = Some(helper);
    });
    let hide = format!(
        r#"{{"cpuid_modifiers": [{{"leaf": "0x7", "subleaf": "0x0", "flags": 1,
            "modifiers": [{{"register": "ebx", "bitmap": "0b{}"}}]}}]}}"#,
        one_bit(18, '0')
    );
    let catalog = agentrun_vmm_driver::cpu_template::CpuTemplateCatalog::read(&[
        agentrun_vmm_driver::cpu_template::CatalogFile {
            name: "hide-rdseed.json".into(),
            bytes: hide.clone().into_bytes(),
        },
    ])
    .unwrap();
    let set = node.driver.cpu_templates(Some(&catalog)).unwrap();
    assert!(!set.derived);
    assert_eq!(set.pinned, catalog.entries()[0].digest());

    let mut spec = node.description().spec().clone();
    spec.cpu_template = set.pinned;
    let vm = node.create(&VmDescription::new(spec).unwrap()).unwrap();
    let requests = node.vmm(&vm).requests();
    let config = requests
        .iter()
        .find(|request| request.line() == "PUT /cpu-config")
        .expect("the create sends the pinned template");
    // The catalog's file as the operator wrote it.
    assert_eq!(
        config.body,
        serde_json::from_str::<serde_json::Value>(&hide).unwrap()
    );

    // A catalog the host does not present refuses, naming the file.
    let needs = agentrun_vmm_driver::cpu_template::CpuTemplateCatalog::read(&[
        agentrun_vmm_driver::cpu_template::CatalogFile {
            name: "needs-adx.json".into(),
            bytes: format!(
                r#"{{"cpuid_modifiers": [{{"leaf": "0x7", "subleaf": "0x0", "flags": 1,
                    "modifiers": [{{"register": "ebx", "bitmap": "0b{}"}}]}}]}}"#,
                one_bit(19, '1')
            )
            .into_bytes(),
        },
    ])
    .unwrap();
    let error = node
        .driver
        .cpu_templates(Some(&needs))
        .unwrap_err()
        .to_string();
    assert!(error.contains("needs-adx.json"), "{error}");
}

#[test]
fn a_catalog_with_no_helper_is_refused() {
    let node = node();
    let catalog = agentrun_vmm_driver::cpu_template::CpuTemplateCatalog::read(&[
        agentrun_vmm_driver::cpu_template::CatalogFile {
            name: "hide-rdseed.json".into(),
            bytes: format!(
                r#"{{"cpuid_modifiers": [{{"leaf": "0x7", "subleaf": "0x0", "flags": 1,
                    "modifiers": [{{"register": "ebx", "bitmap": "0b{}"}}]}}]}}"#,
                one_bit(18, '0')
            )
            .into_bytes(),
        },
    ])
    .unwrap();
    let error = node.driver.cpu_templates(Some(&catalog)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    let error = error.to_string();
    assert!(error.contains("no CPU template helper"), "{error}");
    // The node stays on the template derived from its host.
    assert!(node.driver.cpu_templates(None).unwrap().derived);
}

#[test]
fn a_claimed_jailed_process_brings_its_slot_to_the_run_or_gives_it_back() {
    use agentrun_vmm_ir::{JailNetwork, JailShape};
    let node = node();
    let jailed = JailShape::new(JailNetwork::Jailed, false);
    *node.host.jailed.lock() = vec![7, 8];
    let offered = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));

    // The run takes the first process's slot: the process is the start's, its slot the run's.
    let seen = std::sync::Arc::clone(&offered);
    let taken = node
        .driver
        .claim_pooled(op(), jailed, &move |token| {
            seen.lock().push(token);
            true
        })
        .unwrap();
    assert_eq!(*offered.lock(), [7]);
    node.driver.give_back_process(op(), taken);
    assert!(
        node.host.returned.lock().is_empty(),
        "the run gives its own slot back"
    );

    // A run that refuses the slot sends the process back, its slot with it.
    assert!(node.driver.claim_pooled(op(), jailed, &|_| false).is_none());
    assert_eq!(*node.host.returned.lock(), [8]);

    // None is stocked, and an isolated shape holds no slot.
    assert!(node.driver.claim_pooled(op(), jailed, &|_| true).is_none());
    *node.host.jailed.lock() = vec![9];
    let isolated = JailShape::new(JailNetwork::Isolated, false);
    assert!(
        node.driver
            .claim_pooled(op(), isolated, &|_| true)
            .is_none()
    );
    assert_eq!(*node.host.jailed.lock(), [9]);
}
