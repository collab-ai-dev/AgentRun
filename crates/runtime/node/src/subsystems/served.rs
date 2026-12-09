//! The served runs of the local assembly: a restore of a published closure the node does not
//! hold whole stands on backings of the remote process, its memory on a memory device and each
//! served disk on a read-only device with a writer of its own above it. Each run's backings
//! are opened at its layout and closed when its VMM exits or its start unwinds; the run holds
//! them from the moment each open is asked.

use std::path::PathBuf;
use std::sync::Arc;

use agentrun_artifact_format::DiskChainDocument;
use agentrun_chains::{ExpectedDevice, VmDir, bind_device};
use agentrun_error::BoxError;
use agentrun_identity::{BackendId, ExecutionGeneration, SandboxId};
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::backing::{
    DevicePart, MemoryBackingSpec, MemoryDeviceSpec, Playback, RootfsBackingSpec,
};
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::subsystems::assembly::{RunningClosure, ServedClosure, ServedDisk};
use crate::subsystems::backings::{BackingHold, BackingKind, ServedBackings};

/// The queues of a memory device a restore asks for.
pub const MEMORY_DEVICE_QUEUES: u16 = 4;
/// The depth of each queue of a memory device.
pub const MEMORY_DEVICE_DEPTH: u16 = 64;
/// The largest request of a memory device.
pub const MEMORY_DEVICE_IO_BYTES: u32 = 256 << 10;
/// How long a guest's fault waits for its page.
pub const FAULT_DEADLINE_MS: u64 = 30_000;
/// The pages a memory device's playback warms at most (1 GiB).
pub const PLAYBACK_BUDGET_PAGES: u64 = (1 << 30) / 4096;

/// A part a run's memory device presents: generations `first` to `last` of the closure's memory
/// chain, over `base` where the run maps a base of its own, else over the device of the
/// generations below the part that the part's device presents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PartOpen {
    /// The chain's first generation the part holds.
    pub first: u32,
    /// Its last: the chain's newest.
    pub last: u32,
    /// The base the run maps under the part.
    pub base: Option<PathBuf>,
}

/// The nodes of a run's memory devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MemoryNodes {
    /// The device: the whole chain's, or a part's.
    pub node: PathBuf,
    /// A part's descriptor as the remote process wrote it.
    pub descriptor: Option<PathBuf>,
    /// The device of the generations below a part, where its device presents them.
    pub base: Option<PathBuf>,
}

/// What one run stands on.
#[derive(Debug, Default)]
struct ServedRun {
    memory: Option<(u64, PathBuf, Box<dyn BackingHold>)>,
    roots: Vec<(u32, u64, Box<dyn BackingHold>)>,
    /// The closure its backings serve.
    closure: Option<Arc<ServedClosure>>,
}

/// The runs that stand on backings, by sandbox and generation, and the VMM each one runs in.
#[derive(Debug)]
pub(crate) struct ServedRuns {
    backings: Arc<dyn ServedBackings>,
    runs: Mutex<AHashMap<(SandboxId, u64), ServedRun>>,
    by_backend: Mutex<AHashMap<BackendId, (SandboxId, u64)>>,
}

impl ServedRuns {
    pub(crate) fn new(backings: Arc<dyn ServedBackings>) -> Self {
        ServedRuns {
            backings,
            runs: Mutex::new(AHashMap::new()),
            by_backend: Mutex::new(AHashMap::new()),
        }
    }

    /// Whether backings serve now.
    pub(crate) fn serves(&self) -> bool {
        self.backings.serves()
    }

