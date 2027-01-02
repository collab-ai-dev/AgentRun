//! The simulated backend through the driver interface, as the node drives it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_domain::Size;
use agentrun_guest_wire::{
    AgentRequest, AgentResponse, GuestFrame, GuestWireVersion, Hello, HostFrame, IdempotencyKey,
    RequestFrame, RestoreSeed, decode_control, encode_control, read_frame,
};
use agentrun_identity::{OperationId, SandboxId};
use agentrun_vmm_driver::cpu_template::CpuTemplateCatalog;
use agentrun_vmm_driver::discovery::{AdoptionExpectation, UnownedReason};
use agentrun_vmm_driver::{
    CaptureForm, CaptureRequest, CreateRequest, CutBase, DiskCutRequest, DiskFate, Disposition,
    Driver, DriverError, ExitStatus, MemoryForm, MemorySource, NetworkAttachment, ResizeRequest,
    RestoreRequest, RoundRequest, StartRequest, Vm,
};
use agentrun_vmm_ir::test_support::{linux_spec, networked_spec, resizable_spec};
use agentrun_vmm_ir::{
    Adoption, OWNER_MANIFEST_FILE, OverlayTransport, OwnerClaim, OwnerKey, OwnerManifest,
    RestoreMode, VmDescription, VmSpec,
};
use agentrun_vmm_simulated::{
    AGENT_PORT, CHECKPOINT_FILE, Edge, Fault, JOURNAL_DIR, MEMORY_FILE, ROUND_MEMORY_FILE,
    ROUND_SET_FILE, SimBackend, SimConfig, SimHost, SimVm, VmState,
};

const GENERATION: u64 = 3;

struct Node {
    dir: tempfile::TempDir,
    host: SimHost,
    backend: SimBackend,
    key: OwnerKey,
}

fn node() -> Node {
    let dir = tempfile::Builder::new().prefix("s").tempdir().unwrap();
    let key = OwnerKey::from_bytes([5; 32]);
    let host = SimHost::new();
    let backend = SimBackend::new(config(dir.path(), &key), host.clone()).unwrap();
    Node {
        dir,
        host,
        backend,
        key,
    }
}

fn config(dir: &Path, key: &OwnerKey) -> SimConfig {
    let mut config = SimConfig::new(dir, key.clone());
    config.kill_exit_bound = Duration::from_millis(50);
    config
}

impl Node {
    /// A restarted control process: a new backend over the same host and directory.
    fn restart(&self) -> SimBackend {
        SimBackend::new(config(self.dir.path(), &self.key), self.host.clone()).unwrap()
    }

    fn description(&self, spec: VmSpec) -> VmDescription {
        let mut spec = spec;
        spec.cpu_template = self.backend.cpu_template();
        VmDescription::new(spec).unwrap()
    }

    fn claim(&self) -> OwnerClaim {
        OwnerClaim::sign(
            &self.key,
            sandbox(),
            Some(sandbox().tenant()),
            GENERATION,
            [8; 32],
        )
    }

    fn capture_dir(&self, name: &str) -> PathBuf {
        self.dir.path().join("snapshots").join(name)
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

fn create(
    node: &Node,
    backend: &SimBackend,
    description: &VmDescription,
) -> Result<SimVm, DriverError> {
    let claim = node.claim();
    backend.create(
        op(),
        CreateRequest {
            start: start(description, &claim),
            kernel: None,
            boot_args: "console=off",
            boot_line: agentrun_vmm_driver::BootLine::default(),
        },
    )
}

fn capture(dir: &Path) -> CaptureRequest<'_> {
    CaptureRequest {
        dir,
        memory: MemoryForm::Image,
        discards: None,
        deadline: Instant::now() + Duration::from_secs(30),
    }
}

fn restore(
    node: &Node,
    description: &VmDescription,
    checkpoint: &Path,
) -> Result<SimVm, DriverError> {
    let claim = node.claim();
    let memory = checkpoint.join(MEMORY_FILE);
    node.backend.restore(
        op(),
        RestoreRequest {
            start: start(description, &claim),
            checkpoint,
            memory: MemorySource::LocalImage {
                path: &memory,
                lineage: &[],
            },
            mode: RestoreMode::Mmap,
        },
    )
}

/// A host client of the VM's agent, over hybrid vsock.
struct Agent {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Agent {
    fn connect(vm: &SimVm, timeout: Duration) -> Agent {
        let stream = UnixStream::connect(vm.vsock_socket()).unwrap();
        stream.set_read_timeout(Some(timeout)).unwrap();
        let mut writer = stream.try_clone().unwrap();
        writer
            .write_all(format!("CONNECT {AGENT_PORT}\n").as_bytes())
            .unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.starts_with("OK "), "{line:?}");
        Agent { reader, writer }
    }

    fn send(&mut self, frame: &HostFrame) {
        self.writer
            .write_all(&encode_control(frame).unwrap())
            .unwrap();
    }

    fn recv(&mut self) -> Option<GuestFrame> {
        let mut payload = Vec::new();
        read_frame(&mut self.reader, &mut payload).ok()?;
        Some(decode_control(&payload).unwrap())
    }

    fn hello(&mut self, seed: Option<&str>) -> Option<GuestFrame> {
        self.send(&HostFrame::Hello(Hello {
            wire: GuestWireVersion::CURRENT,
            restore: seed.map(|id| RestoreSeed {
                machine_id: id.into(),
                wall_clock_unix_nanos: 42,
            }),
            reclaim_min_age_ms: None,
            trim_free_lists_secs: None,
            idle_reclaim: None,
        }));
        self.recv()
    }

    fn probe(&mut self) -> Option<GuestFrame> {
        self.send(&HostFrame::Request(RequestFrame {
            request_id: 9,
            idempotency_key: IdempotencyKey::try_from("probe".to_string()).unwrap(),
            request: AgentRequest::Probe,
        }));
        self.recv()
    }
}

fn answers(vm: &SimVm) -> bool {
    let mut agent = Agent::connect(vm, Duration::from_secs(5));
    matches!(agent.hello(None), Some(GuestFrame::HelloAck(_)))
        && matches!(agent.recv(), Some(GuestFrame::Ready(_)))
        && matches!(
            agent.probe(),
            Some(GuestFrame::Response(r)) if r.response == AgentResponse::Alive
        )
}

fn vms_dir(node: &Node) -> PathBuf {
    node.dir.path().join("vms")
}

fn run_dirs(node: &Node) -> usize {
    std::fs::read_dir(vms_dir(node)).unwrap().count()
}

#[test]
fn a_created_vm_runs_answers_and_is_described_by_its_owner_manifest() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());
    let vm = create(&node, &node.backend, &description).unwrap();
    assert_eq!(vm.state(), VmState::Running);
    assert!(answers(&vm));
    let bytes = std::fs::read(vm.run_dir().join(OWNER_MANIFEST_FILE)).unwrap();
    let manifest = OwnerManifest::decode(&bytes).unwrap();
    assert_eq!(manifest.backend_id, vm.backend_id());
    assert_eq!(manifest.pid, vm.pid());
    assert_eq!(manifest.spec, description);
    manifest.owner_lease.verify(&node.key).unwrap();
    let shape = node.backend.vm_shape(&vm);
    assert_eq!(shape.size, description.spec().size);
    assert_eq!(node.backend.capabilities().adoption, Adoption::OwnerClaim);
    assert!(node.backend.capabilities().in_process);
    assert_eq!(node.backend.restore_format_key().layout_tag(), "sim-v1");
    let events = node.host.events();
    assert_eq!(events[0].call, "create");
    assert_eq!(events[0].backend_id, Some(vm.backend_id()));
    assert!(events[0].op.is_some() && events[0].failed.is_none());

    let ended = node.backend.kill(op(), vm).unwrap();
    assert_eq!(ended.status, ExitStatus::KILLED);
    assert!(!ended.already_exited);
    assert_eq!(run_dirs(&node), 0);
    assert!(node.host.live().is_empty());
}

