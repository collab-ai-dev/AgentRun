//! The Cloud Hypervisor driver through the driver interface, against a fake Cloud Hypervisor API
//! server on a Unix socket: every request checked, and each failure's disposition.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_chains::VmDir;
use agentrun_chains::cut::Drive;
use agentrun_chains::writer::{Writer, WriterOptions, is_sealed};
use agentrun_cow::delta::ParentKind;
use agentrun_domain::{SandboxLimits, Size, TokenRate};
use agentrun_identity::{BackendId, OperationId, SandboxId};
use agentrun_vmm_cloud_hypervisor::features::{BUILD_FEATURES, BinaryVersion, REQUIRED_FEATURES};
use agentrun_vmm_cloud_hypervisor::host::VmmProcess;
use agentrun_vmm_cloud_hypervisor::{ChVm, CloudHypervisorConfig, CloudHypervisorDriver, VmPhase};
use agentrun_vmm_driver::discovery::AdoptionExpectation;
use agentrun_vmm_driver::endpoint::{EndpointKind, EndpointOwner};
use agentrun_vmm_driver::jail::account::AccountConfig;
use agentrun_vmm_driver::jail::cgroup::CgroupTree;
use agentrun_vmm_driver::pool::PoolConfig;
use agentrun_vmm_driver::timeouts::Timeouts;
use agentrun_vmm_driver::{
    CaptureForm, CaptureRequest, CreateRequest, CutBase, DiskCutRequest, DiskFate, Disposition,
    Driver, DriverError, MemoryForm, MemorySource, NetworkAttachment, ResizeRequest,
    RestoreRequest, RoundRequest, StartRequest, Vm,
};
use agentrun_vmm_ir::test_support::{linux_spec, macos_spec, networked_spec, resizable_spec};
use agentrun_vmm_ir::{
    FsAttachment, GuestOs, HostPath, JailNetwork, JailShape, KvmAbiClass, OWNER_MANIFEST_FILE,
    OwnerClaim, OwnerKey, RestoreMode, VmDescription, VmSpec,
};
use serde_json::{Value, json};
use support::{FakeHost, Known, Reply};

const UID_BASE: u32 = 1_000_000;
const GENERATION: u64 = 4;

struct Node {
    dir: tempfile::TempDir,
    host: FakeHost,
    driver: CloudHypervisorDriver,
    key: OwnerKey,
}

fn version() -> BinaryVersion {
    BinaryVersion {
        line: 55,
        build: "55.0.0".to_string(),
        features: BUILD_FEATURES
            .iter()
            .chain(REQUIRED_FEATURES.iter())
            .map(|f| f.to_string())
            .collect(),
    }
}

fn config(dir: &Path, key: &OwnerKey) -> CloudHypervisorConfig {
    let system = dir.join("sys");
    let mut config = CloudHypervisorConfig::new(
        &system,
        "/opt/ch/cloud-hypervisor",
        version(),
        key.clone(),
        KvmAbiClass::Linux {
            major: 6,
            minor: 8,
            pvm: false,
        },
        CgroupTree::new(&dir.join("cg"), "n1", &system),
        AccountConfig {
            base: UID_BASE,
            group_gid: 5,
            kvm_gid: 6,
            core_dumps: false,
        },
    );
    config.kernel = Some(dir.join("vmlinux"));
    config.netns_path = dir.join("netns");
    config.host_cpu_identity = b"test-cpu".to_vec();
    config.backend_start = 0xabc;
    config.ruleset.delta_roots = vec![dir.join("delta")];
    config.timeouts = Timeouts {
        control: Duration::from_millis(400),
        boot: Duration::from_millis(400),
        snapshot_floor: Duration::from_secs(2),
        pause_resume: Duration::from_millis(400),
        api_ready: Duration::from_millis(400),
        kill_exit: Duration::from_millis(100),
    };
    config.unplug_stall = Duration::from_millis(50);
    config.pool = PoolConfig {
        low_watermark: 1,
        high_watermark: 2,
        refill_concurrency: 1,
        ..PoolConfig::default()
    };
    config
}

fn node() -> Node {
    node_with(|_| {})
}

fn node_with(change: impl FnOnce(&mut CloudHypervisorConfig)) -> Node {
    let dir = tempfile::Builder::new()
        .prefix("c")
        .tempdir_in("/tmp")
        .unwrap();
    fs::write(dir.path().join("netns"), b"").unwrap();
    fs::create_dir_all(dir.path().join("chain")).unwrap();
    let key = OwnerKey::from_bytes([9; 32]);
    let host = FakeHost::new(dir.path(), &dir.path().join("netns"), UID_BASE);
    let mut config = config(dir.path(), &key);
    change(&mut config);
    let driver = CloudHypervisorDriver::new(config, std::sync::Arc::new(host.clone())).unwrap();
    Node {
        dir,
        host,
        driver,
        key,
    }
}

impl Node {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// A listening Unix socket at `name`, standing in for a virtiofsd's: a root node lends the
    /// VMM sockets and refuses anything else. The listener is kept while the path must stay one.
    fn socket(&self, name: &str) -> (PathBuf, std::os::unix::net::UnixListener) {
        let path = self.path(name);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        (path, listener)
    }

    fn chain_dir(&self) -> String {
        self.path("chain").display().to_string()
    }

    /// The VMM `id`'s own directory of the delta root, made at its spawn.
    fn own_dir(&self, id: BackendId) -> PathBuf {
        self.path("delta").join("vms").join(id.to_string())
    }

    fn description(&self, spec: VmSpec) -> VmDescription {
        let mut spec = spec;
        spec.cpu_template = self.driver.templates().pinned;
        VmDescription::new(spec).unwrap()
    }

    /// A Linux guest whose root writer is a real delta over a sparse base.
    fn linux(&self) -> VmDescription {
        self.make_writer();
        self.description(linux_spec(&self.chain_dir()).unwrap())
    }

    fn make_writer(&self) {
        make_writer_in(&self.path("chain"));
    }

    /// Takes a VMM as a start does before it lays its disks out (the stocked one where the stock
    /// has one), and lays a Linux guest's root writer out in that VMM's own delta directory.
    fn take_linux(&self) -> (BackendId, VmDescription) {
        let id = self
            .driver
            .take_process(
                op(),
                JailShape::new(JailNetwork::Isolated, false),
                &[],
                Instant::now() + Duration::from_secs(10),
            )
            .unwrap()
            .expect("a delta root names a VMM's own directory");
        let chain = self.own_dir(id);
        make_writer_in(&chain);
        (
            id,
            self.description(linux_spec(&chain.display().to_string()).unwrap()),
        )
    }

    fn claim(&self) -> OwnerClaim {
        OwnerClaim::sign(
            &self.key,
            sandbox(),
            Some(sandbox().tenant()),
            GENERATION,
            [3; 32],
        )
    }

    fn create(&self, description: &VmDescription) -> Result<ChVm, DriverError> {
        self.create_in(description, None)
    }

    /// A create in the process a start took.
    fn create_in(
        &self,
        description: &VmDescription,
        process: Option<BackendId>,
    ) -> Result<ChVm, DriverError> {
        let claim = self.claim();
        self.driver.create(
            op(),
            CreateRequest {
                start: StartRequest {
                    process,
                    ..start(description, &claim, NetworkAttachment::None)
                },
                kernel: None,
                boot_args: "console=off reboot=k panic=1 root=/dev/vda rw",
                boot_line: agentrun_vmm_driver::BootLine::default(),
            },
        )
    }

