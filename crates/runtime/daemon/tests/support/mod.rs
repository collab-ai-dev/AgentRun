//! A node on the simulated backend, as the engine's tests drive it: a store in a temporary
//! directory, the simulated host that outlives each control process, the node's own link to each
//! simulated guest's agent, and a start assembly over the test VM description.
//!
//! A restart is a new store and a new engine over the same directory and the same host, as a
//! `SIGKILL`ed control process followed by its unit's restart.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_agent_link::LinkConfig;
use agentrun_domain::{MemResize, MemResizeMode, SandboxClass, SandboxLimits, Size, VcpusResize};
use agentrun_error::BoxError;
use agentrun_identity::{
    ArtifactId, BackendId, ExecutionGeneration, InstanceId, NodeId, NodeTag, OperationId,
    SandboxId, SemanticDigest, TenantId, Uuid,
};
use agentrun_launch::Charge;
use agentrun_node::subsystems::{
    GuestAgent, LaidOutRestore, LayeredMemory, LinkedGuest, ResolvedTemplate, RestoreMemory,
    StartAssembly, TemplateHooks,
};
use agentrun_node::{
    CreateRequest, Engine, EngineSettings, LifecyclePolicy, ManualClock, Mutation, StartSource,
};
use agentrun_node_store::StoreIdentity;
use agentrun_vmm_driver::{Capture, MemoryForm};
use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_ir::{RestoreMode, VmDescription, VmSpec};
use agentrun_vmm_simulated::{MEMORY_FILE, SimBackend, SimHost};
use parking_lot::Mutex;

/// The template every test boots.
pub const TEMPLATE: &str = "t0a1b2c3/base:1";

/// The wall clock the tests start at.
pub const START_MS: i64 = 1_800_000_000_000;

/// The tenant of every test sandbox.
pub fn tenant() -> TenantId {
    TenantId::from_value(1_234_567).unwrap()
}

/// A new sandbox ID of the test tenant.
pub fn sandbox() -> SandboxId {
    SandboxId::from_uuid(tenant(), Uuid::now_v7(), NodeTag::from_value(42).unwrap())
}

/// A mutation under a new operation.
pub fn mutation() -> Mutation {
    let operation = OperationId::from_uuid(Uuid::now_v7());
    Mutation {
        operation_id: operation,
        digest: SemanticDigest::of_bytes(operation.to_string().as_bytes()),
        run: None,
    }
}

/// The test assembly: the test VM description under the node's directory; a restore maps the
/// simulated checkpoint's memory, which for a layered one is a base and no file of its own. A run that stands on memory (a restore's, or a booted guest's
/// first image it runs on over) captures layers, as a node over Firecracker does.
#[derive(Debug)]
pub struct SimAssembly {
    pub dir: PathBuf,
    pub hooks: TemplateHooks,
    pub released: Mutex<Vec<(SandboxId, BackendId)>>,
    /// Each sandbox's run, and whether it stands on memory.
    pub runs: Mutex<BTreeMap<SandboxId, (u64, bool)>>,
    /// The runs that hold backings of the remote process, as a restore over served devices
    /// holds them from its layout.
    pub holding: Mutex<Vec<(SandboxId, u64)>>,
    /// The memory of a run whose checkpoint is a layer, from its layout until its start.
    pub layered: Mutex<BTreeMap<(SandboxId, u64), LayeredMemory>>,
}

impl StartAssembly for SimAssembly {
    fn resolve_template(&self, reference: &str) -> Result<ResolvedTemplate, BoxError> {
        if reference != TEMPLATE {
            return Err(BoxError::new(agentrun_node::EngineError::NotFound {
                sandbox: sandbox(),
                location: snafu::location!(),
            }));
        }
        let spec = linux_spec(&self.dir.display().to_string()).unwrap();
        Ok(ResolvedTemplate {
            reference: TEMPLATE.to_owned(),
            identity: Some(serde_json::json!({ "root": "sha256:test" })),
            spec,
            disk_mib: 1_024,
            kernel: None,
            boot_args: "console=off".to_owned(),
            hooks: self.hooks,
            agent_wire: 1,
            network_adapter_profile_version: 1,
        })
    }