#[test]
fn a_preflight_refusal_starts_nothing() {
    let node = node();
    let other_template = VmDescription::new(linux_spec("/srv/x").unwrap()).unwrap();
    let error = create(&node, &node.backend, &other_template).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    let networked = node.description(networked_spec("/srv/x").unwrap());
    let error = create(&node, &node.backend, &networked).unwrap_err();
    assert!(error.to_string().contains("no TAP queue"), "{error}");
    let mut pmem = linux_spec("/srv/x").unwrap();
    pmem.overlay.as_mut().unwrap().transport = OverlayTransport::Pmem;
    let error = create(&node, &node.backend, &node.description(pmem)).unwrap_err();
    assert!(error.to_string().contains("pmem"), "{error}");
    assert_eq!(run_dirs(&node), 0);
    assert!(node.host.live().is_empty());
    let failed: Vec<_> = node.host.events().iter().map(|e| e.failed).collect();
    assert_eq!(failed, [Some(Disposition::NotApplied); 3]);
}

#[test]
fn a_start_fails_with_the_disposition_of_what_happened() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());

    node.host.inject(Fault::SpawnFails);
    let error = create(&node, &node.backend, &description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(agentrun_error::ErrorExt::retry_after(&error).is_some());
    assert_eq!(run_dirs(&node), 0);

    node.host.inject(Fault::VmmKilledDuringStart {
        run_dir_stays: false,
    });
    let error = create(&node, &node.backend, &description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(run_dirs(&node), 0);

    node.host.inject(Fault::VmmKilledDuringStart {
        run_dir_stays: true,
    });
    let error = create(&node, &node.backend, &description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Gone);
    assert_eq!(run_dirs(&node), 1);
    let found = node.backend.discover().unwrap();
    assert_eq!(found.gone.len(), 1);
    assert!(found.owned.is_empty());

    node.host.inject(Fault::StartSurvivesKill);
    let error = create(&node, &node.backend, &description).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    assert_eq!(node.host.live().len(), 1, "the process survived");
    let found = node.backend.discover().unwrap();
    assert_eq!(found.owned.len(), 1, "discovery finds it by its claim");
    assert_eq!(node.host.armed(), 0);
}

#[test]
fn an_agent_that_never_says_hello_leaves_the_vm_running() {
    let node = node();
    node.host.inject(Fault::AgentNeverHello);
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    assert_eq!(vm.state(), VmState::Running);
    let mut agent = Agent::connect(&vm, Duration::from_millis(150));
    assert!(agent.hello(None).is_none());
    assert_eq!(vm.guest().hellos(), 0);
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_suspended_guest_answers_only_once_it_runs_again() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    node.backend.suspend(op(), &vm).unwrap();
    assert_eq!(vm.state(), VmState::Suspended);
    let error = node.backend.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    let mut agent = Agent::connect(&vm, Duration::from_millis(100));
    assert!(agent.hello(None).is_none());
    node.backend.unsuspend(op(), &vm).unwrap();
    agent
        .reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    assert!(matches!(agent.recv(), Some(GuestFrame::HelloAck(_))));
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_failed_pause_reads_the_vm_state() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    node.host.inject_for(
        vm.backend_id(),
        Fault::PauseFails {
            reports_running: true,
        },
    );
    let error = node.backend.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert_eq!(vm.state(), VmState::Running);
    node.host.inject_for(
        vm.backend_id(),
        Fault::PauseFails {
            reports_running: false,
        },
    );
    let error = node.backend.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_snapshot_runs_on_and_cuts_each_writable_disk() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());
    let vm = create(&node, &node.backend, &description).unwrap();
    let dir = node.capture_dir("a");
    let capture = node.backend.snapshot(op(), &vm, capture(&dir)).unwrap();
    assert_eq!(capture.form, CaptureForm::Resumes);
    assert_eq!(vm.state(), VmState::Running);
    assert!(answers(&vm));
    assert_eq!(
        capture.disks.len(),
        1,
        "the overlay upper is the one writable drive"
    );
    assert_eq!(capture.disks[0].fate, DiskFate::Cut);
    assert_eq!(capture.memory_bytes, 2048 << 20);
    assert!(
        capture
            .files
            .iter()
            .any(|file| file.name == CHECKPOINT_FILE)
    );
    let described = node.backend.describe_snapshot(&dir).unwrap().unwrap();
    assert_eq!(described.description, description);
    assert_eq!(described.template, "t0a1b2c3/base:1");
    node.backend.validate_snapshot(&dir).unwrap();
    assert!(
        node.backend
            .describe_snapshot(&node.capture_dir("none"))
            .unwrap()
            .is_none()
    );
    node.backend.delete_snapshot(op(), &dir).unwrap();
    assert!(node.backend.describe_snapshot(&dir).unwrap().is_none());
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn an_image_is_refused_past_a_booted_guests_first_capture_as_firecracker_refuses_it() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());
    let vm = create(&node, &node.backend, &description).unwrap();
    let first = node.capture_dir("i1");
    node.backend.snapshot(op(), &vm, capture(&first)).unwrap();
    // The image is the guest's size: a base a later layer lies over.
    assert_eq!(
        std::fs::metadata(first.join(MEMORY_FILE)).unwrap().len(),
        2048 << 20
    );
    let error = node
        .backend
        .snapshot(op(), &vm, capture(&node.capture_dir("i2")))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    assert!(error.to_string().contains("first capture"), "{error}");
    // A later capture is a layer over the first image.
    let layered = CaptureRequest {
        dir: &node.capture_dir("l2"),
        memory: MemoryForm::Layered,
        discards: None,
        deadline: Instant::now() + Duration::from_secs(30),
    };
    let layer = node.backend.snapshot(op(), &vm, layered).unwrap();
    assert_eq!(layer.memory, MemoryForm::Layered);
    // The layer is the writer the node lent: the checkpoint has no memory file of its own, which
    // a publication would store whole beside the layers.
    assert!(!node.capture_dir("l2").join(MEMORY_FILE).exists());
    assert!(layer.files.iter().all(|file| file.name != MEMORY_FILE));
    node.backend.kill(op(), vm).unwrap();

    // Each checkpoint states its memory's layout by the form it holds, as Firecracker's
    // manifest does: one region of the guest's size, the state file beside it.
    let image = node.backend.memory_image(&first).unwrap().unwrap();
    assert_eq!(image.image, MEMORY_FILE);
    assert_eq!(image.regions, vec![(0, 2048 << 20)]);
    assert_eq!(image.page_size, 4096);
    assert!(first.join(&image.state).is_file());
    assert!(node.backend.memory_layers_layout(&first).unwrap().is_none());
    assert!(node.backend.memory_diff_layout(&first).unwrap().is_none());
    let layers = node.capture_dir("l2");
    assert!(node.backend.memory_image(&layers).unwrap().is_none());
    assert_eq!(
        node.backend
            .memory_layers_layout(&layers)
            .unwrap()
            .unwrap()
            .regions,
        image.regions
    );
    assert!(
        node.backend
            .memory_image(&node.capture_dir("none"))
            .unwrap()
            .is_none()
    );
    // The image holds no bytes where the guest wrote none.
    use std::os::unix::fs::MetadataExt as _;
    assert!(std::fs::metadata(first.join(MEMORY_FILE)).unwrap().blocks() * 512 < 1 << 20);

    // A booted guest has no memory a layer lies over.
    let vm = create(&node, &node.backend, &description).unwrap();
    let layered = CaptureRequest {
        dir: &node.capture_dir("l1"),
        memory: MemoryForm::Layered,
        discards: None,
        deadline: Instant::now() + Duration::from_secs(30),
    };
    let error = node.backend.snapshot(op(), &vm, layered).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    node.backend.kill(op(), vm).unwrap();

    // A restored guest never captures an image.
    let vm = create(&node, &node.backend, &description).unwrap();
    let dir = node.capture_dir("r1");
    node.backend.checkpoint(op(), &vm, capture(&dir)).unwrap();
    node.backend.kill(op(), vm).unwrap();
    let restored = restore(&node, &description, &dir).unwrap();
    node.backend.reconnect_io(op(), &restored).unwrap();
    node.backend.resume_restored(op(), &restored).unwrap();
    let error = node
        .backend
        .snapshot(op(), &restored, capture(&node.capture_dir("r2")))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied, "{error:?}");
    node.backend.kill(op(), restored).unwrap();
}