    fn capture_dir(&self, name: &str) -> PathBuf {
        let dir = self.path("checkpoints").join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

/// A sparse root base and its writer in `chain`, once.
fn make_writer_in(chain: &Path) {
    if chain.join("drive-0.cow").exists() {
        return;
    }
    fs::create_dir_all(chain).unwrap();
    let base = chain.join("drive-0.base");
    File::create(&base).unwrap().set_len(1 << 30).unwrap();
    Writer::create(
        chain,
        "drive-0.cow",
        ParentKind::RawFile,
        "drive-0.base",
        1 << 30,
        WriterOptions {
            allocate_ahead: 0,
            ..WriterOptions::default()
        },
    )
    .unwrap();
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn op() -> OperationId {
    OperationId::new_create()
}

fn start<'a>(
    description: &'a VmDescription,
    claim: &'a OwnerClaim,
    network: NetworkAttachment<'a>,
) -> StartRequest<'a> {
    StartRequest {
        description,
        owner: claim,
        template: "t0a1b2c3/base:1",
        network_adapter_profile_version: 2,
        network,
        devices: Vec::new(),
        deadline: Instant::now() + Duration::from_secs(10),
        process: None,
        steps: None,
    }
}

fn api(node: &Node, vm: &ChVm) -> support::FakeApi {
    node.host.process(vm.pid()).process.api.clone()
}

fn body(api: &support::FakeApi, endpoint: &str) -> Value {
    api.calls(endpoint).last().unwrap().body.clone()
}

// ---- create

#[test]
fn a_vm_with_no_pidfd_has_no_tap_queues_to_take() {
    let node = node();
    let description = node.linux();
    let vm = node.create(&description).unwrap();
    assert!(node.driver.tap_queues(&vm).unwrap().is_empty());
}

#[test]
fn a_boot_creates_boots_and_moves_its_sockets() {
    let node = node();
    let description = node.linux();
    let vm = node.create(&description).unwrap();
    let api = api(&node, &vm);
    assert_eq!(api.endpoints(), vec!["vm.create", "vm.boot"]);
    let config = body(&api, "vm.create");
    assert_eq!(config["cpus"]["boot_vcpus"], 2);
    assert_eq!(config["cpus"]["max_vcpus"], 2);
    assert_eq!(config["cpus"]["kvm_hyperv"], false);
    assert_eq!(config["cpus"]["core_scheduling"], "Off");
    assert!(
        config["cpus"].get("profile").is_none(),
        "a derived template applies no profile"
    );
    assert_eq!(config["memory"]["size"], 2048u64 << 20);
    assert_eq!(config["memory"]["thp"], false);
    assert_eq!(config["memory"]["shared"], false);
    assert!(config["memory"].get("hotplug_size").is_none());
    assert_eq!(config["serial"]["mode"], "Null");
    assert_eq!(config["console"]["mode"], "Off");
    assert_eq!(config["vsock"]["cid"], 3);
    assert_eq!(
        config["balloon"],
        json!({"size": 0, "deflate_on_oom": true, "free_page_reporting": true})
    );
    assert_eq!(config["rng"]["src"], "/dev/urandom");
    let cmdline = config["payload"]["cmdline"].as_str().unwrap();
    assert!(
        cmdline.starts_with("console=off reboot=k panic=1 root=/dev/vda ro init=/agentrun/init "),
        "{cmdline}"
    );
    assert!(
        cmdline.contains(
            "init=/agentrun/init agentrun_root=block:/dev/vdb agentrun_disk_atime=noatime"
        ),
        "{cmdline}"
    );
    assert!(
        cmdline.contains("agentrun_lower=/dev/vdc agentrun_lower_devices=/dev/vdd"),
        "{cmdline}"
    );
    assert!(
        cmdline.contains(" damon_reclaim.enabled=Y damon_reclaim.min_age=30000000 "),
        "{cmdline}"
    );
    assert!(
        cmdline.ends_with(
            " page_reporting.page_reporting_order=6 mitigations=off nowatchdog selinux=0 \
             debugfs=off nopvspin"
        ),
        "{cmdline}"
    );
    assert_eq!(
        config["payload"]["kernel"],
        node.path("vmlinux").display().to_string()
    );
    let disks = config["disks"].as_array().unwrap();
    assert_eq!(disks.len(), 4);
    assert_eq!(disks[0]["id"], "d0");
    assert_eq!(disks[0]["readonly"], true);
    assert_eq!(disks[0]["image_type"], "Raw");
    assert_eq!(disks[0]["num_queues"], 1);
    assert_eq!(disks[0]["queue_size"], 128);
    // A read-only image takes no discard; a writable disk gives back what its guest discards.
    assert_eq!(disks[0]["sparse"], false);
    assert_eq!(disks[1]["id"], "d1");
    assert_eq!(disks[1]["image_type"], "LocalCow");
    assert_eq!(disks[1]["readonly"], false);
    assert_eq!(disks[1]["direct"], false);
    assert_eq!(disks[1]["backing_files"], true);
    assert_eq!(disks[1]["sparse"], true);
    // A writable disk's queues: `disk_queues` (4), at most one per boot vCPU.
    let vcpus = config["cpus"]["boot_vcpus"].as_u64().unwrap();
    assert_eq!(disks[1]["num_queues"], 4.min(vcpus));
    assert_eq!(disks[1]["guest_block_size"], 4096);
    assert_eq!(disks[1]["guest_optimal_io_size"], 512 * 1024);
    // Nothing on the host outlives a loss of its power: a Linux guest is offered no flush, on
    // the read-only disks neither.
    for disk in disks {
        assert_eq!(disk["no_guest_flush"], true);
    }
    let link = PathBuf::from(disks[1]["path"].as_str().unwrap());
    assert_eq!(link, vm.run_dir().join("drive-1"));
    assert_eq!(
        fs::read_link(&link).unwrap(),
        node.path("chain").join("drive-0.cow")
    );
    // The sockets and the log moved into the run directory; `vmm/` is gone.
    assert!(vm.run_dir().join("api.sock").exists());
    assert!(vm.run_dir().join("vsock.sock").exists());
    assert!(vm.run_dir().join("vmm.log").exists());
    assert!(!vm.run_dir().join("vmm").exists());
    assert_eq!(vm.api().socket(), vm.run_dir().join("api.sock"));
    // The leaf's limit and the owner manifest came before the VM's configuration.
    let leaf = node.host.process(vm.pid()).leaf;
    assert!(leaf.writes.lock()[0].starts_with("memory.max="));
    let manifest: Value =
        serde_json::from_slice(&fs::read(vm.run_dir().join(OWNER_MANIFEST_FILE)).unwrap()).unwrap();
    assert_eq!(manifest["version"], 9);
    assert_eq!(manifest["pid"], vm.pid());
    assert_eq!(vm.phase(), VmPhase::Running);
    assert_eq!(
        *node.host.process(vm.pid()).process.oom_score.lock(),
        Some(500)
    );
}

#[test]
fn a_nic_is_added_with_its_tap_queues_as_descriptors() {
    let node = node();
    node.make_writer();
    let description = node.description(networked_spec(&node.chain_dir()).unwrap());
    let tap = node.path("tap-queue");
    fs::write(&tap, b"").unwrap();
    let queue = EndpointOwner::from_fd(
        "tap0",
        EndpointKind::TapQueue,
        File::open(&tap).unwrap().into(),
    )
    .unwrap();
    let namespace =
        EndpointOwner::from_path("hub", EndpointKind::Namespace, node.path("netns")).unwrap();
    let epoch = agentrun_identity::ProcessEpoch::new_v7();
    let claim = node.claim();
    let vm = node
        .driver
        .create(
            op(),
            CreateRequest {
                start: start(
                    &description,
                    &claim,
                    NetworkAttachment::JailTaps {
                        queues: vec![queue.lend(epoch).unwrap()],
                        namespace: namespace.lend(epoch).unwrap(),
                    },
                ),
                kernel: None,
                boot_args: "console=off",
                boot_line: agentrun_vmm_driver::BootLine::default(),
            },
        )
        .unwrap();
    let api = api(&node, &vm);
    assert_eq!(api.endpoints(), vec!["vm.create", "vm.add-net", "vm.boot"]);
    let add = api.calls("vm.add-net").remove(0);
    assert_eq!(add.fds, vec![support::identity_of(&tap)]);
    assert_eq!(
        add.body,
        json!({"id": "net0", "mac": "02:00:00:00:00:01", "num_queues": 2, "offload_tso": true,
               "offload_ufo": true, "offload_csum": true})
    );
}

#[test]
fn a_resizable_boot_lends_its_vcpu_cgroup_before_the_create() {
    let node = node_with(|config| config.proofs = agentrun_vmm_ir::HostProofs::ALL);
    node.make_writer();
    let description = node.description(resizable_spec(&node.chain_dir()).unwrap());
    let vm = node.create(&description).unwrap();
    let api = api(&node, &vm);
    assert_eq!(
        api.endpoints(),
        vec!["vm.vcpu-cgroup", "vm.create", "vm.boot"]
    );
    let lend = api.calls("vm.vcpu-cgroup").remove(0);
    assert_eq!(lend.body, Value::Null);
    assert_eq!(lend.fds.len(), 1);
    let config = body(&api, "vm.create");
    assert_eq!(config["cpus"]["boot_vcpus"], 4);
    assert_eq!(config["memory"]["hotplug_method"], "VirtioMem");
    assert_eq!(config["memory"]["hotplug_size"], 2048u64 << 20);
    let cmdline = config["payload"]["cmdline"].as_str().unwrap();
    assert!(
        cmdline.contains("maxcpus=2 memhp_default_state=online_movable"),
        "{cmdline}"
    );
    let leaf = node.host.process(vm.pid()).leaf;
    assert!(leaf.writes.lock().contains(&"vcpus.cpu.max=2".to_string()));
}

#[test]
fn a_resizable_vm_is_refused_on_a_host_that_proved_no_vcpu_cgroup() {
    let node = node();
    node.make_writer();
    let description = node.description(resizable_spec(&node.chain_dir()).unwrap());
    let error = node.create(&description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(node.host.processes.lock().is_empty(), "nothing was spawned");
    // Once the start-up proofs prove it, the same VM starts: the proofs are read at each start.
    node.driver.set_proofs(agentrun_vmm_ir::HostProofs::ALL);
    let vm = node.create(&description).unwrap();
    assert_eq!(api(&node, &vm).endpoints()[0], "vm.vcpu-cgroup");
}

#[test]
fn start_failures_carry_their_dispositions() {
    // The spawn fails: not_applied, retryable.
    let node = node();
    let description = node.linux();
    node.host.fail_spawn.store(true, Ordering::Release);
    let error = node.create(&description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(agentrun_error::ErrorExt::retry_after(&error).is_some());
    node.host.fail_spawn.store(false, Ordering::Release);

    // The VMM never listens: not_applied after the socket's bound, its directory removed.
    node.host.never_listens.store(true, Ordering::Release);
    let started = Instant::now();
    let error = node.create(&description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(started.elapsed() >= Duration::from_millis(400));
    let vms = node.path("sys").join("vms");
    assert_eq!(fs::read_dir(&vms).unwrap().count(), 0);
    node.host.never_listens.store(false, Ordering::Release);

    // The leaf's limit cannot be written: the VMM is ended, not_applied.
    let stocked = node.driver.refill_once();
    assert_eq!(stocked, 1);
    let (id, description) = node.take_linux();
    node.host
        .last()
        .leaf
        .fail_memory_max
        .store(true, Ordering::Release);
    let error = node.create_in(&description, Some(id)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(node.host.last().process.exit().status().is_some());
}

#[test]
fn a_create_whose_vmm_survives_its_kill_is_indeterminate() {
    let node = node();
    assert_eq!(node.driver.refill_once(), 1);
    let (id, description) = node.take_linux();
    let unit = node.host.last();
    unit.process
        .api
        .script("vm.boot", Reply::Status(500, "boot".into()));
    unit.process.survives_kill.store(true, Ordering::Release);
    let error = node.create_in(&description, Some(id)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
}

#[test]
fn an_unanswered_create_is_ended_and_not_applied() {
    let node = node();
    assert_eq!(node.driver.refill_once(), 1);
    let (id, description) = node.take_linux();
    let unit = node.host.last();
    unit.process
        .api
        .script("vm.create", Reply::Hang(Duration::from_millis(600)));
    let error = node.create_in(&description, Some(id)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(error.to_string().contains("create"), "{error}");
    let vms = node.path("sys").join("vms");
    assert_eq!(fs::read_dir(&vms).unwrap().count(), 0);
}

// ---- the stock

#[test]
fn a_stocked_vmm_is_prepared_ahead_and_taken_by_a_create() {
    let node = node();
    assert_eq!(node.driver.refill_once(), 1);
    let unit = node.host.last();
    let api = unit.process.api.clone();
    assert_eq!(
        api.endpoints(),
        vec!["vmm.create-vm-ahead", "vmm.threads-ahead"]
    );
    assert_eq!(
        body(&api, "vmm.create-vm-ahead"),
        json!({"nested": false, "smt": false})
    );
    assert_eq!(
        body(&api, "vmm.threads-ahead"),
        json!({"vcpus": 1, "block": 2, "net": 1, "net_ctl": 1, "vsock": 1, "rng": 1, "balloon": 1})
    );
    assert_eq!(node.driver.stock_ready(), 1);
    assert_eq!(*unit.process.oom_score.lock(), Some(500));
    // A create that knows only its chain directory gets a VMM spawned for it: a stocked VMM's
    // ruleset reaches no directory but its own.
    let spawned = node.host.processes.lock().len();
    let inline = node.create(&node.linux()).unwrap();
    assert_ne!(inline.pid(), unit.process.pid);
    assert_eq!(node.host.processes.lock().len(), spawned + 1);
    assert_eq!(node.driver.stock_ready(), 1);
    node.driver.kill(op(), inline).unwrap();
    // A start that takes its process before it lays its disks out takes the stocked one, whose
    // own directory, with its `capture/`, the VM is laid out in.
    let spawned = node.host.processes.lock().len();
    let (id, description) = node.take_linux();
    assert_eq!(node.driver.stock_ready(), 0);
    assert!(node.own_dir(id).join("capture").is_dir());
    let vm = node.create_in(&description, Some(id)).unwrap();
    assert_eq!(
        vm.pid(),
        unit.process.pid,
        "the create took the stocked VMM"
    );
    assert_eq!(node.host.processes.lock().len(), spawned);
    assert!(!vm.run_dir().join("pool.json").exists());
    // The VMM taken from the stock captures as a spawned one does: into its VM's staging
    // directory, its files moved into the checkpoint.
    let capture = snapshot_of(&node, &vm, "stocked", MemoryForm::Image);
    let dir = node.path("checkpoints").join("stocked");
    assert!(dir.join("config.json").is_file());
    assert!(dir.join("state.json").is_file());
    assert!(capture.files.iter().any(|f| f.name == "memory-ranges"));
    assert_eq!(
        fs::read_dir(node.own_dir(id).join("capture"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(vm.phase(), VmPhase::Running);
    // The directory the VM is laid out in is the VM's: the node removes it with the VM, and
    // the VMM's end leaves it.
    node.driver.kill(op(), vm).unwrap();
    assert!(node.own_dir(id).join("drive-0.cow").is_file());
}

#[test]
fn a_taken_vmm_given_back_or_never_claimed_takes_its_own_directories_with_it() {
    let node = node_with(|config| {
        config.ruleset.delta_roots = vec![
            config.ruleset.delta_roots[0].clone(),
            config.ruleset.delta_roots[0].with_file_name("delta-2"),
        ]
    });
    let shape = JailShape::new(JailNetwork::Isolated, false);
    let deadline = Instant::now() + Duration::from_secs(10);
    // A VMM spawned before its VM is known has its own directory in every root.
    let id = node
        .driver
        .take_process(op(), shape, &[], deadline)
        .unwrap()
        .unwrap();
    let own = [
        node.own_dir(id),
        node.path("delta-2").join("vms").join(id.to_string()),
    ];
    for dir in &own {
        assert!(dir.join("capture").is_dir(), "{}", dir.display());
    }
    node.driver.give_back_process(op(), id);
    for dir in &own {
        assert!(!dir.exists(), "{}", dir.display());
    }
    // A start that claims it keeps the directory its VM is laid out in, and the others go.
    let id = node
        .driver
        .take_process(op(), shape, &[], deadline)
        .unwrap()
        .unwrap();
    let second = node.path("delta-2").join("vms").join(id.to_string());
    make_writer_in(&second);
    let description = node.description(linux_spec(&second.display().to_string()).unwrap());
    let vm = node.create_in(&description, Some(id)).unwrap();
    assert!(!node.own_dir(id).exists());
    assert!(second.join("capture").is_dir());
    node.driver.kill(op(), vm).unwrap();
    // A VM laid out anywhere else is refused: the process it took is ended with its
    // directories.
    let id = node
        .driver
        .take_process(op(), shape, &[], deadline)
        .unwrap()
        .unwrap();
    let error = node.create_in(&node.linux(), Some(id)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(!node.own_dir(id).exists());
    // A process no start took is refused.
    let error = node.create_in(&node.linux(), Some(id)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    // No delta root: no VMM is taken ahead.
    let rootless = node_with(|config| config.ruleset.delta_roots.clear());
    assert_eq!(
        rootless
            .driver
            .take_process(op(), shape, &[], deadline)
            .unwrap(),
        None
    );
}

#[test]
fn a_restarted_node_ends_the_stock_its_predecessor_left() {
    let node = node();
    assert_eq!(node.driver.refill_once(), 1);
    let unit = node.host.last();
    let restarted = CloudHypervisorDriver::new(
        config(node.dir.path(), &node.key),
        std::sync::Arc::new(node.host.clone()),
    )
    .unwrap();
    assert_eq!(restarted.reclaim_pool_leftovers().unwrap(), 1);
    assert!(unit.process.exit().status().is_some());
    assert_eq!(
        fs::read_dir(node.path("sys").join("vms")).unwrap().count(),
        0
    );
    // Its own delta directory went with it.
    assert_eq!(
        fs::read_dir(node.path("delta").join("vms"))
            .unwrap()
            .count(),
        0
    );
}

/// Three stocked VMMs of `node`, which exit only once all of them were killed.
fn stock_of_three(node: &Node) -> Vec<Known> {
    for _ in 0..3 {
        node.driver.refill_once();
    }
    let known = node.host.processes.lock().clone();
    assert_eq!(known.len(), 3);
    for (at, unit) in known.iter().enumerate() {
        let mut with = known.clone();
        with.remove(at);
        *unit.process.exits_with.lock() = with.into_iter().map(|other| other.process).collect();
    }
    known
}

fn keeps_three(config: &mut CloudHypervisorConfig) {
    config.pool.low_watermark = 3;
    config.pool.high_watermark = 4;
}

/// VMMs that end their KVM VMs together share the kernel's wait: a node that ends one after
/// another waits for each.
#[test]
fn a_stopped_node_leaves_no_stocked_vmm_and_kills_them_all_before_the_first_wait() {
    let node = node_with(keeps_three);
    let stock = stock_of_three(&node);
    node.driver.end_pool();
    for unit in &stock {
        assert!(unit.process.exit().status().is_some());
    }
    assert_eq!(
        fs::read_dir(node.path("sys").join("vms")).unwrap().count(),
        0
    );
    // A node that stops builds no more.
    assert_eq!(node.driver.refill_once(), 0);
}

#[test]
fn leftovers_are_killed_whole_before_the_first_wait() {
    let node = node_with(keeps_three);
    let stock = stock_of_three(&node);
    let restarted = CloudHypervisorDriver::new(
        config(node.dir.path(), &node.key),
        std::sync::Arc::new(node.host.clone()),
    )
    .unwrap();
    assert_eq!(restarted.reclaim_pool_leftovers().unwrap(), 3);
    for unit in &stock {
        assert!(unit.process.exit().status().is_some());
    }
}

#[test]
fn leftovers_that_do_not_exit_hold_a_start_for_one_bound() {
    let node = node_with(keeps_three);
    for unit in stock_of_three(&node) {
        unit.process.survives_kill.store(true, Ordering::Release);
    }
    let mut settings = config(node.dir.path(), &node.key);
    let bound = Duration::from_millis(400);
    settings.timeouts.kill_exit = bound;
    let restarted =
        CloudHypervisorDriver::new(settings, std::sync::Arc::new(node.host.clone())).unwrap();
    let started = std::time::Instant::now();
    assert_eq!(restarted.reclaim_pool_leftovers().unwrap(), 0);
    let took = started.elapsed();
    assert!(took >= bound && took < bound * 2, "{took:?}");
    // Their directories stay, for the start after this one.
    assert_eq!(
        fs::read_dir(node.path("sys").join("vms")).unwrap().count(),
        3
    );
}

// ---- pause and resume

#[test]
fn pause_and_resume_answer_by_the_vms_state() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    node.driver.suspend(op(), &vm).unwrap();
    assert_eq!(vm.phase(), VmPhase::Suspended);
    node.driver.unsuspend(op(), &vm).unwrap();

    // A failed pause whose VM reports Paused counts as done.
    api.script("vm.pause", Reply::Status(500, "late".into()));
    api.with_state(|s| s.state = "Paused".to_string());
    node.driver.suspend(op(), &vm).unwrap();
    api.with_state(|s| s.state = "Running".to_string());

    // A failed pause whose VM reports running: still_running.
    api.script("vm.pause", Reply::Status(500, "vcpu".into()));
    let error = node.driver.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);

    // A pause that times out and a state that cannot be read: indeterminate.
    api.script("vm.pause", Reply::Hang(Duration::from_millis(600)));
    api.script("vm.info", Reply::Close);
    let error = node.driver.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);

    // A failed resume of a VM that stays paused: still_running.
    api.with_state(|s| s.state = "Paused".to_string());
    api.script("vm.resume", Reply::Status(500, "resume".into()));
    let error = node.driver.unsuspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);

    // A VMM that exited: gone.
    node.host.process(vm.pid()).process.crash();
    let error = node.driver.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Gone);
}

#[test]
fn a_frozen_cut_seals_the_root_between_a_suspend_and_an_unsuspend() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    node.driver.suspend(op(), &vm).unwrap();
    let cut = node.driver.cut_root(op(), &vm).unwrap();
    node.driver.unsuspend(op(), &vm).unwrap();
    assert_eq!(
        api.endpoints()[2..],
        ["vm.pause", "vm.local-cow-update", "vm.resume"]
    );
    let update = body(&api, "vm.local-cow-update");
    assert_eq!(update["switch"], true);
    assert_eq!(
        PathBuf::from(update["path"].as_str().unwrap()),
        cut.writer.as_path()
    );
    assert!(is_sealed(cut.sealed.as_path()).unwrap());
    assert!(!is_sealed(cut.writer.as_path()).unwrap());
    assert_eq!(
        fs::read_link(vm.run_dir().join("drive-1")).unwrap(),
        cut.writer.as_path()
    );
    assert_eq!(vm.phase(), VmPhase::Running);
}

/// A Linux guest with a writable data disk on a chain of its own beside the root's, over the
/// base name of a disk that keeps versions; and that drive's index.
fn with_versioned_disk(node: &Node) -> (VmDescription, usize) {
    node.make_writer();
    let dir = node.path("chain");
    let mut spec = linux_spec(&node.chain_dir()).unwrap();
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
        .description(spec.clone())
        .layout()
        .drives()
        .iter()
        .find(|slot| matches!(slot.role, agentrun_vmm_ir::DriveRole::DataDisk { .. }))
        .unwrap()
        .index;
    let base = node.path("data.img");
    File::create(&base).unwrap().set_len(1 << 26).unwrap();
    let writer = Drive::new(
        VmDir::at(&dir),
        u32::try_from(index).unwrap(),
        &node.path("setup-data-link"),
    )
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
    (node.description(spec), index)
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
    let (description, data) = with_versioned_disk(&node);
    let vm = node.create(&description).unwrap();
    let api = api(&node, &vm);
    let chain = fs::canonicalize(node.path("chain")).unwrap();
    // The data disk alone: one update of its drive, and no stop of the guest.
    let before = api.endpoints().len();
    let cuts = node
        .driver
        .cut_disks(op(), &vm, &[disk_cut(data, "v1.data.cow")])
        .unwrap();
    assert_eq!(api.endpoints()[before..], ["vm.local-cow-update"]);
    let update = body(&api, "vm.local-cow-update");
    assert_eq!(update["id"], format!("d{data}"));
    // A request that hangs in the host's disk holds the VMM no longer than that.
    assert_eq!(update["settle_ms"], 150);
    let [cut] = cuts.as_slice() else {
        panic!("one disk was asked for");
    };
    assert_eq!(cut.drive, data);
    assert_eq!(
        fs::canonicalize(cut.sealed.as_path()).unwrap(),
        chain.join("v1.data.cow")
    );
    assert!(is_sealed(cut.sealed.as_path()).unwrap());
    assert!(!is_sealed(cut.writer.as_path()).unwrap());
    assert_eq!(cut.size_bytes, 1 << 26);
    assert!(
        matches!(&cut.base, CutBase::File(base) if base.as_str().ends_with("/versioned.base")),
        "{:?}",
        cut.base
    );
    assert!(cut.takes_folds);

    // Two disks are cut under one stop of the vCPUs, which run again after the last cut.
    let before = api.endpoints().len();
    let both = node
        .driver
        .cut_disks(
            op(),
            &vm,
            &[disk_cut(1, "v2.root.cow"), disk_cut(data, "v2.data.cow")],
        )
        .unwrap();
    assert_eq!(
        api.endpoints()[before..],
        [
            "vm.pause-settled",
            "vm.local-cow-update",
            "vm.local-cow-update",
            "vm.resume"
        ]
    );
    assert_eq!(body(&api, "vm.pause-settled")["settle_ms"], 150);
    assert_eq!(
        both.iter().map(|cut| cut.drive).collect::<Vec<_>>(),
        [1, data]
    );
    assert!(
        matches!(&both[0].base, CutBase::File(base) if base.as_str().ends_with("/drive-0.base"))
    );
    assert_eq!(vm.phase(), VmPhase::Running);

    // A name that was used, a drive named twice, and a drive that is no chain are refused
    // before the VMM is asked for anything.
    let before = api.endpoints().len();
    for refused in [
        vec![disk_cut(1, "v3.root.cow"), disk_cut(data, "v1.data.cow")],
        vec![disk_cut(data, "v3.a.cow"), disk_cut(data, "v3.b.cow")],
        vec![disk_cut(1, "v3.root.cow"), disk_cut(0, "v3.tools.cow")],
    ] {
        let error = node.driver.cut_disks(op(), &vm, &refused).unwrap_err();
        assert_ne!(error.disposition(), Disposition::Indeterminate, "{error:?}");
    }
    assert_eq!(api.endpoints().len(), before);
    assert!(!chain.join("v3.root.cow").exists());
}

#[test]
fn a_disk_whose_request_hangs_keeps_its_writer_and_the_guest_runs() {
    let node = node();
    let (description, data) = with_versioned_disk(&node);
    let vm = node.create(&description).unwrap();
    let api = api(&node, &vm);
    let writer = fs::canonicalize(node.path("chain"))
        .unwrap()
        .join(format!("drive-{data}.cow"));
    api.script(
        "vm.local-cow-update",
        Reply::Status(500, "the drive still has requests after 150ms".into()),
    );
    let error = node
        .driver
        .cut_disks(op(), &vm, &[disk_cut(data, "w1.data.cow")])
        .unwrap_err();
    // Linux alone shows the files of another process: elsewhere the move stays in doubt.
    let told = match cfg!(target_os = "linux") {
        true => Disposition::NotApplied,
        false => Disposition::Indeterminate,
    };
    assert_eq!(error.disposition(), told, "{error:?}");
    assert_eq!(vm.phase(), VmPhase::Running);
    // The fake VMM is no process whose files can be read, so nobody can say which writer it
    // serves: the old writer is not sealed, and every file of the move is kept.
    assert!(!is_sealed(&writer).unwrap());
    assert!(node.path("chain").join("w1.data.cow").exists());
}

#[test]
fn a_guest_does_not_stand_still_for_two_disks_where_a_request_of_one_hangs() {
    let node = node();
    let (description, data) = with_versioned_disk(&node);
    let vm = node.create(&description).unwrap();
    let api = api(&node, &vm);
    let both = [disk_cut(1, "w1.root.cow"), disk_cut(data, "w1.data.cow")];
    let hangs = "the drive still has requests after 150ms";
    api.script("vm.pause-settled", Reply::Status(500, hangs.into()));
    let before = api.endpoints().len();
    let error = node.driver.cut_disks(op(), &vm, &both).unwrap_err();
    // The VMM says that the guest runs: no disk was cut, and nothing has to be run again.
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    assert!(format!("{error:?}").contains(hangs), "{error:?}");
    assert_eq!(api.endpoints()[before..], ["vm.pause-settled", "vm.info"]);
    assert_eq!(vm.phase(), VmPhase::Running);

    // Where the VMM does not say how the guest is, it is told to run.
    api.script("vm.pause-settled", Reply::Status(500, hangs.into()));
    api.script("vm.info", Reply::Close);
    let before = api.endpoints().len();
    let error = node.driver.cut_disks(op(), &vm, &both).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate, "{error:?}");
    assert_eq!(
        api.endpoints()[before..],
        ["vm.pause-settled", "vm.info", "vm.resume"]
    );

    // The names are as good as new.
    let cuts = node.driver.cut_disks(op(), &vm, &both).unwrap();
    assert_eq!(cuts.len(), 2);
}

#[test]
fn a_node_may_offer_its_linux_guests_a_flush() {
    let node = node_with(|config| config.guest_flush = true);
    let vm = node.create(&node.linux()).unwrap();
    let config = body(&api(&node, &vm), "vm.create");
    for disk in config["disks"].as_array().unwrap() {
        assert!(disk.get("no_guest_flush").is_none(), "{disk}");
    }
}

#[test]
fn reconnect_io_pings_the_vmm() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    node.driver.reconnect_io(op(), &vm).unwrap();
    assert_eq!(api(&node, &vm).calls("vmm.ping")[0].method, "GET");
    node.host.process(vm.pid()).process.crash();
    let error = node.driver.reconnect_io(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Gone);
}

// ---- kill and the exit watch

#[test]
fn a_kill_releases_the_vm_and_a_survivor_keeps_its_handle() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let run_dir = vm.run_dir().to_path_buf();
    let watch = node.driver.when_ended(&vm);
    let ended = node.driver.kill(op(), vm).unwrap();
    assert_eq!(ended.status, agentrun_vmm_driver::ExitStatus::KILLED);
    assert!(!ended.already_exited);
    assert!(!run_dir.exists());
    assert_eq!(
        watch.status(),
        Some(agentrun_vmm_driver::ExitStatus::KILLED)
    );

    let vm = node.create(&node.linux()).unwrap();
    let known = node.host.process(vm.pid());
    known.process.survives_kill.store(true, Ordering::Release);
    let back = node.driver.kill(op(), vm).unwrap_err();
    assert_eq!(back.disposition(), Disposition::StillRunning);
    let vm = back.vm.unwrap();
    known.process.survives_kill.store(false, Ordering::Release);
    known.process.crash();
    let ended = node.driver.kill(op(), vm).unwrap();
    assert!(ended.already_exited);
    // The leaf is retired to the keeper, whose passes remove it, one leaf a pass (the first
    // VM's went first).
    assert!(!known.leaf.removed.load(Ordering::Acquire));
    assert_eq!(node.driver.retired_leaves(), 2);
    while node.driver.retired_leaves() > 0 {
        assert!(node.driver.leaf_pass());
    }
    assert!(known.leaf.removed.load(Ordering::Acquire));
}

#[test]
fn a_kill_after_end_releases_the_vm_its_signal_ended() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let run_dir = vm.run_dir().to_path_buf();
    let known = node.host.process(vm.pid());
    node.driver.end(op(), &vm).unwrap();
    assert_eq!(
        node.driver.wait_ended(&vm, Duration::from_secs(1)),
        Some(agentrun_vmm_driver::ExitStatus::KILLED)
    );
    let ended = node.driver.kill(op(), vm).unwrap();
    assert_eq!(ended.status, agentrun_vmm_driver::ExitStatus::KILLED);
    assert!(ended.already_exited);
    assert!(!run_dir.exists());
    node.driver.leaf_pass();
    assert!(known.leaf.removed.load(Ordering::Acquire));
}

#[test]
fn hot_work_leaves_the_refill_the_cpus_it_does_not_use() {
    let node = node_with(|config| {
        config.pool = PoolConfig {
            low_watermark: 3,
            high_watermark: 4,
            refill_concurrency: 4,
            hot_grace: Duration::ZERO,
            ..PoolConfig::default()
        };
    });
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    // With one ready the stock is not empty, so the refill of the other two keeps to the CPUs that
    // one hot operation leaves.
    while node.driver.stock_ready() < 3 {
        assert!(node.driver.refill_once() > 0);
    }
    let _taken = [(); 2].map(|()| node.take_linux());
    assert_eq!(node.driver.stock_ready(), 1);
    let beside = cpus.saturating_sub(1).clamp(1, 2);
    node.driver.begin_hot_work();
    assert_eq!(node.driver.refill_once(), beside);
    node.driver.end_hot_work();
    // The parallel bound adapts to the builds' times, so the rest may take more than one pass.
    let mut rest = 0;
    for _ in 0..8 {
        rest += node.driver.refill_once();
        if node.driver.stock_ready() == 3 {
            break;
        }
    }
    assert_eq!(rest, 2 - beside);
    assert_eq!(node.driver.stock_ready(), 3);
}

#[test]
fn end_and_wait_ended_follow_the_exit() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    assert_eq!(node.driver.wait_ended(&vm, Duration::from_millis(10)), None);
    node.driver.end(op(), &vm).unwrap();
    assert_eq!(
        node.driver.wait_ended(&vm, Duration::from_secs(1)),
        Some(agentrun_vmm_driver::ExitStatus::KILLED)
    );
}

// ---- captures

#[test]
fn a_snapshot_pauses_captures_cuts_and_resumes() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    let dir = node.capture_dir("snap1");
    let capture = node
        .driver
        .snapshot(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap();
    assert_eq!(
        api.endpoints()[2..],
        [
            "vm.pause",
            "vm.snapshot",
            "vm.local-cow-update",
            "vm.written-pages",
            "vm.resume"
        ]
    );
    // A booted guest's image: a layer at offset 0 over a zero baseline, then the dirty log. The
    // VMM writes its files where its jail lets it make them, `capture/` of the VM's delta
    // directory; they move into the checkpoint.
    let staging = node.path("chain").join("capture");
    assert!(dir.join("config.json").is_file());
    assert!(dir.join("state.json").is_file());
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);
    assert_eq!(
        body(&api, "vm.snapshot"),
        json!({
            "destination_url": format!("file://{}", staging.display()),
            "memory_layer_offset": 0,
            "memory_zero_base": true,
            "memory_skip_zero": true,
        })
    );
    assert_eq!(api.calls("vm.snapshot")[0].fds.len(), 2);
    assert!(
        api.with_state(|s| s.skipped_zero),
        "a new image leaves its zero pages holes"
    );
    assert_eq!(
        body(&api, "vm.written-pages"),
        json!({"source": "dirty_log"})
    );
    assert_eq!(
        vm.manifest().written_pages,
        Some(agentrun_vmm_ir::WrittenPages::DirtyLog)
    );
    assert_eq!(capture.memory, MemoryForm::Image);
    // The image publishes as a memory chain: its layout is the saved ranges.
    let layout = node.driver.memory_image(&dir).unwrap().unwrap();
    assert_eq!(layout.regions, vec![(0, 2048 << 20)]);
    assert!(node.driver.memory_layers_layout(&dir).unwrap().is_none());
    let image = fs::read(dir.join("memory-ranges")).unwrap();
    assert_eq!(image.len() as u64, 2048 << 20);
    assert_eq!(image[0], 0xA5);
    let update = body(&api, "vm.local-cow-update");
    assert_eq!(update["id"], "d1");
    assert_eq!(update["switch"], true);
    let child = PathBuf::from(update["path"].as_str().unwrap());
    assert_eq!(child, node.path("chain").join("drive-0.1.cow"));
    // The sealed writer keeps the one name that its child knows it by; the drive's first name is
    // a link to the child.
    let sealed: Vec<PathBuf> = fs::read_dir(node.path("chain"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            name.ends_with(".cow") && !name.starts_with("drive-")
        })
        .collect();
    assert_eq!(sealed.len(), 1, "{sealed:?}");
    assert!(is_sealed(&sealed[0]).unwrap());
    assert_eq!(
        fs::canonicalize(node.path("chain").join("drive-0.cow")).unwrap(),
        fs::canonicalize(&child).unwrap()
    );
    assert_eq!(fs::read_link(vm.run_dir().join("drive-1")).unwrap(), child);
    assert_eq!(capture.form, CaptureForm::Resumes);
    assert_eq!(capture.disks.len(), 1);
    assert_eq!(capture.disks[0].fate, DiskFate::Cut);
    assert!(
        capture
            .files
            .iter()
            .any(|f| f.name == "sandbox-manifest.json")
    );
    assert!(capture.files.iter().any(|f| f.name == "memory-ranges"));
    let manifest = node.driver.describe_snapshot(&dir).unwrap().unwrap();
    assert_eq!(manifest.template, "t0a1b2c3/base:1");
    assert_eq!(manifest.format_key, node.driver.restore_format_key());
    node.driver.validate_snapshot(&dir).unwrap();
    assert_eq!(vm.phase(), VmPhase::Running);
}