    fn lay_out_boot(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        _template: &ResolvedTemplate,
        spec: VmSpec,
        _process: Option<BackendId>,
    ) -> Result<VmSpec, BoxError> {
        self.runs.lock().insert(sandbox, (generation.0, false));
        Ok(spec)
    }

    fn lay_out_restore(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        checkpoint: &Path,
        saved: &VmDescription,
        _process: Option<BackendId>,
        _memory: agentrun_node::flat::PlannedMemory<'_>,
    ) -> Result<LaidOutRestore, BoxError> {
        self.runs.lock().insert(sandbox, (generation.0, true));
        let image = checkpoint.join(MEMORY_FILE);
        if !image.exists() {
            let memory = LayeredMemory {
                base: image.clone(),
                layers: Vec::new(),
                runs: None,
            };
            let run = (sandbox, generation.0);
            self.layered.lock().insert(run, memory);
        }
        Ok(LaidOutRestore {
            spec: saved.spec().clone(),
            memory: RestoreMemory {
                image,
                lineage: Vec::new(),
            },
            mode: RestoreMode::Mmap,
        })
    }

    fn seal(
        &self,
        sandbox: SandboxId,
        capture: &Capture,
    ) -> Result<Option<serde_json::Value>, BoxError> {
        if capture.form.guest_runs_after()
            && let Some((_, stands)) = self.runs.lock().get_mut(&sandbox)
        {
            *stands = true;
        }
        // It keeps no chain: the disks lie in the checkpoint as they are.
        let hold = capture.dir.file_name().unwrap_or_default();
        let held = agentrun_node::subsystems::HeldChains {
            hold: hold.to_string_lossy().into_owned(),
            drives: Vec::new(),
            memory: None,
        };
        Ok(Some(serde_json::to_value(held).unwrap()))
    }

    fn release(&self, sandbox: SandboxId, backend_id: BackendId) -> Result<(), BoxError> {
        self.released.lock().push((sandbox, backend_id));
        Ok(())
    }