#[test]
fn a_checkpoint_stops_the_vm_and_a_restore_brings_it_back_with_its_seed() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());
    let vm = create(&node, &node.backend, &description).unwrap();
    let mut agent = Agent::connect(&vm, Duration::from_secs(5));
    assert!(matches!(
        agent.hello(Some("boot-id")),
        Some(GuestFrame::HelloAck(_))
    ));
    assert!(
        matches!(agent.recv(), Some(GuestFrame::Ready(ready)) if ready.restored.as_deref() == Some("boot-id"))
    );
    let dir = node.capture_dir("c");
    let captured = node.backend.checkpoint(op(), &vm, capture(&dir)).unwrap();
    assert_eq!(captured.disks[0].fate, DiskFate::SealedInPlace);
    assert_eq!(vm.state(), VmState::Held, "the caller ends the VM");
    node.backend.kill(op(), vm).unwrap();
    assert_eq!(run_dirs(&node), 0);
    assert!(agent.recv().is_none(), "the old guest's connections ended");

    let restored = restore(&node, &description, &dir).unwrap();
    assert_eq!(restored.state(), VmState::Restored);
    assert_eq!(restored.guest().machine_id().as_deref(), Some("boot-id"));
    let mut agent = Agent::connect(&restored, Duration::from_millis(100));
    assert!(
        agent.hello(Some("restore-1")).is_none(),
        "paused until resumed"
    );
    node.backend.reconnect_io(op(), &restored).unwrap();
    node.backend.resume_restored(op(), &restored).unwrap();
    agent
        .reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    assert!(matches!(agent.recv(), Some(GuestFrame::HelloAck(_))));
    assert_eq!(restored.guest().machine_id().as_deref(), Some("restore-1"));
    let error = node.backend.reconnect_io(op(), &restored).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    node.backend.guest_answered(&restored);
    node.backend.kill(op(), restored).unwrap();
}

#[test]
fn a_restore_refuses_what_it_cannot_read() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());
    let vm = create(&node, &node.backend, &description).unwrap();
    let dir = node.capture_dir("r");
    node.backend.checkpoint(op(), &vm, capture(&dir)).unwrap();
    node.backend.kill(op(), vm).unwrap();

    let resizable = node.description(resizable_spec("/srv/x").unwrap());
    let error = restore(&node, &resizable, &dir).unwrap_err();
    assert!(error.to_string().contains("boot shape"), "{error}");
    let error = restore(&node, &description, &node.capture_dir("none")).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);

    // Another restore format family.
    let path = dir.join(CHECKPOINT_FILE);
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    value["format_key"]["state"]["major"] = serde_json::json!(2);
    std::fs::write(&path, value.to_string()).unwrap();
    assert!(node.backend.validate_snapshot(&dir).is_err());
    let error = restore(&node, &description, &dir).unwrap_err();
    assert!(error.to_string().contains("restore format"), "{error}");
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(node.host.live().is_empty());
}

#[test]
fn a_held_checkpoint_keeps_the_vm_paused_until_it_runs_again() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let dir = node.capture_dir("h");
    let held = node
        .backend
        .checkpoint_held(op(), &vm, capture(&dir))
        .unwrap();
    assert_eq!(held.form, CaptureForm::Held);
    assert_eq!(vm.state(), VmState::Held);
    node.host
        .inject_for(vm.backend_id(), Fault::ResumeHeldFails);
    let error = node.backend.resume_held(op(), &vm, &held).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(
        vm.state(),
        VmState::Held,
        "a VM that cannot take its pages back does not run"
    );
    node.backend.resume_held(op(), &vm, &held).unwrap();
    assert_eq!(vm.state(), VmState::Running);
    assert!(
        !dir.join(CHECKPOINT_FILE).exists(),
        "the checkpoint is removed"
    );
    assert!(answers(&vm));
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_capture_failure_leaves_the_vm_as_its_disposition_says() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());
    let cases = [
        (Disposition::NotApplied, Some(VmState::Running), false),
        (Disposition::StillRunning, Some(VmState::Running), false),
        (Disposition::Applied, Some(VmState::Running), true),
        (Disposition::Indeterminate, Some(VmState::Held), false),
        (Disposition::Gone, Some(VmState::Exited), false),
    ];
    for (i, (disposition, state, written)) in cases.into_iter().enumerate() {
        let vm = create(&node, &node.backend, &description).unwrap();
        node.host
            .inject_for(vm.backend_id(), Fault::CaptureFails(disposition));
        let dir = node.capture_dir(&format!("f{i}"));
        let error = node.backend.snapshot(op(), &vm, capture(&dir)).unwrap_err();
        assert_eq!(error.disposition(), disposition);
        assert_eq!(Some(vm.state()), state, "{disposition}");
        assert_eq!(dir.join(CHECKPOINT_FILE).exists(), written, "{disposition}");
        let ended = node.backend.kill(op(), vm).unwrap();
        assert_eq!(ended.already_exited, disposition == Disposition::Gone);
    }
    let failed: Vec<_> = node
        .host
        .events()
        .into_iter()
        .filter(|e| e.call == "snapshot")
        .map(|e| e.failed)
        .collect();
    assert_eq!(failed.len(), 5);
    assert_eq!(run_dirs(&node), 0);
}