#[test]
fn a_capture_that_fails_after_the_pause_resumes_the_guest() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    let dir = node.capture_dir("bad");
    api.script("vm.snapshot", Reply::Status(500, "disk full".into()));
    let request = CaptureRequest {
        dir: &dir,
        memory: MemoryForm::Image,
        discards: None,
        deadline: Instant::now() + Duration::from_secs(10),
    };
    let error = node.driver.snapshot(op(), &vm, request).unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert_eq!(api.endpoints().last().unwrap(), "vm.resume");
    assert!(!is_sealed(&node.path("chain").join("drive-0.cow")).unwrap());

    // The resume fails too and the VM stays paused: indeterminate.
    api.script("vm.snapshot", Reply::Status(500, "disk full".into()));
    api.script("vm.resume", Reply::Status(500, "stuck".into()));
    let error = node.driver.snapshot(op(), &vm, request).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);

    // A form the backend does not write is refused before the guest stops.
    let calls = api.requests().len();
    let error = node
        .driver
        .snapshot(
            op(),
            &vm,
            CaptureRequest {
                memory: MemoryForm::Diff,
                discards: None,
                ..request
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(api.requests().len(), calls);
}

#[test]
fn a_capture_refuses_what_its_vmm_left_in_the_staging_directory() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    // The VMM makes a link where its state belongs: the capture fails whole, still running,
    // and nothing it made stays in the checkpoint or the staging directory.
    let staging = node.path("chain").join("capture");
    api.with_state(|state| {
        state.snapshot_link = Some(("state.json".into(), "/etc/hostname".into()))
    });
    let dir = node.capture_dir("linked");
    let error = node
        .driver
        .snapshot(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert!(!dir.join("state.json").exists());
    assert!(!dir.join("config.json").exists());
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);
    assert_eq!(vm.phase(), VmPhase::Running);
}

