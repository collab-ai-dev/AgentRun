//! A Firecracker VM's handle and what the driver keeps of it.

use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_domain::SandboxLimits;
use agentrun_identity::BackendId;
use agentrun_vmm_driver::Vm;
use agentrun_vmm_driver::jail::account::VmmAccount;
use agentrun_vmm_driver::jail::cgroup::CgroupLeaf;
use agentrun_vmm_driver::jail::run_dir::RunDir;
use agentrun_vmm_ir::{MemoryState, OwnerManifest, VmDescription};
use parking_lot::Mutex;

use crate::api::{ApiClient, ApiConnection};
use crate::process::VmmProcess;
use crate::rounds::Rounds;

/// Where a VM stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Loaded from a checkpoint; its vCPUs have not run.
    Restored,
    /// Its vCPUs run.
    Running,
    /// Paused by a suspend.
    Suspended,
    /// Paused by a held capture, until it ends or runs again.
    Held,
}

/// A drive a held capture sealed: the guest may not run on it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedDrive {
    /// The drive's index in the layout.
    pub index: usize,
    /// The chain directory of its writer.
    pub chain_dir: PathBuf,
    /// The sealed writer's name in it.
    pub writer: String,
}

/// What a held capture left for `resume_held`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldCapture {
    pub dir: PathBuf,
    pub sealed: Vec<SealedDrive>,
    /// The memory file the capture wrote and where its image starts in it.
    pub memory: PathBuf,
    pub memory_offset: u64,
    /// Where the guest's memory stood before the capture, and whether an earlier capture ran:
    /// a VM run again stands there once more, for it took its pages back and the capture's
    /// files are gone.
    pub stood_on: MemoryState,
    pub captured_before: bool,
}

impl HeldCapture {
    /// This capture as it stands at `dir`: the directory it was written in, or the final name of
    /// that directory where it was written staged (`.<name>.tmp` beside `<name>`), its memory
    /// file's path moved with it; `None` where `dir` is another capture.
    pub fn placed_at(&self, dir: &Path) -> Option<HeldCapture> {
        if self.dir == dir {
            return Some(self.clone());
        }
        let name = dir.file_name()?.to_str()?;
        let staged = self.dir.file_name()?.to_str()?;
        if self.dir.parent() != dir.parent() || staged != format!(".{name}.tmp") {
            return None;
        }
        let memory = match self.memory.strip_prefix(&self.dir) {
            Ok(rest) => dir.join(rest),
            Err(_) => self.memory.clone(),
        };
        Some(HeldCapture {
            dir: dir.to_path_buf(),
            sealed: self.sealed.clone(),
            memory,
            memory_offset: self.memory_offset,
            stood_on: self.stood_on.clone(),
            captured_before: self.captured_before,
        })
    }
}

/// What the driver keeps of a VM, under the VM's own lock.
#[derive(Debug)]
pub(crate) struct VmState {
    /// The owner manifest as last written.
    pub manifest: OwnerManifest,
    pub phase: Phase,
    /// The leaf's `memory.max` as last written.
    pub memory_max_bytes: u64,
    pub rounds: Rounds,
    pub held: Option<HeldCapture>,
    /// Whether a capture ran since the guest booted or was restored.
    pub captured: bool,
    /// A restored guest's checkpoint limits, which `reconnect_io` writes over.
    pub saved_limits: Option<SandboxLimits>,
    /// Whether the guest's answer is still owed to the restore burst count.
    pub unanswered: bool,
    /// Whether the restore advised reading a page at a time.
    pub advised_random: bool,
    /// The numbers of the memory devices the restore was counted on, until its guest answers.
    pub devices: Vec<u64>,
    /// The layers a restore lent the VMM, which it maps guest memory from beside the base:
    /// empty where it lent none, `None` where the driver does not know them (a VM it adopted).
    pub mapped_layers: Option<Vec<crate::written::MappedSource>>,
    /// The connection a restore's load went over, kept for the limiters left to write and the
    /// resume; gone once the guest runs.
    pub loaded: Option<Arc<ApiConnection>>,
}