#[test]
fn a_failed_checkpoint_leaves_the_vm_as_its_disposition_says() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());

    let vm = create(&node, &node.backend, &description).unwrap();
    node.host.inject_for(
        vm.backend_id(),
        Fault::CaptureFails(Disposition::StillRunning),
    );
    let error = node
        .backend
        .checkpoint(op(), &vm, capture(&node.capture_dir("1")))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::StillRunning);
    assert_eq!(vm.state(), VmState::Running);

    // A signal that cannot be sent leaves the VM paused, its checkpoint whole.
    let dir = node.capture_dir("2");
    node.backend.checkpoint(op(), &vm, capture(&dir)).unwrap();
    node.host.inject_for(vm.backend_id(), Fault::SignalFails);
    let error = node.backend.end(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    assert_eq!(vm.state(), VmState::Held, "nothing runs the guest again");
    assert!(dir.join(CHECKPOINT_FILE).exists());
    node.backend.kill(op(), vm).unwrap();

    let vm = create(&node, &node.backend, &description).unwrap();
    node.host
        .inject_for(vm.backend_id(), Fault::CaptureFails(Disposition::Gone));
    let error = node
        .backend
        .checkpoint(op(), &vm, capture(&node.capture_dir("3")))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Gone);
    node.backend.kill(op(), vm).unwrap();
    assert_eq!(run_dirs(&node), 0);
}

#[test]
fn a_checkpoint_that_is_taken_back_runs_the_guest_and_can_be_taken_again() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let dir = node.capture_dir("b");
    let taken = node.backend.checkpoint(op(), &vm, capture(&dir)).unwrap();
    assert_eq!(vm.state(), VmState::Held);
    node.backend.resume_held(op(), &vm, &taken).unwrap();
    assert_eq!(vm.state(), VmState::Running);
    assert!(!dir.join(CHECKPOINT_FILE).exists());
    // Its memory stands where it stood: its next capture is its first again.
    node.backend.checkpoint(op(), &vm, capture(&dir)).unwrap();

    // The same for whoever finds the VM stopped and does not know what stopped it.
    node.backend.resume_stopped(op(), &vm, &dir).unwrap();
    assert_eq!(vm.state(), VmState::Running);
    assert!(!dir.join(CHECKPOINT_FILE).exists());
    assert!(answers(&vm));
    node.backend.resume_stopped(op(), &vm, &dir).unwrap();
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_resize_is_accepted_within_the_shape_and_recorded() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(resizable_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let request = |vcpus, mem| ResizeRequest {
        target: Size::new(vcpus, mem).unwrap(),
        deadline: Instant::now() + Duration::from_secs(60),
        limits: None,
    };
    let resized = node
        .backend
        .resize(op(), &vm, request(4, 2048 + 512))
        .unwrap();
    assert_eq!(resized.reached, Size::new(4, 2560).unwrap());
    assert_eq!(node.backend.vm_shape(&vm).size, resized.reached);
    let manifest =
        OwnerManifest::decode(&std::fs::read(vm.run_dir().join(OWNER_MANIFEST_FILE)).unwrap())
            .unwrap();
    assert_eq!(manifest.spec.spec().size, resized.reached);
    // Back down: the shape is movable.
    node.backend.resize(op(), &vm, request(1, 2048)).unwrap();

    let error = node
        .backend
        .resize(op(), &vm, request(5, 2048))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    node.host.inject_for(
        vm.backend_id(),
        Fault::ResizeFails {
            after_cap_moved: false,
        },
    );
    let error = node
        .backend
        .resize(op(), &vm, request(2, 2048))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    node.host.inject_for(
        vm.backend_id(),
        Fault::ResizeFails {
            after_cap_moved: true,
        },
    );
    let error = node
        .backend
        .resize(op(), &vm, request(2, 2048))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    assert_eq!(node.backend.vm_shape(&vm).size, Size::new(1, 2048).unwrap());
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_shed_of_a_running_guest_is_recorded_and_a_fault_fails_it() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let shed = |within: Duration| agentrun_vmm_driver::ShedRequest {
        deadline: Instant::now() + within,
    };
    node.backend
        .shed(op(), &vm, shed(Duration::from_secs(10)))
        .unwrap();
    let recorded = node
        .host
        .events()
        .into_iter()
        .filter(|event| event.call == "shed")
        .map(|event| event.failed)
        .collect::<Vec<_>>();
    assert_eq!(recorded, [None]);

    let error = node
        .backend
        .shed(op(), &vm, shed(Duration::ZERO))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    node.host.inject_for(
        vm.backend_id(),
        Fault::ShedFails(Disposition::Indeterminate),
    );
    let error = node
        .backend
        .shed(op(), &vm, shed(Duration::from_secs(10)))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);

    node.backend.suspend(op(), &vm).unwrap();
    let error = node
        .backend
        .shed(op(), &vm, shed(Duration::from_secs(10)))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_fixed_vm_refuses_a_resize() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let error = node
        .backend
        .resize(
            op(),
            &vm,
            ResizeRequest {
                target: Size::new(1, 2048).unwrap(),
                deadline: Instant::now(),
                limits: None,
            },
        )
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_kill_the_vmm_survives_keeps_the_vm_registered() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let id = vm.backend_id();
    node.host.inject_for(id, Fault::KillSurvives);
    let back = node.backend.kill(op(), vm).unwrap_err();
    assert_eq!(back.disposition(), Disposition::StillRunning);
    let vm = back.vm.unwrap();
    assert_eq!(node.host.live(), [id]);
    assert!(answers(&vm));
    node.backend.kill(op(), vm).unwrap();
    assert!(node.host.live().is_empty());
}

#[test]
fn end_then_wait_then_kill_releases_the_vm() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let watch = node.backend.when_ended(&vm);
    assert_eq!(
        node.backend.wait_ended(&vm, Duration::from_millis(10)),
        None
    );
    node.backend.end(op(), &vm).unwrap();
    assert_eq!(
        node.backend.wait_ended(&vm, Duration::from_secs(1)),
        Some(ExitStatus::KILLED)
    );
    assert_eq!(watch.status(), Some(ExitStatus::KILLED));
    let error = node.backend.suspend(op(), &vm).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Gone);
    let ended = node.backend.kill(op(), vm).unwrap();
    assert!(ended.already_exited);
    assert_eq!(run_dirs(&node), 0);
}

#[test]
fn a_crashed_vmm_is_seen_by_its_watch_and_by_discovery() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let watch = node.backend.when_ended(&vm);
    let (sender, receiver) = std::sync::mpsc::channel();
    watch.on_exit(move |status| sender.send(status).unwrap());
    assert!(node.host.crash(vm.backend_id()));
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        ExitStatus::Signaled(11)
    );
    let found = node.backend.discover().unwrap();
    assert_eq!(found.gone.len(), 1);
    let ended = node.backend.kill(op(), vm).unwrap();
    assert!(ended.already_exited);
}