#[test]
fn a_capture_into_a_staging_directory_seals_under_its_checkpoint_s_name() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let dir = node.capture_dir(".snap.tmp");
    snapshot_of(&node, &vm, ".snap.tmp", MemoryForm::Image);
    assert!(node.path("chain").join("snap.d0.cow").exists());
    assert!(!node.path("chain").join("capture.d0.cow").exists());
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("sandbox-manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["snapshot_dir"], "snap");
    // A directory no hold name derives from is refused before the guest stops: nothing is
    // sealed under a name no hold finds.
    let api = api(&node, &vm);
    let before = api.endpoints().len();
    let odd = node.capture_dir(".odd");
    let error = node
        .driver
        .snapshot(
            op(),
            &vm,
            CaptureRequest {
                dir: &odd,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(
        api.endpoints().len(),
        before,
        "nothing was asked of the VMM"
    );
    assert!(!node.path("chain").join("capture.d0.cow").exists());
    assert_eq!(fs::read_dir(&odd).unwrap().count(), 0);
}

/// Stands the writer of the guest's next memory layer in its chain directory, as the node does.
fn stand_memory_writer(node: &Node, size: u64) -> PathBuf {
    let chain = node.path("chain");
    File::create(chain.join("memory.base"))
        .unwrap()
        .set_len(size)
        .unwrap();
    Writer::create(
        &chain,
        "memory.cow",
        ParentKind::RawFile,
        "memory.base",
        size,
        WriterOptions {
            allocate_ahead: 0,
            ..WriterOptions::default()
        },
    )
    .unwrap();
    chain.join("memory.cow")
}

fn snapshot_of(
    node: &Node,
    vm: &ChVm,
    name: &str,
    memory: MemoryForm,
) -> agentrun_vmm_driver::Capture {
    let dir = node.capture_dir(name);
    node.driver
        .snapshot(
            op(),
            vm,
            CaptureRequest {
                dir: &dir,
                memory,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap()
}

#[test]
fn a_later_capture_writes_its_layer_into_the_memory_writer() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    snapshot_of(&node, &vm, "first", MemoryForm::Image);
    let writer = stand_memory_writer(&node, 2048 << 20);
    let capture = snapshot_of(&node, &vm, "second", MemoryForm::Layered);
    assert_eq!(capture.memory, MemoryForm::Layered);
    let offset = agentrun_cow::delta::payload_offset(2048 << 20);
    let dir = node.path("checkpoints").join("second");
    let staging = node.path("chain").join("capture");
    // The dirty log runs: the layer alone is lent, at the writer's payload offset.
    assert_eq!(
        body(&api, "vm.snapshot"),
        json!({
            "destination_url": format!("file://{}", staging.display()),
            "memory_layer_offset": offset,
        })
    );
    assert!(dir.join("state.json").is_file());
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);
    assert_eq!(api.calls("vm.snapshot")[1].fds.len(), 1);
    assert_eq!(
        api.calls("vm.written-pages").len(),
        1,
        "the log started once"
    );
    let mut page = [0u8; 1];
    std::os::unix::fs::FileExt::read_exact_at(&File::open(&writer).unwrap(), &mut page, offset)
        .unwrap();
    assert_eq!(page[0], 0xA5);
    assert!(!is_sealed(&writer).unwrap(), "the node seals the layer");
    assert!(!dir.join("memory-ranges").exists());
    let manifest: Value =
        serde_json::from_slice(&fs::read(dir.join("sandbox-manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["memory_form"], "layered");
    let layout = node.driver.memory_layers_layout(&dir).unwrap().unwrap();
    assert_eq!(layout.regions, vec![(0, 2048 << 20)]);
    assert!(node.driver.memory_image(&dir).unwrap().is_none());
    assert_eq!(manifest["node_local"], writer.display().to_string());
    assert_eq!(vm.phase(), VmPhase::Running);
}

#[test]
fn a_layer_of_a_guest_whose_log_did_not_start_is_taken_over_zero() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    api.script("vm.written-pages", Reply::Status(400, "refused".into()));
    snapshot_of(&node, &vm, "first", MemoryForm::Image);
    assert_eq!(vm.manifest().written_pages, None, "the record went back");
    stand_memory_writer(&node, 2048 << 20);
    let capture = snapshot_of(&node, &vm, "second", MemoryForm::Layered);
    assert_eq!(capture.memory, MemoryForm::Layered);
    let snapshot = api.calls("vm.snapshot").remove(1);
    assert_eq!(snapshot.body["memory_zero_base"], true);
    assert!(
        snapshot.body.get("memory_skip_zero").is_none(),
        "a layer's hole is the page beneath"
    );
    assert_eq!(snapshot.fds.len(), 2, "the layer, then the pagemap");
    assert_eq!(
        vm.manifest().written_pages,
        Some(agentrun_vmm_ir::WrittenPages::DirtyLog)
    );
}

#[test]
fn a_capture_with_no_writer_or_a_sealed_one_is_refused_before_the_pause() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    snapshot_of(&node, &vm, "first", MemoryForm::Image);
    let calls = api.requests().len();
    let dir = node.capture_dir("second");
    let request = CaptureRequest {
        dir: &dir,
        memory: MemoryForm::Layered,
        discards: None,
        deadline: Instant::now() + Duration::from_secs(10),
    };
    let error = node.driver.snapshot(op(), &vm, request).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    let writer = stand_memory_writer(&node, 2048 << 20);
    agentrun_chains::writer::seal(&writer).unwrap();
    let error = node.driver.snapshot(op(), &vm, request).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(api.requests().len(), calls);
    assert_eq!(vm.phase(), VmPhase::Running);
}

#[test]
fn a_failed_image_capture_leaves_no_image() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    api.script("vm.snapshot", Reply::Status(500, "disk full".into()));
    let dir = node.capture_dir("bad");
    let error = node
        .driver
        .snapshot(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert!(!dir.join("memory-ranges").exists());
    assert_eq!(vm.manifest().written_pages, None);
}

#[test]
fn a_held_capture_seals_in_place_and_resume_held_runs_it_on_a_child() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    let dir = node.capture_dir("held");
    let capture = node
        .driver
        .checkpoint_held(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap();
    assert_eq!(
        api.endpoints()[2..],
        ["vm.pause", "vm.snapshot", "vm.local-cow-update"]
    );
    assert_eq!(
        body(&api, "vm.local-cow-update"),
        json!({"id": "d1", "seal": true})
    );
    assert_eq!(capture.disks[0].fate, DiskFate::SealedInPlace);
    assert_eq!(vm.phase(), VmPhase::Held);
    assert!(is_sealed(&node.path("chain").join("drive-0.cow")).unwrap());

    node.driver.resume_held(op(), &vm, &capture).unwrap();
    let update = body(&api, "vm.local-cow-update");
    assert_eq!(update["switch"], true);
    assert_eq!(api.endpoints().last().unwrap(), "vm.resume");
    assert_eq!(vm.phase(), VmPhase::Running);
    assert!(!dir.exists(), "the checkpoint was removed");
}

#[test]
fn a_checkpoint_whose_vmm_dies_in_its_seal_is_sealed_by_the_node_and_stands() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    let known = node.host.process(vm.pid());
    api.script("vm.local-cow-update", Reply::Close);
    // The VMM dies as its seal goes unanswered, its writer left unsealed.
    let killer = {
        let api = api.clone();
        std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(10);
            while !api
                .endpoints()
                .iter()
                .any(|endpoint| endpoint == "vm.local-cow-update")
            {
                assert!(Instant::now() < until, "the seal was never asked");
                std::thread::sleep(Duration::from_millis(1));
            }
            known.process.crash();
        })
    };
    let dir = node.capture_dir("died");
    let captured = node
        .driver
        .checkpoint(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap();
    killer.join().unwrap();
    assert_eq!(captured.disks[0].fate, DiskFate::SealedInPlace);
    let writer = node.path("chain").join("drive-0.cow");
    assert!(is_sealed(&writer).unwrap(), "the node sealed the writer");
    assert_eq!(
        fs::metadata(&writer).unwrap().permissions().mode() & 0o777,
        0o440
    );
    assert!(
        dir.join(agentrun_vmm_cloud_hypervisor::restore::SANDBOX_MANIFEST_FILE)
            .exists(),
        "the checkpoint stands"
    );
    assert!(node.driver.kill(op(), vm).unwrap().already_exited);
}

#[test]
fn a_checkpoint_stops_its_vm_and_its_caller_ends_it() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let run_dir = vm.run_dir().to_path_buf();
    let known = node.host.process(vm.pid());
    let dir = node.capture_dir("end");
    let captured = node
        .driver
        .checkpoint(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap();
    assert_eq!(captured.form, CaptureForm::Ends);
    assert!(
        node.driver.wait_ended(&vm, Duration::ZERO).is_none(),
        "the VM is its caller's to end"
    );
    let ended = node.driver.kill(op(), vm).unwrap();
    assert_eq!(ended.status, agentrun_vmm_driver::ExitStatus::KILLED);
    assert!(!run_dir.exists());
    node.driver.leaf_pass();
    assert!(known.leaf.removed.load(Ordering::Acquire));
}

/// The capture of `vm` into `dir` that its caller ends the VM after, memory as an image.
fn checkpoint_into(
    node: &Node,
    vm: &ChVm,
    dir: &Path,
) -> agentrun_vmm_driver::Result<agentrun_vmm_driver::Capture> {
    let request = CaptureRequest {
        dir,
        memory: MemoryForm::Image,
        discards: None,
        deadline: Instant::now() + Duration::from_secs(10),
    };
    node.driver.checkpoint(op(), vm, request)
}

/// The writer that drive `drive` of the node's one VM stands on: the target of its name.
fn stands_on(node: &Node, drive: usize) -> PathBuf {
    fs::canonicalize(node.path("chain").join(format!("drive-{drive}.cow"))).unwrap()
}

#[test]
fn a_checkpoint_whose_second_seal_fails_runs_the_guest_on_writers_that_take_writes() {
    let node = node();
    let (description, data) = with_versioned_disk(&node);
    let vm = node.create(&description).unwrap();
    let api = api(&node, &vm);
    let root = stands_on(&node, 0);
    let before = api.endpoints().len();
    // The first drive is sealed; the second's seal finds no room for its map.
    api.script("vm.local-cow-update", Reply::Late(Duration::ZERO));
    api.script(
        "vm.local-cow-update",
        Reply::Status(500, "no space left on device".into()),
    );
    let dir = node.capture_dir("full");
    let error = checkpoint_into(&node, &vm, &dir).unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning, "{error}");
    assert_eq!(
        api.endpoints()[before..],
        [
            "vm.pause",
            "vm.snapshot",
            "vm.local-cow-update",
            "vm.local-cow-update",
            "vm.local-cow-update",
            "vm.resume"
        ]
    );
    // The last update moved the sealed drive to a writer over its seal; the other's stands.
    let update = body(&api, "vm.local-cow-update");
    assert_eq!(
        (&update["id"], &update["switch"]),
        (&json!("d1"), &json!(true))
    );
    assert_ne!(stands_on(&node, 0), root);
    for drive in [0, data] {
        assert!(
            !is_sealed(&stands_on(&node, drive)).unwrap(),
            "drive {drive}"
        );
    }
    assert_eq!(vm.phase(), VmPhase::Running);
    assert!(!dir.join("memory-ranges").exists());

    // The same VM is captured again once there is room.
    let again = node.capture_dir("again");
    checkpoint_into(&node, &vm, &again).unwrap();
    assert_eq!(vm.phase(), VmPhase::Held);
}

