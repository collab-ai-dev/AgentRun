//! A Cloud Hypervisor VM's handle: its process, its leaf, its API, and the record the owner
//! manifest mirrors.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use agentrun_identity::BackendId;
use agentrun_vmm_driver::Vm;
use agentrun_vmm_driver::jail::run_dir::RunDir;
use agentrun_vmm_ir::{OwnerManifest, VmDescription};
use parking_lot::Mutex;

use crate::api::ApiClient;
use crate::host::{LeafControl, VmmProcess};
use crate::rounds::MemoryRounds;

/// Where a VM stands, as the driver last left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmPhase {
    /// Booted, or resumed: the vCPUs run.
    Running,
    /// Restored: the vCPUs wait for `resume_restored`.
    Restored,
    /// Paused by `suspend`.
    Suspended,
    /// Paused by a held capture.
    Held,
}

/// What the driver keeps of a VM beside its handle.
#[derive(Debug)]
pub(crate) struct VmRecord {
    pub(crate) manifest: OwnerManifest,
    pub(crate) rounds: MemoryRounds,
    pub(crate) phase: VmPhase,
    /// The VMM was advised `random` before its restore.
    pub(crate) advised_random: bool,
}

/// A Cloud Hypervisor VM's handle. It cannot be copied.
pub struct ChVm {
    pub(crate) backend_id: BackendId,
    pub(crate) run_dir: RunDir,
    pub(crate) process: Arc<dyn VmmProcess>,
    pub(crate) leaf: Arc<dyn LeafControl>,
    pub(crate) api: ApiClient,
    pub(crate) record: Mutex<Box<VmRecord>>,
}

impl ChVm {
    /// The VM's run directory.
    pub fn run_dir(&self) -> &Path {
        self.run_dir.path()
    }

    /// The client of the VMM's API socket.
    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    /// The VM's description at its current size.
    pub fn description(&self) -> VmDescription {
        self.record.lock().manifest.spec.clone()
    }

    /// The owner manifest as the driver last wrote it.
    pub fn manifest(&self) -> OwnerManifest {
        self.record.lock().manifest.clone()
    }

    /// Where the VM stands.
    pub fn phase(&self) -> VmPhase {
        self.record.lock().phase
    }

    /// The memory rounds taken and held.
    pub fn rounds(&self) -> MemoryRounds {
        self.record.lock().rounds.clone()
    }

    pub(crate) fn set_phase(&self, phase: VmPhase) {
        self.record.lock().phase = phase;
    }
}

impl Vm for ChVm {
    fn backend_id(&self) -> BackendId {
        self.backend_id
    }

    fn pid(&self) -> u32 {
        self.process.pid()
    }
}

impl fmt::Debug for ChVm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChVm")
            .field("backend_id", &self.backend_id)
            .field("pid", &self.process.pid())
            .field("phase", &self.record.lock().phase)
            .finish_non_exhaustive()
    }
}