#[test]
fn a_restarted_node_discovers_and_adopts_its_running_vms() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());
    let first = create(&node, &node.backend, &description).unwrap();
    let second = create(&node, &node.backend, &description).unwrap();
    let ids = [first.backend_id(), second.backend_id()];
    let crashed = create(&node, &node.backend, &description).unwrap();
    node.host.crash(crashed.backend_id());
    // The control process ends; its handles go with it, its VMMs run on.
    drop((first, second, crashed));

    let restarted = node.restart();
    let found = restarted.discover().unwrap();
    let mut owned: Vec<_> = found.owned.iter().map(|vm| vm.backend_id).collect();
    owned.sort();
    assert_eq!(owned, ids);
    assert_eq!(found.gone.len(), 1);
    assert!(found.unowned.is_empty());

    let expect = AdoptionExpectation {
        sandbox_id: sandbox(),
        tenant: Some(sandbox().tenant()),
        generation: GENERATION,
        io_engine: None,
        track_dirty_pages: None,
        vmm_uid: None,
        to_end: false,
    };
    let lost_tail = AdoptionExpectation {
        generation: GENERATION + 1,
        ..expect.clone()
    };
    let error = restarted.adopt(&found.owned[0], &lost_tail).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    let adopted: Vec<SimVm> = found
        .owned
        .iter()
        .map(|vm| restarted.adopt(vm, &expect).unwrap())
        .collect();
    for vm in &adopted {
        assert!(answers(vm));
    }
    // New VMs of the restarted node take IDs of its own start.
    let fresh = create(&node, &restarted, &description).unwrap();
    assert_ne!(fresh.backend_id().start(), ids[0].start());
    for vm in adopted {
        restarted.kill(op(), vm).unwrap();
    }
    restarted.kill(op(), fresh).unwrap();
    for gone in &found.gone {
        agentrun_vmm_driver::discovery::remove_run_dir(&gone.run_dir).unwrap();
    }
    assert_eq!(run_dirs(&node), 0);
}

#[test]
fn a_restarted_node_with_another_key_quarantines_what_it_cannot_verify() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let id = vm.backend_id();
    drop(vm);
    let stranger = SimBackend::new(
        config(node.dir.path(), &OwnerKey::from_bytes([6; 32])),
        node.host.clone(),
    )
    .unwrap();
    let found = stranger.discover().unwrap();
    assert!(found.owned.is_empty());
    assert_eq!(found.unowned.len(), 1);
    assert_eq!(found.unowned[0].backend_id, id);
    assert_eq!(found.unowned[0].reason, UnownedReason::ClaimDoesNotVerify);
    assert_eq!(stranger.reclaim_pool_leftovers().unwrap(), 0);
    node.host.crash(id);
}

#[test]
fn a_configured_catalog_refuses_the_simulated_backend() {
    let node = node();
    let set = node.backend.cpu_templates(None).unwrap();
    assert!(set.derived);
    assert_eq!(set.pinned, node.backend.cpu_template());
    let catalog = CpuTemplateCatalog::new(Vec::new()).unwrap();
    let error = node.backend.cpu_templates(Some(&catalog)).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(
        node.backend
            .probe()
            .lines
            .iter()
            .any(|l| l.feature == "in_process")
    );
}

#[test]
fn optional_operations_keep_their_defaults() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    assert!(node.backend.exit_fd(&vm).is_none());
    assert!(node.backend.tap_queues(&vm).unwrap().is_empty());
    let usage = node.backend.vm_usage(&vm).unwrap().read().unwrap();
    assert_eq!((usage.memory_bytes, usage.cpu_usec), (2048 << 20, 0));
    node.backend.host().work(500);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let usage = node.backend.vm_usage(&vm).unwrap().read().unwrap();
    assert!(usage.cpu_usec >= 10_000, "{usage:?}");
    for error in [
        node.backend.cut_root(op(), &vm).unwrap_err(),
        node.backend.start_pool_refill().unwrap_err(),
        node.backend
            .snapshot_observed(op(), &vm, capture(&node.capture_dir("o")))
            .unwrap_err(),
    ] {
        assert_eq!(error.disposition(), Disposition::NotApplied);
        assert!(error.to_string().contains("unsupported"), "{error}");
    }
    // A pause of the disk alone stops the VM; its disks are the node's.
    assert_eq!(
        node.backend.vm_description(&vm).unwrap().spec().size,
        node.description(linux_spec("/srv/x").unwrap()).spec().size
    );
    let dir = node.capture_dir("disks");
    node.backend.checkpoint_disks(op(), &vm, &dir).unwrap();
    assert_eq!(vm.state(), VmState::Held);
    let ended = node.backend.kill(op(), vm).unwrap();
    assert!(!ended.already_exited);
}

#[test]
fn many_vms_run_at_once() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());
    let vms: Vec<SimVm> = (0..16)
        .map(|_| create(&node, &node.backend, &description).unwrap())
        .collect();
    std::thread::scope(|scope| {
        for vm in &vms {
            scope.spawn(|| assert!(answers(vm)));
        }
    });
    assert_eq!(node.host.live().len(), 16);
    for vm in vms {
        node.backend.kill(op(), vm).unwrap();
    }
    assert!(node.host.live().is_empty());
}

#[test]
fn a_breakpoint_holds_a_call_at_its_edge_until_released() {
    let node = node();
    let description = node.description(linux_spec(&node.dir.path().display().to_string()).unwrap());
    let entry = node.host.break_at("create", Edge::Entry, None);
    let started = std::thread::scope(|scope| {
        let creating = scope.spawn(|| create(&node, &node.backend, &description));
        assert!(
            entry.wait_held(Duration::from_secs(5)),
            "the create stops at its entry"
        );
        assert!(
            node.host.live().is_empty(),
            "nothing started before the entry"
        );
        entry.release();
        creating.join().unwrap().unwrap()
    });
    assert_eq!(node.host.live(), vec![started.backend_id()]);

    // At its return the effect stands: the VMM runs while the caller has no answer.
    let ret = node
        .host
        .break_at("kill", Edge::Return, Some(started.backend_id()));
    std::thread::scope(|scope| {
        let killing = scope.spawn(|| node.backend.kill(op(), started));
        assert!(ret.wait_held(Duration::from_secs(5)));
        assert!(
            node.host.live().is_empty(),
            "the VMM ended before the answer"
        );
        ret.release();
        assert!(killing.join().unwrap().is_ok());
    });
}