#[test]
fn a_guest_whose_drive_stays_on_its_seal_is_not_run_again() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    // The manifest cannot be written after the seal, and the move off the seal is refused.
    let dir = node.capture_dir("unmoved");
    fs::create_dir(dir.join(agentrun_vmm_cloud_hypervisor::restore::SANDBOX_MANIFEST_FILE))
        .unwrap();
    api.script("vm.local-cow-update", Reply::Late(Duration::ZERO));
    api.script(
        "vm.local-cow-update",
        Reply::Status(500, "the drive update failed".into()),
    );
    let error = checkpoint_into(&node, &vm, &dir).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate, "{error}");
    assert!(!api.endpoints().iter().any(|asked| asked == "vm.resume"));
}

#[test]
fn a_stop_for_the_disks_alone_seals_each_and_the_guest_can_run_again() {
    let node = node();
    let (description, data) = with_versioned_disk(&node);
    let vm = node.create(&description).unwrap();
    let api = api(&node, &vm);
    let before = api.endpoints().len();
    let dir = node.capture_dir("disks");
    node.driver.checkpoint_disks(op(), &vm, &dir).unwrap();
    assert_eq!(
        api.endpoints()[before..],
        ["vm.pause", "vm.local-cow-update", "vm.local-cow-update"]
    );
    assert_eq!(vm.phase(), VmPhase::Held);
    for drive in [0, data] {
        assert!(
            is_sealed(&stands_on(&node, drive)).unwrap(),
            "drive {drive}"
        );
    }
    let capture = agentrun_vmm_driver::Capture {
        form: CaptureForm::Ends,
        dir: dir.clone(),
        files: Vec::new(),
        memory: MemoryForm::Image,
        memory_bytes: 0,
        disks: Vec::new(),
        description,
        given_back: Vec::new(),
        drops_scratch: false,
    };
    node.driver.resume_held(op(), &vm, &capture).unwrap();
    for drive in [0, data] {
        assert!(
            !is_sealed(&stands_on(&node, drive)).unwrap(),
            "drive {drive}"
        );
    }
    assert_eq!(api.endpoints().last().unwrap(), "vm.resume");
    assert_eq!(vm.phase(), VmPhase::Running);
    assert!(!dir.exists());
}

#[test]
fn a_guest_that_a_dead_node_left_in_a_capture_runs_again() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    let dir = node.capture_dir("cut-short");
    checkpoint_into(&node, &vm, &dir).unwrap();
    let restarted = CloudHypervisorDriver::new(
        config(node.dir.path(), &node.key),
        std::sync::Arc::new(node.host.clone()),
    )
    .unwrap();
    let found = restarted.discover().unwrap();
    let adopted = restarted
        .adopt(&found.owned[0], &adoption_expectation())
        .unwrap();
    assert_eq!(adopted.phase(), VmPhase::Suspended);
    assert!(is_sealed(&stands_on(&node, 0)).unwrap());
    restarted.resume_stopped(op(), &adopted, &dir).unwrap();
    assert!(!is_sealed(&stands_on(&node, 0)).unwrap());
    assert_eq!(api.endpoints().last().unwrap(), "vm.resume");
    assert_eq!(adopted.phase(), VmPhase::Running);
    assert!(!dir.exists());
    // Asked again of a guest that runs, it changes nothing.
    let stands = stands_on(&node, 0);
    restarted.resume_stopped(op(), &adopted, &dir).unwrap();
    assert_eq!(stands_on(&node, 0), stands);
    assert_eq!(adopted.phase(), VmPhase::Running);
}

// ---- restore

fn checkpoint_of(node: &Node) -> PathBuf {
    checkpoint_of_guest(node, &node.linux())
}

fn checkpoint_of_guest(node: &Node, description: &VmDescription) -> PathBuf {
    let vm = node.create(description).unwrap();
    let dir = node.capture_dir("base");
    node.driver
        .checkpoint(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap();
    node.driver.kill(op(), vm).unwrap();
    dir
}

/// A Windows guest reads its time from a page that the VMM fills: a counter that goes on from the
/// capture would hold its clock back by the time the checkpoint lay stored.
#[test]
fn a_restored_windows_guest_s_counter_takes_the_stored_time_with_it() {
    let node = node_with(|config| {
        let firmware = config.netns_path.with_file_name("firmware.fd");
        fs::write(&firmware, b"firmware").unwrap();
        config.firmware = Some(firmware);
    });
    node.make_writer();
    let mut spec = macos_spec(&node.chain_dir()).unwrap();
    spec.runtime.os = GuestOs::Windows;
    let description = node.description(spec);
    let checkpoint = checkpoint_of_guest(&node, &description);
    let claim = node.claim();
    let memory = checkpoint.join("memory-ranges");
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim, NetworkAttachment::None),
                checkpoint: &checkpoint,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let restore = api(&node, &vm).calls("vm.restore").remove(0);
    // The VMM's own rule, which nothing is said of.
    assert_eq!(restore.body.get("clock_continues"), None);
}

#[test]
fn a_restore_stages_the_checkpoint_and_lends_its_descriptors() {
    let node = node();
    let checkpoint = checkpoint_of(&node);
    let description = node.linux();
    let claim = node.claim();
    let memory = checkpoint.join("memory-ranges");
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim, NetworkAttachment::None),
                checkpoint: &checkpoint,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let api = api(&node, &vm);
    assert_eq!(api.endpoints(), vec!["vm.restore"]);
    let restore = api.calls("vm.restore").remove(0);
    let body = &restore.body;
    let staged = node.path("chain").join("restore");
    assert_eq!(body["source_url"], format!("file://{}", staged.display()));
    assert_eq!(body["memory_restore_mode"], "CopyOnWrite");
    assert_eq!(body["resume"], false);
    assert_eq!(body["memory_chained"], true);
    assert_eq!(body["pagemap"], true);
    assert_eq!(body["irq_routes_at_once"], true);
    assert_eq!(body["clock_continues"], true);
    assert!(body["memory_runs"].is_array());
    assert_eq!(restore.fds.len(), 1, "the pagemap is the one descriptor");
    assert!(
        !staged.exists(),
        "the staging is removed once the restore answered"
    );
    // The configuration the VMM read is this VM's.
    let config = api.with_state(|s| s.config.clone());
    assert_eq!(config["fs"], json!([]));
    assert_eq!(
        config["vsock"]["socket"],
        vm.run_dir()
            .join("vmm")
            .join("vsock.sock")
            .display()
            .to_string()
    );
    assert_eq!(
        config["disks"][1]["path"],
        vm.run_dir().join("drive-1").display().to_string()
    );
    assert_eq!(vm.phase(), VmPhase::Restored);
    node.driver.resume_restored(op(), &vm).unwrap();
    assert_eq!(api.endpoints().last().unwrap(), "vm.resume");
    let manifest = vm.manifest();
    assert_eq!(
        manifest.written_pages,
        Some(agentrun_vmm_ir::WrittenPages::Pagemap)
    );
}

#[test]
fn a_restore_of_a_base_with_no_layer_maps_it_as_an_image() {
    let node = node();
    let checkpoint = checkpoint_of(&node);
    let description = node.linux();
    let claim = node.claim();
    let base = checkpoint.join("memory-ranges");
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim, NetworkAttachment::None),
                checkpoint: &checkpoint,
                memory: MemorySource::Layers {
                    base: &base,
                    layers: &[],
                    runs: None,
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let api = api(&node, &vm);
    let restore = api.calls("vm.restore").remove(0);
    assert!(restore.body["memory_runs"].is_array());
    assert!(restore.body.get("memory_layers").is_none_or(Value::is_null));
    assert_eq!(restore.fds.len(), 1, "the pagemap alone");
    assert!(matches!(
        vm.manifest().memory,
        agentrun_vmm_ir::MemoryState::Layered { .. }
    ));
}

#[test]
fn a_restore_of_layers_lends_the_run_table_and_the_layers() {
    let node = node();
    let checkpoint = checkpoint_of(&node);
    // A fresh root writer, as the node lays out for the restore.
    fs::remove_file(node.path("chain").join("drive-0.cow")).unwrap();
    node.make_writer();
    let description = node.linux();
    let claim = node.claim();
    let base = checkpoint.join("memory-ranges");
    let layer = node.path("layer.cow");
    fs::write(&layer, b"").unwrap();
    let runs = node.path("layer.runs");
    let table = agentrun_cow::RunTable {
        layers: 1,
        file_size: 2048 << 20,
        runs: Vec::new(),
    };
    fs::write(&runs, table.encode().unwrap()).unwrap();
    let layers = [layer.clone()];
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim, NetworkAttachment::None),
                checkpoint: &checkpoint,
                memory: MemorySource::Layers {
                    base: &base,
                    layers: &layers,
                    runs: Some(&runs),
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let api = api(&node, &vm);
    let restore = api.calls("vm.restore").remove(0);
    assert_eq!(restore.body["memory_layers"], 1);
    // The base below the layer is told as an image's is.
    assert!(restore.body["memory_runs"].is_array());
    assert_eq!(
        restore.fds.len(),
        3,
        "the run table, the layer, the pagemap"
    );
    let manifest = vm.manifest();
    assert_eq!(
        manifest.written_pages,
        Some(agentrun_vmm_ir::WrittenPages::Pagemap)
    );
    // Its first capture that runs on takes the pagemap's pages, then starts the dirty log.
    node.driver.resume_restored(op(), &vm).unwrap();
    stand_memory_writer(&node, 2048 << 20);
    let capture = snapshot_of(&node, &vm, "after", MemoryForm::Layered);
    assert_eq!(capture.memory, MemoryForm::Layered);
    let snapshot = api.calls("vm.snapshot").remove(0);
    assert!(snapshot.body.get("memory_zero_base").is_none());
    assert_eq!(snapshot.fds.len(), 1);
    assert_eq!(api.calls("vm.written-pages").len(), 1);
    assert_eq!(
        vm.manifest().written_pages,
        Some(agentrun_vmm_ir::WrittenPages::DirtyLog)
    );
}

#[test]
fn a_restore_in_a_burst_is_advised_random_and_later_normal() {
    let node = node_with(|config| config.burst_restores_at = 1);
    let checkpoint = checkpoint_of(&node);
    let description = node.linux();
    let claim = node.claim();
    let memory = checkpoint.join("memory-ranges");
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim, NetworkAttachment::None),
                checkpoint: &checkpoint,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Copy,
            },
        )
        .unwrap();
    let api = api(&node, &vm);
    assert_eq!(api.endpoints(), vec!["vm.memory-read-advice", "vm.restore"]);
    assert_eq!(
        body(&api, "vm.memory-read-advice"),
        json!({"advice": "random"})
    );
    let restore = body(&api, "vm.restore");
    assert_eq!(restore["memory_restore_mode"], "Copy");
    assert!(restore.get("pagemap").is_none());
    assert!(restore.get("memory_runs").is_none());
    node.driver.guest_answered(&vm);
    let normal = node.driver.read_advice().normal();
    normal.pass(Instant::now());
    assert_eq!(
        api.calls("vm.memory-read-advice").len(),
        1,
        "not before 30 s"
    );
    normal.pass(Instant::now() + Duration::from_secs(31));
    assert_eq!(
        body(&api, "vm.memory-read-advice"),
        json!({"advice": "normal"})
    );
}