/// The shared part of a handle.
pub(crate) struct VmInner {
    pub backend_id: BackendId,
    pub run_dir: RunDir,
    pub leaf: CgroupLeaf,
    pub process: Arc<dyn VmmProcess>,
    pub memory_max: Option<File>,
    pub account: Option<VmmAccount>,
    /// The VM's delta directory, which its VMM's ruleset grants: its writers' chain directory,
    /// else the VMM's own directory its start kept. A capture lends the VMM its outputs in its
    /// `capture/`, and a restore links its checkpoint's files into it, on the checkpoint's
    /// filesystem. `None` for an adopted VM with no writer.
    pub delta_dir: Option<PathBuf>,
    pub api: Mutex<ApiClient>,
    pub state: Mutex<VmState>,
    /// Whether the run directory went and the leaf was retired.
    pub released: AtomicBool,
    /// Whether the driver sent the VMM its `SIGKILL`: a VMM that exited without one ended on its
    /// own, and its log says why.
    pub signalled: AtomicBool,
}

impl VmInner {
    /// The client of the VMM's socket where it is now.
    pub fn api(&self) -> ApiClient {
        self.api.lock().clone()
    }

    /// The description at the VM's current size.
    pub fn description(&self) -> VmDescription {
        self.state.lock().manifest.spec.clone()
    }

    /// Marks the VM released; answers whether this call is the first.
    pub fn release_once(&self) -> bool {
        !self.released.swap(true, Ordering::SeqCst)
    }

    /// Sends the VMM `SIGKILL`, marked first as the driver's own.
    pub fn signal(&self) -> std::io::Result<()> {
        self.signalled.store(true, Ordering::SeqCst);
        self.process.kill()
    }

    /// Whether the driver sent the VMM its `SIGKILL`.
    pub fn signalled(&self) -> bool {
        self.signalled.load(Ordering::SeqCst)
    }
}

impl fmt::Debug for VmInner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VmInner")
            .field("backend_id", &self.backend_id)
            .field("run_dir", &self.run_dir.path())
            .field("process", &self.process)
            .finish_non_exhaustive()
    }
}

/// A Firecracker VM's handle. It cannot be copied or cloned.
pub struct FirecrackerVm {
    pub(crate) inner: Arc<VmInner>,
}

impl FirecrackerVm {
    /// The VM's run directory.
    pub fn run_dir(&self) -> &Path {
        self.inner.run_dir.path()
    }

    /// The VMM's API socket where it is now.
    pub fn api_socket(&self) -> PathBuf {
        self.inner.api().socket().to_path_buf()
    }

    /// The VMM's hybrid vsock socket.
    pub fn vsock_socket(&self) -> PathBuf {
        self.inner.run_dir.vsock_socket()
    }

    /// The link the VMM opens drive `index` by: the symlink a cut points at its new writer.
    pub fn drive_link(&self, index: usize) -> PathBuf {
        self.inner
            .run_dir
            .path()
            .join(crate::plan::drive_link(index))
    }

    /// Where the VM stands.
    pub fn phase(&self) -> Phase {
        self.inner.state.lock().phase
    }

    /// The owner manifest as last written.
    pub fn manifest(&self) -> OwnerManifest {
        self.inner.state.lock().manifest.clone()
    }

    /// The rounds taken and not given back.
    pub fn rounds(&self) -> Rounds {
        self.inner.state.lock().rounds.clone()
    }
}

impl Vm for FirecrackerVm {
    fn backend_id(&self) -> BackendId {
        self.inner.backend_id
    }

    fn pid(&self) -> u32 {
        self.inner.process.pid()
    }
}

impl fmt::Debug for FirecrackerVm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FirecrackerVm")
            .field("backend_id", &self.inner.backend_id)
            .field("pid", &self.inner.process.pid())
            .field("phase", &self.inner.state.lock().phase)
            .finish()
    }
}

#[cfg(test)]
#[path = "vm.test.rs"]
mod tests;