#[test]
fn the_shared_host_of_a_system_directory_is_one_host() {
    let dir = tempfile::Builder::new().prefix("s").tempdir().unwrap();
    let key = OwnerKey::from_bytes([5; 32]);
    let first = SimBackend::new(config(dir.path(), &key), SimHost::shared(dir.path())).unwrap();
    let description = {
        let mut spec = linux_spec(&dir.path().display().to_string()).unwrap();
        spec.cpu_template = first.cpu_template();
        VmDescription::new(spec).unwrap()
    };
    let claim = OwnerClaim::sign(
        &key,
        sandbox(),
        Some(sandbox().tenant()),
        GENERATION,
        [8; 32],
    );
    let vm = first
        .create(
            op(),
            CreateRequest {
                start: start(&description, &claim),
                kernel: None,
                boot_args: "console=off",
                boot_line: agentrun_vmm_driver::BootLine::default(),
            },
        )
        .unwrap();
    drop(first);
    let again = SimHost::shared(dir.path());
    assert_eq!(
        again.live(),
        vec![vm.backend_id()],
        "the VM outlives its backend"
    );
    let other = tempfile::Builder::new().prefix("s").tempdir().unwrap();
    assert!(SimHost::shared(other.path()).live().is_empty());
}

#[test]
fn a_stopped_vmm_answers_nothing_until_it_continues() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    assert!(node.host.stop_vmm(vm.backend_id()));
    assert_eq!(
        vm.state(),
        VmState::Running,
        "a stopped process keeps its VM's state"
    );
    let mut agent = Agent::connect(&vm, Duration::from_millis(100));
    assert!(agent.hello(None).is_none());
    assert!(node.host.continue_vmm(vm.backend_id()));
    agent
        .reader
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    assert!(matches!(agent.recv(), Some(GuestFrame::HelloAck(_))));
    node.backend.kill(op(), vm).unwrap();
}

fn round_in(dir: &Path) -> RoundRequest<'_> {
    RoundRequest {
        dir,
        deadline: Instant::now() + Duration::from_secs(30),
    }
}

fn journal(vm: &SimVm) -> usize {
    std::fs::read_dir(vm.run_dir().join(JOURNAL_DIR))
        .map(|listing| listing.count())
        .unwrap_or(0)
}

#[test]
fn rounds_copy_the_pages_written_while_the_guest_runs_and_go_back_on_request() {
    let node = node();
    let description = node.description(linux_spec("/srv/x").unwrap());
    let vm = create(&node, &node.backend, &description).unwrap();
    assert!(node.backend.takes_rounds(&vm));
    assert!(node.backend.capabilities().dirty_tracking);
    node.host.script_rounds(Some(vm.backend_id()), &[900, 40]);
    let first = node
        .backend
        .take_round(op(), &vm, round_in(&node.capture_dir("r1")))
        .unwrap();
    assert_eq!((first.number, first.pages), (1, 900));
    assert_eq!(
        vm.state(),
        VmState::Running,
        "a round never stops the guest"
    );
    assert!(answers(&vm));
    let dir = node.capture_dir("r1");
    assert_eq!(
        std::fs::metadata(dir.join(ROUND_MEMORY_FILE))
            .unwrap()
            .len(),
        2048 << 20
    );
    assert!(dir.join(ROUND_SET_FILE).is_file());
    let second = node
        .backend
        .take_round(op(), &vm, round_in(&node.capture_dir("r2")))
        .unwrap();
    assert_eq!((second.number, second.pages), (2, 40));
    // With no script, a later round copies its default.
    let third = node
        .backend
        .take_round(op(), &vm, round_in(&node.capture_dir("r3")))
        .unwrap();
    assert_eq!((third.number, third.pages), (3, 64));
    assert_eq!(journal(&vm), 3);
    node.backend.give_back_rounds(op(), &vm).unwrap();
    assert_eq!(journal(&vm), 0);
    // The count starts again; a first round with no script copies an eighth of the guest.
    let again = node
        .backend
        .take_round(op(), &vm, round_in(&node.capture_dir("r4")))
        .unwrap();
    assert_eq!((again.number, again.pages), (1, (2048 << 20) / 4096 / 8));
    // A capture the guest runs on after gives the journal back first.
    node.backend
        .snapshot(
            op(),
            &vm,
            CaptureRequest {
                memory: MemoryForm::Diff,
                discards: None,
                ..capture(&node.capture_dir("s"))
            },
        )
        .unwrap();
    assert_eq!(journal(&vm), 0);
    let calls: Vec<&str> = node.host.events().iter().map(|e| e.call).collect();
    assert!(calls.contains(&"take_round") && calls.contains(&"give_back_rounds"));
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_held_capture_is_the_rest_of_the_rounds_and_its_resume_gives_them_back() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    node.backend
        .take_round(op(), &vm, round_in(&node.capture_dir("r1")))
        .unwrap();
    // The node asks an image, a booted guest's first capture; after rounds the capture is a
    // diff whatever form was asked, as on Firecracker, and names the runs it wrote.
    let dir = node.capture_dir("h");
    let held = node
        .backend
        .checkpoint_held(
            op(),
            &vm,
            CaptureRequest {
                memory: MemoryForm::Image,
                discards: None,
                ..capture(&dir)
            },
        )
        .unwrap();
    assert_eq!(held.memory, MemoryForm::Diff);
    assert!(node.backend.memory_diff_layout(&dir).unwrap().is_some());
    assert!(node.backend.memory_image(&dir).unwrap().is_none());
    let owned = agentrun_chains::round_owned::read_owned(&dir)
        .unwrap()
        .expect("the diff names its runs");
    assert_eq!(owned.len(), 1);
    assert_eq!(owned[0], 0..4096);
    assert!(
        held.files
            .iter()
            .any(|file| file.name == agentrun_chains::round_owned::ROUND_OWNED_FILE)
    );
    assert_eq!(journal(&vm), 1, "a held capture keeps the journal");
    assert!(
        node.backend
            .take_round(op(), &vm, round_in(&node.capture_dir("r2")))
            .is_err(),
        "a held VM takes no round"
    );
    node.backend.resume_held(op(), &vm, &held).unwrap();
    assert_eq!(journal(&vm), 0);
    assert_eq!(vm.state(), VmState::Running);
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_failed_round_ends_the_rounds_as_its_disposition_says() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    // A refused harvest took nothing; the rounds go on.
    node.host
        .inject_for(vm.backend_id(), Fault::RoundFails(Disposition::NotApplied));
    let error = node
        .backend
        .take_round(op(), &vm, round_in(&node.capture_dir("a")))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(journal(&vm), 0);
    assert!(node.backend.takes_rounds(&vm));
    // A harvest whose answer never came: its set is journaled, no later round is taken, and a
    // give back settles it first.
    node.host.inject_for(
        vm.backend_id(),
        Fault::RoundFails(Disposition::Indeterminate),
    );
    let error = node
        .backend
        .take_round(op(), &vm, round_in(&node.capture_dir("b")))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    assert!(!node.backend.takes_rounds(&vm));
    assert_eq!(journal(&vm), 1);
    let error = node
        .backend
        .take_round(op(), &vm, round_in(&node.capture_dir("c")))
        .unwrap_err();
    assert!(error.to_string().contains("unsupported"), "{error}");
    node.host.inject_for(vm.backend_id(), Fault::GiveBackFails);
    assert_eq!(
        node.backend
            .give_back_rounds(op(), &vm)
            .unwrap_err()
            .disposition(),
        Disposition::NotApplied
    );
    assert_eq!(journal(&vm), 1, "a refused give back keeps the journal");
    node.backend.give_back_rounds(op(), &vm).unwrap();
    assert_eq!(journal(&vm), 0);
    assert!(
        !node.backend.takes_rounds(&vm),
        "rounds that failed stay failed"
    );
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_backend_without_rounds_refuses_them_and_an_adoption_keeps_the_journal() {
    let dir = tempfile::Builder::new().prefix("s").tempdir().unwrap();
    let key = OwnerKey::from_bytes([5; 32]);
    let mut off = config(dir.path(), &key);
    off.rounds = false;
    let host = SimHost::new();
    let backend = SimBackend::new(off, host.clone()).unwrap();
    assert!(!backend.capabilities().dirty_tracking);
    let node = Node {
        dir,
        host,
        backend,
        key,
    };
    let description = node.description(linux_spec("/srv/x").unwrap());
    let vm = create(&node, &node.backend, &description).unwrap();
    assert!(!node.backend.takes_rounds(&vm));
    let error = node
        .backend
        .take_round(op(), &vm, round_in(&node.capture_dir("a")))
        .unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);

    let rounds = node.restart();
    let vm2 = create(&node, &rounds, &description).unwrap();
    rounds
        .take_round(op(), &vm2, round_in(&node.capture_dir("b")))
        .unwrap();
    let id = vm2.backend_id();
    drop(vm2);
    let restarted = node.restart();
    let found = restarted.discover().unwrap();
    let found = found.owned.iter().find(|vm| vm.backend_id == id).unwrap();
    let expect = AdoptionExpectation {
        sandbox_id: sandbox(),
        tenant: Some(sandbox().tenant()),
        generation: GENERATION,
        io_engine: None,
        track_dirty_pages: None,
        vmm_uid: None,
        to_end: false,
    };
    let adopted = restarted.adopt(found, &expect).unwrap();
    assert_eq!(journal(&adopted), 1);
    restarted.give_back_rounds(op(), &adopted).unwrap();
    assert_eq!(journal(&adopted), 0);
    restarted.kill(op(), adopted).unwrap();
    node.backend.kill(op(), vm).unwrap();
}