#[test]
fn a_restore_refuses_a_checkpoint_of_another_shape_before_any_vmm() {
    let node = node();
    let checkpoint = checkpoint_of(&node);
    let spawned = node.host.processes.lock().len();
    node.make_writer();
    let mut spec = linux_spec(&node.chain_dir()).unwrap();
    spec.disk_atime = agentrun_vmm_ir::DiskAtime::Relatime;
    let description = node.description(spec);
    let claim = node.claim();
    let memory = checkpoint.join("memory-ranges");
    let error = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim, NetworkAttachment::None),
                checkpoint: &checkpoint,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(
        error.to_string().contains("disk_atime") || format!("{error:?}").contains("disk_atime")
    );
    assert_eq!(node.host.processes.lock().len(), spawned);
}

#[test]
fn a_failed_restore_is_ended_and_its_staging_removed() {
    let node = node();
    let checkpoint = checkpoint_of(&node);
    assert_eq!(node.driver.refill_once(), 1);
    let (id, description) = node.take_linux();
    node.host
        .last()
        .process
        .api
        .script("vm.restore", Reply::Status(400, "unknown field".into()));
    let claim = node.claim();
    let memory = checkpoint.join("memory-ranges");
    let error = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: StartRequest {
                    process: Some(id),
                    ..start(&description, &claim, NetworkAttachment::None)
                },
                checkpoint: &checkpoint,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(!node.own_dir(id).join("restore").exists());
    assert!(node.host.last().process.exit().status().is_some());
}

// ---- resize

#[test]
fn a_memory_grow_raises_the_limit_plugs_and_records_the_size() {
    let node = node_with(|config| config.proofs = agentrun_vmm_ir::HostProofs::ALL);
    node.make_writer();
    let description = node.description(resizable_spec(&node.chain_dir()).unwrap());
    let vm = node.create(&description).unwrap();
    let api = api(&node, &vm);
    let target = Size::new(3, 3072).unwrap();
    let limits = SandboxLimits::new(
        Some(TokenRate::new(Some(1 << 20), Some(100), 2).unwrap()),
        None,
    );
    let resized = node
        .driver
        .resize(
            op(),
            &vm,
            ResizeRequest {
                target,
                deadline: Instant::now() + Duration::from_secs(2),
                limits: Some(limits),
            },
        )
        .unwrap();
    assert_eq!(resized.reached, target);
    assert_eq!(
        body(&api, "vm.resize"),
        json!({"desired_ram": 3072u64 << 20})
    );
    assert_eq!(
        body(&api, "vm.rate-limit"),
        json!({"id": "d1", "rate_limiter_config": {
            "bandwidth": {"size": 2u64 << 20, "refill_time": 2000},
            "ops": {"size": 200, "refill_time": 2000}}})
    );
    let writes = node.host.process(vm.pid()).leaf.writes.lock().clone();
    assert!(
        writes.contains(&"vcpus.cpu.max=3".to_string()),
        "{writes:?}"
    );
    assert!(
        writes.iter().any(|w| w == "share=Weight(300)"),
        "{writes:?}"
    );
    assert_eq!(vm.description().spec().size, target);
    let manifest: Value =
        serde_json::from_slice(&fs::read(vm.run_dir().join(OWNER_MANIFEST_FILE)).unwrap()).unwrap();
    assert_eq!(manifest["spec"]["size"]["mem_mib"], 3072);
}

#[test]
fn a_grow_the_guest_never_plugs_is_indeterminate_and_a_shrink_answers_what_it_kept() {
    let node = node_with(|config| config.proofs = agentrun_vmm_ir::HostProofs::ALL);
    node.make_writer();
    let description = node.description(resizable_spec(&node.chain_dir()).unwrap());
    let vm = node.create(&description).unwrap();
    let api = api(&node, &vm);
    api.with_state(|s| s.plugs = false);
    let error = node
        .driver
        .resize(
            op(),
            &vm,
            ResizeRequest {
                target: Size::new(2, 4096).unwrap(),
                deadline: Instant::now() + Duration::from_millis(100),
                limits: None,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);

    api.with_state(|s| {
        s.plugs = true;
        s.actual_memory = 4096 << 20;
        s.unplug_floor = Some(3000 << 20);
    });
    let mut spec = vm.description().into_spec();
    spec.size = Size::new(2, 4096).unwrap();
    // The record says 2 GiB still: a shrink from 4 GiB is a rerun at the larger size.
    let vm2 = node.create(&node.description(spec)).unwrap();
    let api2 = api_of(&node, &vm2);
    api2.with_state(|s| s.unplug_floor = Some(3000 << 20));
    let resized = node
        .driver
        .resize(
            op(),
            &vm2,
            ResizeRequest {
                target: Size::new(2, 2048).unwrap(),
                deadline: Instant::now() + Duration::from_secs(2),
                limits: None,
            },
        )
        .unwrap();
    assert_eq!(resized.reached, Size::new(2, 3072).unwrap());
    assert_eq!(
        body(&api2, "vm.resize"),
        json!({"desired_ram": 3072u64 << 20})
    );
}

fn api_of(node: &Node, vm: &ChVm) -> support::FakeApi {
    api(node, vm)
}

#[test]
fn a_fixed_vm_refuses_a_resize_before_anything_moves() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let calls = api(&node, &vm).requests().len();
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
    assert_eq!(api(&node, &vm).requests().len(), calls);
}

// ---- filesystems and the balloon

#[test]
fn filesystems_attach_and_detach() {
    let node = node();
    node.make_writer();
    let (work, _work) = node.socket("work.sock");
    let mut spec = linux_spec(&node.chain_dir()).unwrap();
    spec.filesystems = vec![FsAttachment {
        tag: "work".to_string(),
        socket: HostPath::from_path(&work).unwrap(),
        num_queues: 1,
        queue_size: 1024,
    }];
    let vm = node.create(&node.description(spec)).unwrap();
    let api = api(&node, &vm);
    let config = body(&api, "vm.create");
    assert_eq!(config["memory"]["shared"], true);
    assert_eq!(config["fs"][0]["tag"], "work");
    assert_eq!(config["fs"][0]["id"], "fs-work");

    let (socket, _data) = node.socket("data.sock");
    let owner = EndpointOwner::from_path("data", EndpointKind::Socket, &socket).unwrap();
    let fs_device = FsAttachment {
        tag: "data".to_string(),
        socket: HostPath::from_path(&socket).unwrap(),
        num_queues: 1,
        queue_size: 512,
    };
    let epoch = agentrun_identity::ProcessEpoch::new_v7();
    node.driver
        .attach_fs(op(), &vm, &fs_device, owner.lend(epoch).unwrap())
        .unwrap();
    assert_eq!(
        body(&api, "vm.add-fs"),
        json!({"id": "fs-data", "tag": "data", "socket": socket.display().to_string(),
               "num_queues": 1, "queue_size": 512})
    );
    assert_eq!(vm.manifest().attached_fs.len(), 2);
    node.driver.detach_fs(op(), &vm, "data").unwrap();
    assert_eq!(body(&api, "vm.remove-device"), json!({"id": "fs-data"}));
    assert_eq!(api.endpoints().last().unwrap(), "vm.info");
    assert_eq!(vm.manifest().attached_fs.len(), 1);
    // A device already gone: the 404 counts as done.
    node.driver.detach_fs(op(), &vm, "data").unwrap();
    // An add the VMM refuses changed nothing.
    api.script("vm.add-fs", Reply::Status(400, "bad tag".into()));
    let error = node
        .driver
        .attach_fs(op(), &vm, &fs_device, owner.lend(epoch).unwrap())
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    // One with no answer is indeterminate.
    api.script("vm.add-fs", Reply::Close);
    let error = node
        .driver
        .attach_fs(op(), &vm, &fs_device, owner.lend(epoch).unwrap())
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
}

#[test]
fn a_guest_with_a_filesystem_is_restored_by_a_copy_and_its_device_added_after() {
    use std::os::unix::fs::PermissionsExt;
    let node = node();
    node.make_writer();
    let (work, _work) = node.socket("work.sock");
    let mut spec = linux_spec(&node.chain_dir()).unwrap();
    spec.filesystems = vec![FsAttachment {
        tag: "work".to_string(),
        socket: HostPath::from_path(&work).unwrap(),
        num_queues: 1,
        queue_size: 1024,
    }];
    let description = node.description(spec);
    let vm = node.create(&description).unwrap();
    let dir = node.capture_dir("shared");
    node.driver
        .checkpoint(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap();
    node.driver.kill(op(), vm).unwrap();
    let memory = dir.join("memory-ranges");
    let claim = node.claim();
    // Copy-on-write was asked: a shared memory is restored by a copy all the same.
    let vm = node
        .driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim, NetworkAttachment::None),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &memory,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
    let api = api(&node, &vm);
    let restore = api.calls("vm.restore").remove(0);
    assert_eq!(restore.body["memory_restore_mode"], "Copy");
    assert!(restore.fds.is_empty(), "no pagemap is lent");
    let added = api.calls("vm.add-fs");
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].body["tag"], "work");
    // The checkpoint's own memory file was staged and shared with the VMMs' group.
    let mode = fs::metadata(&memory).unwrap().permissions().mode();
    assert_ne!(
        mode & 0o040,
        0,
        "the memory file is group-readable: {mode:o}"
    );

    // The node's attach of the device the restore added adds nothing.
    let owner = EndpointOwner::from_path("work", EndpointKind::Socket, &work).unwrap();
    let epoch = agentrun_identity::ProcessEpoch::new_v7();
    node.driver
        .attach_fs(
            op(),
            &vm,
            &description.spec().filesystems[0],
            owner.lend(epoch).unwrap(),
        )
        .unwrap();
    assert_eq!(api.calls("vm.add-fs").len(), 1);
    // The same tag over another socket is refused.
    let (other, _other) = node.socket("other.sock");
    let owner = EndpointOwner::from_path("other", EndpointKind::Socket, &other).unwrap();
    let error = node
        .driver
        .attach_fs(
            op(),
            &vm,
            &FsAttachment {
                socket: HostPath::from_path(&other).unwrap(),
                ..description.spec().filesystems[0].clone()
            },
            owner.lend(epoch).unwrap(),
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(error.to_string().contains("another socket"), "{error}");
    assert_eq!(api.calls("vm.add-fs").len(), 1);
}

#[test]
fn a_vm_with_private_memory_refuses_a_filesystem() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let (socket, _x) = node.socket("x.sock");
    let owner = EndpointOwner::from_path("x", EndpointKind::Socket, &socket).unwrap();
    let error = node
        .driver
        .attach_fs(
            op(),
            &vm,
            &FsAttachment {
                tag: "x".to_string(),
                socket: HostPath::from_path(&socket).unwrap(),
                num_queues: 1,
                queue_size: 512,
            },
            owner
                .lend(agentrun_identity::ProcessEpoch::new_v7())
                .unwrap(),
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
}

#[test]
fn the_balloon_is_a_resize_of_its_size() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    node.driver
        .balloon(
            op(),
            &vm,
            agentrun_vmm_driver::BalloonRequest { target_mib: 256 },
        )
        .unwrap();
    assert_eq!(
        body(&api(&node, &vm), "vm.resize"),
        json!({"desired_balloon": 256u64 << 20})
    );
}

fn shed(within: Duration) -> agentrun_vmm_driver::ShedRequest {
    agentrun_vmm_driver::ShedRequest {
        deadline: Instant::now() + within,
    }
}

#[test]
fn a_shed_waits_on_the_anonymous_memory_and_sends_the_vmm_nothing() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let before = api(&node, &vm).endpoints().len();
    let started = Instant::now();
    // The fake leaf's anonymous memory never moves, but it holds only after 5 s: a shorter
    // deadline ends the wait.
    let error = node
        .driver
        .shed(op(), &vm, shed(Duration::from_millis(120)))
        .unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(120));
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(api(&node, &vm).endpoints().len(), before);
}

#[test]
fn a_shed_of_a_vm_whose_balloon_reports_nothing_is_refused() {
    let node = node();
    node.make_writer();
    let mut spec = linux_spec(&node.chain_dir()).unwrap();
    spec.free_page_hinting = false;
    let vm = node.create(&node.description(spec)).unwrap();
    let started = Instant::now();
    let error = node
        .driver
        .shed(op(), &vm, shed(Duration::from_secs(5)))
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(matches!(error, DriverError::Unsupported { .. }), "{error}");
}

// ---- rounds

#[test]
fn a_round_copies_the_set_from_the_vmm_and_gives_it_back() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    api.with_state(|s| {
        s.round_runs = vec![(0, 8192), (12288, 4096)];
        s.round_ranges = json!([
            {"gpa": 0, "length": 8192, "host": 0x7000_0000u64},
            {"gpa": 0x1_0000_0000u64, "length": 8192, "host": 0x9000_0000u64}
        ]);
    });
    let dir = node.capture_dir("rounds");
    let round = node
        .driver
        .take_round(
            op(),
            &vm,
            RoundRequest {
                dir: &dir,
                deadline: Instant::now() + Duration::from_secs(5),
            },
        )
        .unwrap();
    assert_eq!(round.number, 1);
    assert_eq!(round.pages, 3);
    let take = api.calls("vm.memory-round").remove(0);
    assert_eq!(take.body, json!({"verb": "take", "memory_zero_base": true}));
    assert_eq!(
        take.fds.len(),
        2,
        "a cold guest's first round lends the set and the pagemap"
    );
    let memory = fs::read(dir.join("round.memory")).unwrap();
    // The image's length: the saved ranges end to end.
    assert_eq!(memory.len(), 16384);
    // What the copy wrote, by the runs of the set.
    assert_eq!(
        agentrun_chains::round_owned::read_owned(&dir).unwrap(),
        Some(vec![0..8192, 12288..16384])
    );
    // The run at 12288 lies in the second range: host 0x9000_0000 + 4096.
    let expected = 0xA5u8 ^ (((0x9000_0000u64 + 4096) as usize) as u8 & 0x0f);
    assert_eq!(memory[12288], expected);
    assert_eq!(vm.rounds().held().len(), 1);
    // The set lives in the VM's journal, which outlives the round's own directory.
    let journal = vm.run_dir().join("rounds");
    let set_path = journal.join("00000001.set");
    assert_eq!(vm.rounds().held(), std::slice::from_ref(&set_path));
    assert_eq!(
        fs::metadata(&journal).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&set_path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(
        fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .all(|entry| !entry.file_name().to_string_lossy().ends_with(".set")),
        "no set in the round's directory"
    );
    let set = support::identity_of(&set_path);
    node.driver.give_back_rounds(op(), &vm).unwrap();
    let give = api.calls("vm.memory-round").remove(1);
    assert_eq!(give.body, json!({"verb": "give_back"}));
    assert_eq!(give.fds, vec![set]);
    assert_eq!(
        api.with_state(|s| s.given_back.clone())
            .iter()
            .map(|set| runs_of(set))
            .collect::<Vec<_>>(),
        vec![vec![(0, 8192), (12288, 4096)]]
    );
    assert!(!set_path.exists());
    assert!(vm.rounds().held().is_empty());
    assert!(node.driver.takes_rounds(&vm));
}