    /// The read record of the memory device the run of `sandbox` at `generation` stands on, as
    /// its backing publishes it now; none where the run stands on no memory device or the
    /// device keeps no record.
    pub(crate) fn memory_reads(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<Option<agentrun_node_channel::records::backing::MemoryReadRecord>, BoxError> {
        let stands = self
            .runs
            .lock()
            .get(&(sandbox, generation.0))
            .is_some_and(|run| run.memory.is_some());
        if !stands {
            return Ok(None);
        }
        self.backings.memory_reads(sandbox, generation.0)
    }

    /// The read record of the root device the run of `sandbox` at `generation` stands on, as
    /// its backing publishes it now; none where the run stands on no root device or the device
    /// keeps no record.
    pub(crate) fn disk_reads(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Result<Option<agentrun_node_channel::records::backing::DiskReadRecord>, BoxError> {
        let stands = self
            .runs
            .lock()
            .get(&(sandbox, generation.0))
            .is_some_and(|run| !run.roots.is_empty());
        if !stands {
            return Ok(None);
        }
        self.backings.disk_reads(sandbox, generation.0)
    }

    /// The generation of the one run of `sandbox` that stands on a root device, where one does.
    pub(crate) fn root_run(&self, sandbox: SandboxId) -> Option<ExecutionGeneration> {
        let runs = self.runs.lock();
        let mut standing = runs
            .iter()
            .filter(|((of, _), run)| *of == sandbox && !run.roots.is_empty())
            .map(|((_, generation), _)| ExecutionGeneration(*generation));
        let one = standing.next()?;
        standing.next().is_none().then_some(one)
    }

    /// Opens the memory backing of `closure` for the run of `sandbox` at `generation`; answers
    /// the memory device's node.
    pub(crate) fn open_memory(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &ServedClosure,
        playback: Playback,
        part: Option<&PartOpen>,
    ) -> Result<Option<MemoryNodes>, BoxError> {
        let Some(chain) = &closure.memory else {
            return Ok(None);
        };
        self.hold_from_open(sandbox, generation);
        let served = self.backings.open_memory(MemoryBackingSpec {
            version: RecordVersion::CURRENT,
            read_admission: None,
            sandbox,
            execution: generation.0,
            incarnation: String::new(),
            manifest: chain.manifest.clone(),
            source: closure.source.clone(),
            tenant_id: sandbox.tenant(),
            artifact: closure.artifact,
            grants: closure.grants.clone(),
            listener_path: PathBuf::new(),
            state_dir: PathBuf::new(),
            prefetch_pages: 0,
            fault_deadline_ms: FAULT_DEADLINE_MS,
            take_over: None,
            device: Some(MemoryDeviceSpec {
                queues: MEMORY_DEVICE_QUEUES,
                queue_depth: MEMORY_DEVICE_DEPTH,
                max_io_bytes: MEMORY_DEVICE_IO_BYTES,
                resume: None,
                part: part.map(|part| DevicePart {
                    chain: chain.document.to_string(),
                    first: part.first,
                    last: part.last,
                }),
                base: part.and_then(|part| part.base.clone()),
            }),
            playback,
            playback_install: None,
            playback_budget_pages: PLAYBACK_BUDGET_PAGES,
        })?;
        let nodes = MemoryNodes {
            node: served.node.clone(),
            descriptor: served.descriptor,
            base: served.base,
        };
        let mut runs = self.runs.lock();
        let run = runs.entry((sandbox, generation.0)).or_default();
        run.memory = Some((served.backing, served.node, served.hold));
        run.closure.get_or_insert_with(|| Arc::new(closure.clone()));
        Ok(Some(nodes))
    }

    /// Each run that stands on backings, with the closure they serve, whether it maps the
    /// memory device, and the drives of its root devices.
    pub(crate) fn running_closures(&self) -> Vec<RunningClosure> {
        self.runs
            .lock()
            .iter()
            .filter_map(|((sandbox, _), run)| {
                run.closure.as_ref().map(|closure| RunningClosure {
                    sandbox: *sandbox,
                    closure: Arc::clone(closure),
                    memory: run.memory.is_some(),
                    drives: run.roots.iter().map(|(drive, _, _)| *drive).collect(),
                })
            })
            .collect()
    }

    /// Opens the root backing of `disk` for the run of `sandbox` at `generation`, binds its
    /// device into `vm` as the drive's base and answers the base for the drive's writer. The
    /// descriptor names the assembly of the chain the device serves; a manifest that does not
    /// decode as a disk chain names its own digest.
    pub(crate) fn open_disk(
        &self,
        vm: &VmDir,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        closure: &ServedClosure,
        disk: &ServedDisk,
    ) -> Result<String, BoxError> {
        self.hold_from_open(sandbox, generation);
        let served = self.backings.open_root(RootfsBackingSpec {
            version: RecordVersion::CURRENT,
            read_admission: None,
            sandbox,
            execution: generation.0,
            incarnation: String::new(),
            manifest: disk.chain.manifest.clone(),
            source: closure.source.clone(),
            tenant_id: sandbox.tenant(),
            artifact: closure.artifact,
            grants: closure.grants.clone(),
            owner_path: PathBuf::new(),
            playback_budget_bytes: 0,
            boot_hint: Vec::new(),
            held_base: None,
            lowers: Vec::new(),
            image_reads: None,
            device_root: None,
        })?;
        let content = DiskChainDocument::decode(disk.chain.manifest.as_bytes())
            .map(|document| *document.assembly_digest().as_bytes())
            .unwrap_or(*disk.chain.document.as_bytes());
        let bound = bind_device(
            vm,
            disk.drive,
            &served.node,
            ExpectedDevice {
                device_number: served.device.device_number,
                size: served.device.size,
                disk_sequence: served.device.disk_sequence,
            },
            content,
        );
        let backing = served.backing;
        {
            let mut runs = self.runs.lock();
            let run = runs.entry((sandbox, generation.0)).or_default();
            run.roots.push((disk.drive, backing, served.hold));
            run.closure.get_or_insert_with(|| Arc::new(closure.clone()));
        }
        bound.map_err(BoxError::new)
    }

    /// The memory device the run of `sandbox` at `generation` maps.
    pub(crate) fn memory_node(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
    ) -> Option<PathBuf> {
        self.runs
            .lock()
            .get(&(sandbox, generation.0))
            .and_then(|run| run.memory.as_ref().map(|(_, node, _)| node.clone()))
    }

    /// The VMM `backend_id` runs the run of `sandbox` at `generation`.
    pub(crate) fn launched(
        &self,
        sandbox: SandboxId,
        generation: ExecutionGeneration,
        backend_id: BackendId,
    ) {
        if self.runs.lock().contains_key(&(sandbox, generation.0)) {
            self.by_backend
                .lock()
                .insert(backend_id, (sandbox, generation.0));
        }
    }

    /// Closes every backing of the run of `sandbox` at `execution`. The run's holds go first:
    /// the remote process deletes a device only once every open of it is closed, and a root
    /// backing's hold is the node's own open of its device.
    pub(crate) fn close_run(&self, sandbox: SandboxId, execution: u64) {
        let Some(run) = self.runs.lock().remove(&(sandbox, execution)) else {
            return;
        };
        let memory = run.memory.map(|(backing, _, _)| backing);
        // One root backing serves an execution: its disks share its device.
        let root = run.roots.first().map(|(_, backing, _)| *backing);
        drop(run.roots);
        if let Some(backing) = memory {
            self.close(BackingKind::Memory, sandbox, execution, backing);
        }
        if let Some(backing) = root {
            self.close(BackingKind::Rootfs, sandbox, execution, backing);
        }
    }

    fn close(&self, kind: BackingKind, sandbox: SandboxId, execution: u64, backing: u64) {
        if let Err(error) = self.backings.close(kind, sandbox, execution, Some(backing)) {
            // The keeper closes what no execution of the node holds on its next pass.
            tracing::warn!(%sandbox, execution, ?kind, %error, "a backing was not closed");
        }
    }

    /// The VMM `backend_id` exited: its run's backings close.
    pub(crate) fn release(&self, backend_id: BackendId) {
        if let Some((sandbox, execution)) = self.by_backend.lock().remove(&backend_id) {
            self.close_run(sandbox, execution);
        }
    }

    /// Holds the run of `sandbox` at `generation` from the open of its first backing on: the
    /// remote process lists a backing while its open runs, and the keeper closes each listed
    /// backing no run holds. A lay-out that fails closes the run, and the hold goes with it.
    fn hold_from_open(&self, sandbox: SandboxId, generation: ExecutionGeneration) {
        self.runs.lock().entry((sandbox, generation.0)).or_default();
    }

    /// Whether the run of `sandbox` at `generation` holds backings it opened: from its layout
    /// until its VMM exits or its start unwinds, whatever its row's state.
    pub(crate) fn holds(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> bool {
        self.runs.lock().contains_key(&(sandbox, generation.0))
    }

    /// Whether a backing of the run of `sandbox` at `generation` ended.
    pub(crate) fn ended(&self, sandbox: SandboxId, generation: ExecutionGeneration) -> bool {
        self.runs
            .lock()
            .get(&(sandbox, generation.0))
            .is_some_and(|run| {
                run.memory.as_ref().is_some_and(|(_, _, hold)| hold.ended())
                    || run.roots.iter().any(|(_, _, hold)| hold.ended())
            })
    }
}

#[cfg(test)]
#[path = "served.test.rs"]
mod tests;