fn chain_spec(dir: &Path) -> VmSpec {
    let base = dir.join("base.img");
    std::fs::File::create(&base)
        .unwrap()
        .set_len(1 << 30)
        .unwrap();
    let drive = agentrun_chains::Drive::new(agentrun_chains::VmDir::at(dir), 0, &dir.join("d0"));
    drive
        .create(
            agentrun_chains::BaseSource::File(&base),
            1 << 30,
            agentrun_chains::WriterOptions::default(),
        )
        .unwrap();
    linux_spec(dir.to_str().unwrap()).unwrap()
}

#[test]
fn a_root_cut_seals_the_writer_while_the_guest_runs() {
    let node = node();
    let chain = node.dir.path().join("deltas");
    std::fs::create_dir_all(&chain).unwrap();
    let description = node.description(chain_spec(&chain));
    let vm = create(&node, &node.backend, &description).unwrap();
    node.backend.index_disks(op(), &vm).unwrap();
    let cut = node.backend.cut_root(op(), &vm).unwrap();
    assert_eq!(vm.state(), VmState::Running);
    assert!(agentrun_chains::writer::is_sealed(cut.sealed.as_path()).unwrap());
    assert!(cut.writer.as_path().ends_with("drive-0.1.cow"));
    let next = node.backend.cut_root(op(), &vm).unwrap();
    assert!(next.writer.as_path().ends_with("drive-0.2.cow"));
    node.backend.index_disks(op(), &vm).unwrap();
    node.host.inject_for(vm.backend_id(), Fault::CutFails);
    assert_eq!(
        node.backend.cut_root(op(), &vm).unwrap_err().disposition(),
        Disposition::NotApplied
    );
    let chain_now = agentrun_chains::DiskChain::from_head(
        &chain,
        next.sealed.as_path().file_name().unwrap().to_str().unwrap(),
    )
    .unwrap();
    assert_eq!(chain_now.sealed().len(), 2);
    node.backend.kill(op(), vm).unwrap();
}

/// [`chain_spec`] with a writable data disk on a chain of its own, over the base name that a
/// disk that keeps versions has in every VM.
fn two_chain_spec(dir: &Path) -> VmSpec {
    let mut spec = chain_spec(dir);
    let base = dir.join("data.img");
    std::fs::File::create(&base)
        .unwrap()
        .set_len(1 << 26)
        .unwrap();
    let drive = agentrun_chains::Drive::new(agentrun_chains::VmDir::at(dir), 5, &dir.join("d5"));
    let writer = drive
        .create_versioned(&base, 1 << 26, agentrun_chains::WriterOptions::default())
        .unwrap();
    spec.data_disks.push(agentrun_vmm_ir::DataDisk {
        path: agentrun_vmm_ir::HostPath::from_path(&writer.path).unwrap(),
        size_bytes: 1 << 26,
        read_only: false,
        scratch: false,
        keeps_versions: false,
        block_size: agentrun_vmm_ir::BlockSize::B4096,
    });
    spec
}

/// The indexes of the root's and the data disk's drives.
fn root_and_data(description: &VmDescription) -> (usize, usize) {
    let layout = description.layout();
    let of = |wanted: fn(&agentrun_vmm_ir::DriveRole) -> bool| {
        layout
            .drives()
            .iter()
            .find(|slot| wanted(&slot.role))
            .unwrap()
            .index
    };
    (
        of(|role| matches!(role, agentrun_vmm_ir::DriveRole::TemplateDisk)),
        of(|role| matches!(role, agentrun_vmm_ir::DriveRole::DataDisk { .. })),
    )
}

fn request(drive: usize, sealed: &str) -> DiskCutRequest {
    DiskCutRequest {
        drive,
        sealed: sealed.to_owned(),
    }
}

fn sealed_count(dir: &Path, head: &str) -> usize {
    agentrun_chains::DiskChain::from_head(dir, head)
        .unwrap()
        .sealed()
        .len()
}