/// The saved ranges of the 2 GiB guest's snapshot, as a round answers them.
fn whole_ranges() -> Value {
    json!([{"gpa": 0, "length": 2048u64 << 20, "host": 0x7000_0000u64}])
}

/// A running guest that took one round over its zero baseline, whose set held `0..8192`; the
/// round's directory.
fn after_one_round(node: &Node, vm: &ChVm) -> PathBuf {
    let api = api(node, vm);
    api.with_state(|s| {
        s.round_runs = vec![(0, 8192)];
        s.round_ranges = whole_ranges();
    });
    let dir = node.capture_dir(".held.rounds/0001");
    node.driver
        .take_round(
            op(),
            vm,
            RoundRequest {
                dir: &dir,
                deadline: Instant::now() + Duration::from_secs(5),
            },
        )
        .unwrap();
    dir
}

fn held_capture(node: &Node, vm: &ChVm, dir: &Path) -> agentrun_vmm_driver::Capture {
    node.driver
        .checkpoint_held(
            op(),
            vm,
            CaptureRequest {
                dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap()
}

fn page_of(path: &Path, offset: u64) -> Vec<u8> {
    let mut page = vec![0u8; 4096];
    std::os::unix::fs::FileExt::read_exact_at(&File::open(path).unwrap(), &mut page, offset)
        .unwrap();
    page
}

/// The runs of a set's bytes, `(offset, length)`.
fn runs_of(set: &[u8]) -> Vec<(u64, u64)> {
    set.chunks_exact(16)
        .map(|pair| {
            let word = |bytes: &[u8]| u64::from_le_bytes(bytes.try_into().unwrap());
            (word(&pair[..8]), word(&pair[8..]))
        })
        .collect()
}

fn covers(runs: &[(u64, u64)], page: u64) -> bool {
    runs.iter()
        .any(|(offset, length)| *offset <= page && page + 4096 <= offset + length)
}

#[test]
fn a_held_capture_after_rounds_is_their_rest_in_a_diff_over_them() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    let round_dir = after_one_round(&node, &vm);
    // With the guest stopped the last set holds the page at 16384; the VMM's own capture adds
    // the page at 0, which its log took after that set.
    api.with_state(|s| s.round_runs = vec![(16384, 4096)]);
    let before = api.endpoints().len();
    let dir = node.capture_dir("held");
    let capture = held_capture(&node, &vm, &dir);
    assert_eq!(
        api.endpoints()[before..],
        [
            "vm.pause",
            "vm.memory-round",
            "vm.snapshot",
            "vm.local-cow-update"
        ]
    );
    let take = api.calls("vm.memory-round").remove(1);
    assert_eq!(
        take.body,
        json!({"verb": "take"}),
        "the log runs: no pagemap"
    );
    assert_eq!(take.fds.len(), 1);
    // The diff is lent at offset 0 with no baseline: the VMM adds only what it logged.
    let diff = dir.join("memory-ranges");
    let snapshot = api.calls("vm.snapshot").remove(0);
    assert_eq!(
        snapshot.body,
        json!({
            "destination_url": format!("file://{}", node.path("chain").join("capture").display()),
            "memory_layer_offset": 0,
        })
    );
    assert_eq!(snapshot.fds, vec![support::identity_of(&diff)]);
    assert!(api.calls("vm.written-pages").is_empty());
    assert_eq!(capture.memory, MemoryForm::Diff);
    assert_eq!(vm.phase(), VmPhase::Held);
    // The file holds the last set's pages and the VMM's, each at its image offset, and nothing
    // of the rounds before.
    assert_eq!(fs::metadata(&diff).unwrap().len(), 2048 << 20);
    let expected = 0xA5u8 ^ (((0x7000_0000u64 + 16384) as usize) as u8 & 0x0f);
    assert_eq!(page_of(&diff, 16384)[0], expected);
    assert_eq!(page_of(&diff, 0), vec![0xA5; 4096]);
    assert_eq!(page_of(&diff, 8192), vec![0; 4096]);
    // No owned runs name only the set: the encode reads the file's data runs, the VMM's pages
    // among them.
    assert!(!dir.join("round.owned").exists());
    assert!(round_dir.join("round.owned").exists());
    // The manifest says diff over the one round taken before the stop.
    let manifest: Value =
        serde_json::from_slice(&fs::read(dir.join("sandbox-manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["memory_form"], "diff");
    assert_eq!(manifest["rounds"], 1);
    let layout = node.driver.memory_diff_layout(&dir).unwrap().unwrap();
    assert_eq!(layout.image, "memory-ranges");
    assert_eq!(layout.state, "state.json");
    assert_eq!(layout.regions, vec![(0, 2048 << 20)]);
    assert!(node.driver.memory_image(&dir).unwrap().is_none());
    assert!(node.driver.memory_layers_layout(&dir).unwrap().is_none());
    // The rounds' sets and the last one stay in the journal for a rollback; the node removes
    // the rounds' own directory.
    assert_eq!(vm.rounds().held().len(), 2);
    fs::remove_dir_all(&round_dir).unwrap();

    // A rollback gives back every round's set and the diff's data runs as one more, while the
    // guest is stopped, and runs it.
    node.driver.resume_held(op(), &vm, &capture).unwrap();
    let given = api.with_state(|s| s.given_back.clone());
    assert_eq!(given.len(), 3);
    assert_eq!(runs_of(&given[0]), vec![(0, 8192)]);
    assert_eq!(runs_of(&given[1]), vec![(16384, 4096)]);
    let diff_runs = runs_of(&given[2]);
    assert!(
        covers(&diff_runs, 0) && covers(&diff_runs, 16384),
        "{diff_runs:?}"
    );
    assert!(vm.rounds().held().is_empty());
    assert_eq!(
        fs::read_dir(vm.run_dir().join("rounds")).unwrap().count(),
        0
    );
    assert_eq!(api.endpoints().last().unwrap(), "vm.resume");
    assert_eq!(vm.phase(), VmPhase::Running);
    assert!(!dir.exists());

    // A capture after the rollback holds no rounds: its memory is what the node asked.
    let after = snapshot_of(&node, &vm, "after", MemoryForm::Image);
    assert_eq!(after.memory, MemoryForm::Image);
}

#[test]
fn a_diff_whose_chain_was_laid_out_whole_into_its_file_is_an_image_from_then_on() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    snapshot_of(&node, &vm, "laid-whole", MemoryForm::Image);
    let dir = node.capture_dir("laid-whole");
    // The capture as a diff's closure arrives: its file the size of the guest's memory.
    let path = dir.join("sandbox-manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest["memory_form"] = json!("diff");
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(node.driver.memory_diff_layout(&dir).unwrap().is_some());
    assert!(node.driver.memory_image(&dir).unwrap().is_none());
    node.driver.memory_laid_whole(op(), &dir).unwrap();
    let manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(manifest["memory_form"], "image");
    assert!(node.driver.memory_diff_layout(&dir).unwrap().is_none());
    assert!(node.driver.memory_image(&dir).unwrap().is_some());
    // An image, or a checkpoint of no Cloud Hypervisor, is no diff to lay out.
    for dir in [dir, node.capture_dir("none")] {
        let error = node.driver.memory_laid_whole(op(), &dir).unwrap_err();
        assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    }
}

#[test]
fn a_failed_capture_after_rounds_gives_them_back_and_leaves_no_diff() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    after_one_round(&node, &vm);
    api.with_state(|s| s.round_runs = vec![(16384, 4096)]);
    // The answer is lost: the VMM may have taken pages out of its log into the diff.
    api.script("vm.snapshot", Reply::Status(500, "disk full".into()));
    let dir = node.capture_dir("held");
    let error = node
        .driver
        .checkpoint_held(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert_eq!(vm.phase(), VmPhase::Running);
    assert!(!dir.join("memory-ranges").exists());
    // No capture stands on the rounds: the diff's pages, the round's set and the last set went
    // back, the guest's next rounds start over the same chain.
    let given = api.with_state(|s| s.given_back.clone());
    assert_eq!(given.len(), 3);
    assert_eq!(runs_of(&given[0]), vec![(0, 8192)]);
    assert_eq!(runs_of(&given[1]), vec![(16384, 4096)]);
    assert!(covers(&runs_of(&given[2]), 16384));
    assert!(vm.rounds().held().is_empty());

    // A last set the VMM refuses fails the stop before the snapshot is asked.
    after_one_round(&node, &vm);
    api.script("vm.memory-round", Reply::Status(400, "refused".into()));
    let before = api.calls("vm.snapshot").len();
    let error = node
        .driver
        .checkpoint_held(
            op(),
            &vm,
            CaptureRequest {
                dir: &dir,
                memory: MemoryForm::Image,
                discards: None,
                deadline: Instant::now() + Duration::from_secs(10),
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert_eq!(api.calls("vm.snapshot").len(), before);
    assert!(vm.rounds().held().is_empty());
    assert_eq!(api.endpoints().last().unwrap(), "vm.memory-round");
}

#[test]
fn a_restore_refuses_a_diff_over_no_chain() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    after_one_round(&node, &vm);
    let dir = node.capture_dir("held");
    held_capture(&node, &vm, &dir);
    node.driver.kill(op(), vm).unwrap();
    let description = node.linux();
    let claim = node.claim();
    let diff = dir.join("memory-ranges");
    let linked = node.path("linked-diff");
    fs::hard_link(&diff, &linked).unwrap();
    for memory in [
        MemorySource::LocalImage {
            path: &diff,
            lineage: &[],
        },
        MemorySource::LocalImage {
            path: &linked,
            lineage: &[],
        },
        MemorySource::Layers {
            base: &linked,
            layers: &[],
            runs: None,
        },
    ] {
        let spawned = node.host.processes.lock().len();
        let error = node
            .driver
            .restore(
                op(),
                RestoreRequest {
                    start: start(&description, &claim, NetworkAttachment::None),
                    checkpoint: &dir,
                    memory,
                    mode: RestoreMode::Mmap,
                },
            )
            .unwrap_err();
        assert_eq!(error.disposition(), Disposition::NotApplied);
        assert!(matches!(error, DriverError::Unsupported { .. }), "{error}");
        assert_eq!(
            node.host.processes.lock().len(),
            spawned,
            "refused before any VMM is taken"
        );
    }
    // An image of the whole chain restores it.
    let flat = node.path("flat");
    File::create(&flat).unwrap().set_len(2048 << 20).unwrap();
    node.driver
        .restore(
            op(),
            RestoreRequest {
                start: start(&description, &claim, NetworkAttachment::None),
                checkpoint: &dir,
                memory: MemorySource::LocalImage {
                    path: &flat,
                    lineage: &[],
                },
                mode: RestoreMode::Mmap,
            },
        )
        .unwrap();
}

#[test]
fn a_guest_with_no_baseline_takes_no_rounds() {
    let node = node();
    // A guest booted with private memory runs over a zero baseline: its dirty log has a base.
    let cold = node.create(&node.linux()).unwrap();
    assert!(node.driver.takes_rounds(&cold));
    node.driver.kill(op(), cold).unwrap();
    // Shared memory, which a vhost-user device maps, is captured whole.
    let (work, _work) = node.socket("work.sock");
    let mut spec = linux_spec(&node.chain_dir()).unwrap();
    spec.filesystems = vec![FsAttachment {
        tag: "work".to_string(),
        socket: HostPath::from_path(&work).unwrap(),
        num_queues: 1,
        queue_size: 1024,
    }];
    let shared = node.create(&node.description(spec)).unwrap();
    assert!(!node.driver.takes_rounds(&shared));
    node.driver.kill(op(), shared).unwrap();
    // A guest restored copy-on-write stands on its checkpoint's pages and takes rounds; one
    // restored by a copy has no baseline its written pages are found over.
    let checkpoint = checkpoint_of(&node);
    let memory = checkpoint.join("memory-ranges");
    let description = node.linux();
    let claim = node.claim();
    for (mode, takes) in [(RestoreMode::Mmap, true), (RestoreMode::Copy, false)] {
        let vm = node
            .driver
            .restore(
                op(),
                RestoreRequest {
                    start: start(&description, &claim, NetworkAttachment::None),
                    checkpoint: &checkpoint,
                    memory: MemorySource::LocalImage {
                        path: &memory,
                        lineage: &[],
                    },
                    mode,
                },
            )
            .unwrap();
        assert_eq!(node.driver.takes_rounds(&vm), takes, "{mode:?}");
        node.driver.kill(op(), vm).unwrap();
    }
}

// ---- discovery and adoption

fn adoption_expectation() -> AdoptionExpectation {
    AdoptionExpectation {
        sandbox_id: sandbox(),
        tenant: Some(sandbox().tenant()),
        generation: GENERATION,
        io_engine: None,
        track_dirty_pages: None,
        vmm_uid: None,
        to_end: false,
    }
}

#[test]
fn a_restarted_node_discovers_and_adopts_its_vm() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let restarted = CloudHypervisorDriver::new(
        config(node.dir.path(), &node.key),
        std::sync::Arc::new(node.host.clone()),
    )
    .unwrap();
    let found = restarted.discover().unwrap();
    assert_eq!(found.owned.len(), 1);
    assert_eq!(found.owned[0].backend_id, vm.backend_id());
    let expect = adoption_expectation();
    let adopted = restarted.adopt(&found.owned[0], &expect).unwrap();
    assert_eq!(adopted.pid(), vm.pid());
    restarted.reconnect_io(op(), &adopted).unwrap();

    // A process that does not run as its VMM account is refused.
    let wrong = AdoptionExpectation {
        vmm_uid: Some(1),
        ..expect.clone()
    };
    let error = restarted.adopt(&found.owned[0], &wrong).unwrap_err();
    assert!(matches!(error, DriverError::AdoptionRefused { .. }));
    // Another generation's claim is refused.
    let stale = AdoptionExpectation {
        generation: GENERATION + 1,
        ..expect
    };
    assert!(restarted.adopt(&found.owned[0], &stale).is_err());
}

#[test]
fn an_adopted_resizable_vm_is_capped_at_the_size_its_manifest_records() {
    let node = node_with(|config| config.proofs = agentrun_vmm_ir::HostProofs::ALL);
    node.make_writer();
    let description = node.description(resizable_spec(&node.chain_dir()).unwrap());
    let vm = node.create(&description).unwrap();
    let leaf = node.host.process(vm.pid()).leaf;
    let caps = |leaf: &support::FakeLeaf| {
        leaf.writes
            .lock()
            .iter()
            .filter(|write| write.as_str() == "vcpus.cpu.max=2")
            .count()
    };
    assert_eq!(caps(&leaf), 1);
    let mut restarted_config = config(node.dir.path(), &node.key);
    restarted_config.proofs = agentrun_vmm_ir::HostProofs::ALL;
    let restarted =
        CloudHypervisorDriver::new(restarted_config, std::sync::Arc::new(node.host.clone()))
            .unwrap();
    let found = restarted.discover().unwrap();
    restarted
        .adopt(&found.owned[0], &adoption_expectation())
        .unwrap();
    // A control process that ended between a cap's write and the record of its size left a cap
    // of another size: the adoption writes the manifest's.
    assert_eq!(caps(&leaf), 2);
}

#[test]
fn an_adopted_vm_stands_where_its_vmm_says() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    node.driver.suspend(op(), &vm).unwrap();
    let restarted = CloudHypervisorDriver::new(
        config(node.dir.path(), &node.key),
        std::sync::Arc::new(node.host.clone()),
    )
    .unwrap();
    let found = restarted.discover().unwrap();
    let adopted = restarted
        .adopt(&found.owned[0], &adoption_expectation())
        .unwrap();
    // A VM paused when its node stopped is adopted paused, not running.
    assert_eq!(adopted.phase(), VmPhase::Suspended);
    assert!(!api(&node, &vm).calls("vm.info").is_empty());
}

#[test]
fn an_adopted_vm_finds_the_sets_its_journal_holds() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let api = api(&node, &vm);
    after_one_round(&node, &vm);
    let journal = vm.run_dir().join("rounds");
    let first = journal.join("00000001.set");
    let restarted = CloudHypervisorDriver::new(
        config(node.dir.path(), &node.key),
        std::sync::Arc::new(node.host.clone()),
    )
    .unwrap();
    let found = restarted.discover().unwrap();
    let adopted = restarted
        .adopt(&found.owned[0], &adoption_expectation())
        .unwrap();
    // Every set the journal holds is a round not given back.
    assert_eq!(adopted.rounds().held(), std::slice::from_ref(&first));
    assert_eq!(adopted.rounds().taken(), 1);
    // Its next set takes a name no set had.
    api.with_state(|s| s.round_runs = vec![(16384, 4096)]);
    let dir = node.capture_dir(".held.rounds/0002");
    let round = restarted
        .take_round(
            op(),
            &adopted,
            RoundRequest {
                dir: &dir,
                deadline: Instant::now() + Duration::from_secs(5),
            },
        )
        .unwrap();
    assert_eq!(round.number, 2);
    assert_eq!(
        adopted.rounds().held(),
        [first.clone(), journal.join("00000002.set")]
    );
    // A give back returns both, oldest first, and empties the journal.
    restarted.give_back_rounds(op(), &adopted).unwrap();
    let given = api.with_state(|s| s.given_back.clone());
    assert_eq!(runs_of(&given[0]), vec![(0, 8192)]);
    assert_eq!(runs_of(&given[1]), vec![(16384, 4096)]);
    assert_eq!(fs::read_dir(&journal).unwrap().count(), 0);
    assert!(adopted.rounds().held().is_empty());

    // A journal that cannot be read is never an empty one: the adoption is refused before the
    // VMM is asked anything.
    fs::remove_dir(&journal).unwrap();
    fs::write(&journal, b"not a journal").unwrap();
    let asked = api.calls("vm.info").len();
    let error = restarted
        .adopt(&found.owned[0], &adoption_expectation())
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(api.calls("vm.info").len(), asked);
}

#[test]
fn a_vm_that_is_not_live_is_refused_and_a_vmm_that_does_not_answer_is_asked_again() {
    let node = node();
    let vm = node.create(&node.linux()).unwrap();
    let restarted = CloudHypervisorDriver::new(
        config(node.dir.path(), &node.key),
        std::sync::Arc::new(node.host.clone()),
    )
    .unwrap();
    let found = restarted.discover().unwrap();
    // A VM that is neither running nor paused.
    api(&node, &vm).with_state(|state| state.state = "Shutdown".to_string());
    let error = restarted
        .adopt(&found.owned[0], &adoption_expectation())
        .unwrap_err();
    assert!(
        matches!(&error, DriverError::AdoptionRefused { reason, .. } if reason.contains("Shutdown")),
        "{error}"
    );
    // One that is to end is bound whatever its guest is.
    let to_end = AdoptionExpectation {
        to_end: true,
        ..adoption_expectation()
    };
    restarted.adopt(&found.owned[0], &to_end).unwrap();
    // A VMM whose process lives and whose API does not answer: nothing is proved of its guest.
    api(&node, &vm).stop();
    let error = restarted
        .adopt(&found.owned[0], &adoption_expectation())
        .unwrap_err();
    assert!(
        matches!(&error, DriverError::Failed { reason, .. } if reason.contains("vm.info")),
        "{error}"
    );
    let bound = restarted.adopt(&found.owned[0], &to_end).unwrap();
    restarted.kill(op(), bound).unwrap();
    assert!(restarted.discover().unwrap().owned.is_empty());
}

// ---- the node class

#[test]
fn a_pvm_host_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let key = OwnerKey::from_bytes([1; 32]);
    let mut config = config(dir.path(), &key);
    config.kvm_abi = KvmAbiClass::Linux {
        major: 6,
        minor: 12,
        pvm: true,
    };
    let host = FakeHost::new(dir.path(), &dir.path().join("netns"), UID_BASE);
    let error = CloudHypervisorDriver::new(config, std::sync::Arc::new(host)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(error.to_string().contains("host.virt"), "{error}");
}

#[test]
fn the_format_key_names_the_release_line_and_the_capabilities_the_host() {
    let node = node();
    let key = node.driver.restore_format_key();
    assert_eq!(key.layout_tag(), "ch-v1");
    let matrix = node.driver.capabilities();
    assert_eq!(matrix.guest_systems, vec![agentrun_vmm_ir::GuestOs::Linux]);
    let catalog_refused = node.driver.cpu_templates(Some(
        &agentrun_vmm_driver::cpu_template::CpuTemplateCatalog::default(),
    ));
    assert!(catalog_refused.is_err());
    let set = node.driver.cpu_templates(None).unwrap();
    assert!(set.derived);
}

// ---- CPU templates

/// A host that has RDSEED (`cpuid(0x7,0,ebx)` bit 18).
fn rdseed_host() -> agentrun_vmm_cloud_hypervisor::cpu_profile::HostCpu {
    use agentrun_vmm_cloud_hypervisor::cpu_profile::{CpuidEntry, HostCpu};
    HostCpu {
        cpuid: vec![CpuidEntry {
            function: 7,
            index: 0,
            eax: 0,
            ebx: 1 << 18,
            ecx: 0,
            edx: 0,
        }],
        msr_index: vec![0x10],
        feature_msrs: Vec::new(),
    }
}

fn catalog_file(
    name: &str,
    bit: u32,
    value: char,
) -> agentrun_vmm_driver::cpu_template::CatalogFile {
    let bitmap: String = (0..32u32)
        .rev()
        .map(|b| if b == bit { value } else { 'x' })
        .collect();
    agentrun_vmm_driver::cpu_template::CatalogFile {
        name: name.to_string(),
        bytes: format!(
            r#"{{"cpuid_modifiers":[{{"leaf":"0x7","subleaf":"0x0","flags":1,
                "modifiers":[{{"register":"ebx","bitmap":"0b{bitmap}"}}]}}]}}"#
        )
        .into_bytes(),
    }
}