    fn holds_backings(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> bool {
        self.holding.lock().contains(&(sandbox, generation.0))
    }

    fn memory_layers(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<LayeredMemory> {
        self.layered.lock().remove(&(sandbox, generation.0))
    }

    fn memory_form(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> MemoryForm {
        match self.runs.lock().get(&sandbox) {
            Some((run, true)) if *run == generation.0 => MemoryForm::Layered,
            _ => MemoryForm::Image,
        }
    }
}

/// A node on the simulated backend.
pub struct Node {
    pub dir: tempfile::TempDir,
    pub host: SimHost,
    pub clock: ManualClock,
    /// The runtime the guest link's exchanges run on; the engine calls the link from its own
    /// threads.
    pub runtime: tokio::runtime::Runtime,
    pub guest: Arc<LinkedGuest>,
    pub assembly: Arc<SimAssembly>,
    pub identity: StoreIdentity,
    pub engine: Option<Engine<SimBackend>>,
    pub settings: EngineSettings,
}

/// The ceiling of a test node.
pub fn ceiling() -> Charge {
    Charge::new(64, 1_000_000, 10_000_000, 100_000_000, 0)
}

impl Node {
    /// A node, started and serving.
    pub fn new() -> Node {
        Node::with_hooks(TemplateHooks::default())
    }

    /// A node whose template's guest holds `hooks`.
    pub fn with_hooks(hooks: TemplateHooks) -> Node {
        let dir = tempfile::Builder::new().prefix("n").tempdir().unwrap();
        let mut settings =
            EngineSettings::new(dir.path(), dir.path().join("run"), dir.path(), ceiling());
        settings.settle_deadline = Duration::from_secs(5);
        settings.resume_release_wait = Duration::from_millis(200);
        settings.seal_retry_gap = Duration::from_millis(1);
        settings.agent_probe_check_bound = Duration::from_millis(500);
        settings.orphan_age_guard = Duration::ZERO;
        let assembly = Arc::new(SimAssembly {
            dir: dir.path().to_path_buf(),
            hooks,
            released: Mutex::new(Vec::new()),
            runs: Mutex::new(BTreeMap::new()),
            holding: Mutex::new(Vec::new()),
            layered: Mutex::default(),
        });
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let guest = Arc::new(LinkedGuest::new(
            runtime.handle().clone(),
            LinkConfig::default(),
        ));
        let mut node = Node {
            identity: StoreIdentity {
                instance: InstanceId::from_uuid(Uuid::now_v7()),
                boot_id: "boot-1".to_owned(),
            },
            host: SimHost::new(),
            clock: ManualClock::new(START_MS),
            runtime,
            guest,
            assembly,
            engine: None,
            settings,
            dir,
        };
        node.boot();
        node
    }

    /// Opens the store, builds the engine over a new backend on the host, and starts it.
    pub fn boot(&mut self) {
        let engine = self.open();
        engine.start().unwrap();
        self.engine = Some(engine);
    }

    /// Opens the store and builds the engine, without recovering.
    pub fn open(&self) -> Engine<SimBackend> {
        agentrun_daemon::dev::open(
            self.settings.clone(),
            agentrun_daemon::dev::DevParts {
                node_id: NodeId::parse("node1").unwrap(),
                store_identity: self.identity.clone(),
                host: self.host.clone(),
                guest: Arc::clone(&self.guest) as Arc<dyn GuestAgent>,
                assembly: Arc::clone(&self.assembly) as Arc<dyn StartAssembly>,
                clock: Arc::new(self.clock.clone()),
                kill_exit_bound: Duration::from_millis(200),
            },
        )
        .unwrap()
    }

    /// The engine.
    pub fn engine(&self) -> &Engine<SimBackend> {
        self.engine.as_ref().unwrap()
    }

    /// The control process dies: nothing it holds runs or writes again; its VMMs run on.
    pub fn crash(&mut self) {
        if let Some(engine) = self.engine.take() {
            engine.halt();
            drop(engine);
        }
    }

    /// A `SIGKILL` of the control process and its restart: inventory, adoption, settling.
    pub fn restart(&mut self) {
        self.crash();
        self.boot();
    }

    /// A create request of a boot of the test template.
    pub fn boot_request(&self, sandbox: SandboxId) -> CreateRequest {
        CreateRequest {
            sandbox_id: sandbox,
            placement_operation_id: None,
            target_instance: Some(self.identity.instance),
            not_after_ms: None,
            budget: Duration::from_secs(30),
            digest: SemanticDigest::of_bytes(sandbox.to_string().as_bytes()),
            source: StartSource::Template {
                reference: TEMPLATE.to_owned(),
            },
            size: None,
            vcpus_resize: None,
            mem_resize: None,
            class: SandboxClass::LatencySensitive,
            limits: SandboxLimits::UNLIMITED,
            lifecycle: LifecyclePolicy::default(),
            labels: BTreeMap::new(),
            metadata: BTreeMap::new(),
            disk_mib: None,
        }
    }

    /// A create request of a resizable boot: 1 to 4 vCPUs and 2 to 4 GiB, starting at 1 vCPU.
    pub fn resizable_request(&self, sandbox: SandboxId) -> CreateRequest {
        let mut request = self.boot_request(sandbox);
        request.size = Some(Size::new(1, 2_048).unwrap());
        request.vcpus_resize = Some(VcpusResize::new(4).unwrap());
        request.mem_resize = Some(MemResize::new(MemResizeMode::GrowAndShrink, 4_096).unwrap());
        request
    }

    /// A create request of a restore of `artifact`.
    pub fn restore_request(&self, sandbox: SandboxId, artifact: ArtifactId) -> CreateRequest {
        let mut request = self.boot_request(sandbox);
        request.source = StartSource::Checkpoint {
            artifact_id: artifact,
        };
        request
    }

    /// Creates a running sandbox.
    pub fn create(&self) -> SandboxId {
        let sandbox = sandbox();
        self.engine().create(self.boot_request(sandbox)).unwrap();
        sandbox
    }

    /// The VMMs the host runs.
    pub fn live_vmms(&self) -> Vec<BackendId> {
        self.host.live()
    }
}

impl Default for Node {
    fn default() -> Self {
        Node::new()
    }
}