#[test]
fn a_cut_of_a_data_disk_seals_it_under_the_name_given_and_answers_its_chain() {
    let node = node();
    let chain = node.dir.path().join("deltas");
    std::fs::create_dir_all(&chain).unwrap();
    // A cut names its files without a link on the way, as a temporary directory may have one.
    let chain = std::fs::canonicalize(chain).unwrap();
    let description = node.description(two_chain_spec(&chain));
    let (root, data) = root_and_data(&description);
    let vm = create(&node, &node.backend, &description).unwrap();
    let cuts = node
        .backend
        .cut_disks(op(), &vm, &[request(data, "v1.d5.cow")])
        .unwrap();
    assert_eq!(vm.state(), VmState::Running);
    let [cut] = cuts.as_slice() else {
        panic!("one disk was asked for");
    };
    assert_eq!(cut.drive, data);
    assert_eq!(cut.sealed.as_path(), chain.join("v1.d5.cow"));
    assert!(agentrun_chains::writer::is_sealed(cut.sealed.as_path()).unwrap());
    assert!(cut.writer.as_path().ends_with("drive-5.1.cow"));
    assert!(!agentrun_chains::writer::is_sealed(cut.writer.as_path()).unwrap());
    assert_eq!(cut.size_bytes, 1 << 26);
    assert_eq!(
        cut.base,
        CutBase::File(agentrun_vmm_ir::HostPath::from_path(&chain.join("versioned.base")).unwrap())
    );
    assert!(cut.takes_folds);
    // The root was not touched.
    assert!(!agentrun_chains::writer::is_sealed(&chain.join("drive-0.cow")).unwrap());
    // A sealed name stands for one content: it is refused a second time, and nothing is cut.
    for again in [
        vec![request(data, "v1.d5.cow")],
        vec![request(root, "v2.d0.cow"), request(data, "v1.d5.cow")],
        vec![request(data, "v3.d5.cow"), request(data, "v4.d5.cow")],
        vec![request(root, "v5.cow"), request(data, "v5.cow")],
    ] {
        let error = node.backend.cut_disks(op(), &vm, &again).unwrap_err();
        assert_eq!(error.disposition(), Disposition::NotApplied);
    }
    assert!(!agentrun_chains::writer::is_sealed(&chain.join("drive-0.cow")).unwrap());
    assert_eq!(sealed_count(&chain, "v1.d5.cow"), 1);
    // A drive that is no chain is refused before any disk is cut.
    let error = node
        .backend
        .cut_disks(
            op(),
            &vm,
            &[request(data, "v6.d5.cow"), request(99, "v6.d9.cow")],
        )
        .unwrap_err();
    assert!(error.to_string().contains("drive 99"), "{error}");
    assert!(!chain.join("v6.d5.cow").exists());
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn two_disks_are_cut_in_one_call_and_a_fault_between_them_keeps_the_first() {
    let node = node();
    let chain = node.dir.path().join("deltas");
    std::fs::create_dir_all(&chain).unwrap();
    let description = node.description(two_chain_spec(&chain));
    let (root, data) = root_and_data(&description);
    let vm = create(&node, &node.backend, &description).unwrap();
    let cuts = node
        .backend
        .cut_disks(
            op(),
            &vm,
            &[request(root, "a.d0.cow"), request(data, "a.d5.cow")],
        )
        .unwrap();
    assert_eq!(
        cuts.iter().map(|cut| cut.drive).collect::<Vec<_>>(),
        [root, data]
    );
    assert!(cuts[0].writer.as_path().ends_with("drive-0.1.cow"));
    assert!(cuts[1].writer.as_path().ends_with("drive-5.1.cow"));
    assert!(
        matches!(&cuts[0].base, CutBase::File(base) if base.as_path().ends_with("drive-0.base"))
    );
    // A refusal before the first cut leaves both disks as they were.
    node.host.inject_for(vm.backend_id(), Fault::CutFails);
    let both = [request(root, "b.d0.cow"), request(data, "b.d5.cow")];
    let error = node.backend.cut_disks(op(), &vm, &both).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(!chain.join("b.d0.cow").exists() && !chain.join("b.d5.cow").exists());
    // A fault between the two: the first stands, sealed over all that the guest wrote, and
    // the second disk still has its writer. The call cannot say that nothing happened.
    node.host.inject_for(vm.backend_id(), Fault::LaterCutFails);
    let error = node.backend.cut_disks(op(), &vm, &both).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    assert_eq!(vm.state(), VmState::Running);
    assert_eq!(sealed_count(&chain, "b.d0.cow"), 2);
    assert!(!chain.join("b.d5.cow").exists());
    assert!(!agentrun_chains::writer::is_sealed(&chain.join("drive-5.1.cow")).unwrap());
    // The next call goes on from there, under new names.
    let cuts = node
        .backend
        .cut_disks(
            op(),
            &vm,
            &[request(root, "c.d0.cow"), request(data, "c.d5.cow")],
        )
        .unwrap();
    assert!(cuts[0].writer.as_path().ends_with("drive-0.3.cow"));
    assert!(cuts[1].writer.as_path().ends_with("drive-5.2.cow"));
    assert_eq!(sealed_count(&chain, "c.d0.cow"), 3);
    assert_eq!(sealed_count(&chain, "c.d5.cow"), 2);
    // The root cut is the case of one disk, and counts in the same chain.
    let root_cut = node.backend.cut_root(op(), &vm).unwrap();
    assert!(root_cut.writer.as_path().ends_with("drive-0.4.cow"));

    // Two disks are cut under one stop of the vCPUs, which run again whatever happened: where
    // the stop answered an error nothing is cut, and the resume is made all the same.
    node.host.inject_for(vm.backend_id(), Fault::CutStopFails);
    let both = [request(root, "d.d0.cow"), request(data, "d.d5.cow")];
    let error = node.backend.cut_disks(op(), &vm, &both).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(vm.state(), VmState::Running);
    assert!(!chain.join("d.d0.cow").exists() && !chain.join("d.d5.cow").exists());
    // A resume that fails twice is made a third time.
    for _ in 0..2 {
        node.host.inject_for(vm.backend_id(), Fault::CutResumeFails);
    }
    node.backend.cut_disks(op(), &vm, &both).unwrap();
    assert_eq!(vm.state(), VmState::Running);
    // After three failures the cuts stand, the call cannot say so, and the guest is stopped
    // until somebody resumes it: a VM that says what it is.
    for _ in 0..3 {
        node.host.inject_for(vm.backend_id(), Fault::CutResumeFails);
    }
    let later = [request(root, "e.d0.cow"), request(data, "e.d5.cow")];
    let error = node.backend.cut_disks(op(), &vm, &later).unwrap_err();
    assert_eq!(error.disposition(), Disposition::Indeterminate);
    assert_eq!(vm.state(), VmState::Suspended);
    assert!(chain.join("e.d0.cow").exists() && chain.join("e.d5.cow").exists());
    node.backend.unsuspend(op(), &vm).unwrap();
    assert_eq!(vm.state(), VmState::Running);
    // One disk stops nothing: no fault of the stop is met.
    node.host.inject_for(vm.backend_id(), Fault::CutStopFails);
    node.backend
        .cut_disks(op(), &vm, &[request(data, "f.d5.cow")])
        .unwrap();
    node.backend.kill(op(), vm).unwrap();
}

#[test]
fn a_rebind_records_another_template_in_a_checkpoint() {
    let node = node();
    let vm = create(
        &node,
        &node.backend,
        &node.description(linux_spec("/srv/x").unwrap()),
    )
    .unwrap();
    let dir = node.capture_dir("p");
    node.backend.snapshot(op(), &vm, capture(&dir)).unwrap();
    node.backend
        .rebind_snapshot_template(op(), &dir, "t0a1b2c3/next:2")
        .unwrap();
    let described = node.backend.describe_snapshot(&dir).unwrap().unwrap();
    assert_eq!(described.template, "t0a1b2c3/next:2");
    node.backend.validate_snapshot(&dir).unwrap();
    for (dir, template) in [(dir.as_path(), ""), (node.dir.path(), "t0a1b2c3/x:1")] {
        let error = node
            .backend
            .rebind_snapshot_template(op(), dir, template)
            .unwrap_err();
        assert_eq!(error.disposition(), Disposition::NotApplied);
    }
    node.backend.kill(op(), vm).unwrap();
}