#[test]
fn a_catalog_writes_each_qualified_profile_and_a_create_names_its_file() {
    let node = node_with(|config| {
        config.host_cpu = Some(rdseed_host());
        config.cpu_profile_dir = Some(config.system_dir.join("cpu-profiles"));
    });
    let dir = node.driver.config().cpu_profile_dir.clone().unwrap();
    assert!(dir.is_dir(), "the driver makes its profile directory");
    let catalog = agentrun_vmm_driver::cpu_template::CpuTemplateCatalog::read(&[catalog_file(
        "hide-rdseed.json",
        18,
        '0',
    )])
    .unwrap();
    let set = node.driver.cpu_templates(Some(&catalog)).unwrap();
    assert!(!set.derived);
    assert_eq!(node.driver.templates(), set);
    let file = agentrun_vmm_cloud_hypervisor::cpu_profile::profile_file(&dir, &set.pinned);
    let profile: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(
        profile["cpuid"]["adjustments"][0][1],
        serde_json::json!({"replacements": "0x0", "mask": "0xfffbdfbf"})
    );
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o444
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

    let description = node.linux();
    assert_eq!(description.spec().cpu_template, set.pinned);
    let vm = node.create(&description).unwrap();
    let config = body(&api(&node, &vm), "vm.create");
    assert_eq!(
        config["cpus"]["profile"],
        serde_json::json!({"File": file.to_str().unwrap()})
    );
}

#[test]
fn a_catalog_the_host_does_not_present_refuses_naming_its_templates() {
    let node = node_with(|config| {
        config.host_cpu = Some(rdseed_host());
        config.cpu_profile_dir = Some(config.system_dir.join("cpu-profiles"));
    });
    let dir = node.driver.config().cpu_profile_dir.clone().unwrap();
    let catalog = agentrun_vmm_driver::cpu_template::CpuTemplateCatalog::read(&[catalog_file(
        "needs-adx.json",
        19,
        '1',
    )])
    .unwrap();
    let error = node.driver.cpu_templates(Some(&catalog)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    let error = error.to_string();
    assert!(
        error.contains("the host presents no template of the catalog: needs-adx.json"),
        "{error}"
    );
    assert!(
        error.contains("bits 0x80000 of cpuid(0x7,0,ebx)"),
        "{error}"
    );
    // Nothing was written and the node keeps the template it had.
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert!(node.driver.templates().derived);

    // A catalog needs the directory its profiles are written in.
    let bare = node_with(|config| config.host_cpu = Some(rdseed_host()));
    let error = bare
        .driver
        .cpu_templates(Some(&catalog))
        .unwrap_err()
        .to_string();
    assert!(error.contains("no CPU profile directory"), "{error}");
}

/// Off x86_64 Linux a driver has no KVM to ask what its host offers.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
#[test]
fn a_catalog_is_refused_where_kvm_cannot_be_asked() {
    let node = node_with(|config| {
        config.cpu_profile_dir = Some(config.system_dir.join("cpu-profiles"));
    });
    let catalog = agentrun_vmm_driver::cpu_template::CpuTemplateCatalog::read(&[catalog_file(
        "hide-rdseed.json",
        18,
        '0',
    )])
    .unwrap();
    let error = node
        .driver
        .cpu_templates(Some(&catalog))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("/dev/kvm does not say what this host offers"),
        "{error}"
    );
}

#[test]
fn a_start_takes_the_oldest_ready_leaf_and_its_vmm_is_named_by_it() {
    let node = node();
    assert!(node.driver.leaf_pass());
    assert!(node.driver.leaf_pass());
    assert_eq!(node.driver.ready_leaves(), 2);
    let made = node.host.made_leaves.lock().clone();
    let vm = node.create(&node.linux()).unwrap();
    let known = node.host.process(vm.pid());
    assert!(known.ready, "the spawn took a ready leaf");
    assert_eq!(known.leaf_path, made[0], "the oldest");
    assert_eq!(
        made[0].file_name().unwrap().to_str().unwrap(),
        vm.backend_id().to_string(),
        "the VMM is named by the leaf's backend ID"
    );
    assert_eq!(node.driver.ready_leaves(), 1);
}

#[test]
fn a_refill_makes_its_own_leaf_and_so_does_a_start_that_finds_none() {
    let node = node();
    assert_eq!(node.driver.refill_once(), 1);
    assert!(!node.host.last().ready, "a stock's build makes its own");
    assert_eq!(node.driver.ready_leaves(), 0);
    let vm = node.create(&node.linux()).unwrap();
    let known = node.host.process(vm.pid());
    assert!(!known.ready, "no ready leaf: the start makes its own");
    assert!(node.host.made_leaves.lock().is_empty());
}

#[test]
fn a_failed_starts_ready_leaf_is_retired_not_reused() {
    let node = node();
    assert!(node.driver.leaf_pass());
    let ready = node.host.made_leaves.lock()[0].clone();
    node.host.fail_spawn.store(true, Ordering::Release);
    node.create(&node.linux()).unwrap_err();
    node.host.fail_spawn.store(false, Ordering::Release);
    assert_eq!(node.driver.ready_leaves(), 0);
    assert_eq!(node.driver.retired_leaves(), 1);
    // A pass removes it, then makes a new one: the next start is named by that.
    assert!(node.driver.leaf_pass());
    assert_eq!(
        node.host.removed_leaves.lock().as_slice(),
        std::slice::from_ref(&ready)
    );
    let vm = node.create(&node.linux()).unwrap();
    let known = node.host.process(vm.pid());
    assert!(known.ready);
    assert_ne!(known.leaf_path, ready);
}
