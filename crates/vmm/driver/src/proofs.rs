//! The host proofs a node's decided capabilities give: what the capability matrix offers only
//! after a proof at start.

use agentrun_capability::{HostCapabilities, HostCapability};
use agentrun_vmm_ir::{HostProofs, KvmAbiClass};

/// The proofs of a Firecracker node: the vCPU cgroup proof, a plugged and an unplugged memory
/// step, a memory device, pmem over a served block device, and a descriptor of page faults. A feature the process did not
/// decide, or decided off, is unproved, so each VM that needs it is refused `unsupported`.
pub fn firecracker_proofs(capabilities: &HostCapabilities) -> HostProofs {
    let on = |capability| capabilities.is_enabled(capability);
    let grow = on(HostCapability::FirecrackerMemoryHotplug);
    HostProofs {
        vcpu_cgroup: on(HostCapability::FirecrackerVcpuResize),
        memory_grow: grow,
        memory_shrink: grow && on(HostCapability::FirecrackerMemoryUnplug),
        memory_device: on(HostCapability::FirecrackerMemoryDevice),
        pmem_over_served_device: on(HostCapability::FirecrackerPmemDevice),
        pager: on(HostCapability::Userfaultfd),
    }
}

/// The first host kernel on which a thread moves itself into a threaded cgroup through a
/// `cgroup.threads` another process opened, by writing `0`: how a vCPU thread joins its child.
pub const VCPU_SELF_MOVE_KERNEL: (u32, u32) = (6, 0);

/// What a Cloud Hypervisor node finds at its start of the host, its binary and its kernel: the
/// facts of a vCPU resize, found with no VM, and the answer of the memory resize proof, which
/// boots one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudHypervisorFacts {
    /// The qualified binary lists `vcpu_cgroup`: each vCPU thread moves itself into the child
    /// lent to it before its first guest instruction.
    pub vcpu_cgroup_feature: bool,
    /// A leaf of the node's tree takes a threaded `vcpus` child with the `cpu` controller, or why
    /// it does not.
    pub threaded_cpu: Result<(), String>,
    /// The host kernel's KVM ABI class, which names its release.
    pub kvm_abi: KvmAbiClass,
    /// A running guest plugged one memory step.
    pub memory_grow: bool,
    /// It unplugged the step again.
    pub memory_shrink: bool,
}

impl CloudHypervisorFacts {
    /// Whether a resizable VM may start: what was found, or why not.
    pub fn vcpu_resize(&self) -> Result<String, String> {
        if !self.vcpu_cgroup_feature {
            return Err("the binary does not list vcpu_cgroup".to_owned());
        }
        let (major, minor) = match self.kvm_abi {
            KvmAbiClass::Linux { major, minor, .. } => (major, minor),
            KvmAbiClass::None => return Err("the host runs no Linux KVM".to_owned()),
        };
        if (major, minor) < VCPU_SELF_MOVE_KERNEL {
            let (want_major, want_minor) = VCPU_SELF_MOVE_KERNEL;
            return Err(format!(
                "Linux {major}.{minor} moves no thread into a threaded cgroup by writing 0 to its \
                 cgroup.threads; Linux {want_major}.{want_minor} does"
            ));
        }
        if let Err(why) = &self.threaded_cpu {
            return Err(format!("the node's cgroup tree: {why}"));
        }
        Ok(format!(
            "the binary lists vcpu_cgroup, Linux {major}.{minor} moves a thread into a threaded \
             cgroup, and a leaf takes a threaded vcpus child with the cpu controller"
        ))
    }
}

/// The proofs of a Cloud Hypervisor node: the vCPU cgroup from the binary's `vcpu_cgroup`, a
/// threaded `cpu` controller under the node's leaves and the host kernel, with no VM (a vCPU
/// thread whose move fails stops before its first guest instruction, and the VM fails); a grow
/// and a shrink from the memory resize proof, a shrink only with the grow. The backend offers a
/// memory device and pmem over a served device with no proof, and no pager, so none is proved here.
pub fn cloud_hypervisor_proofs(facts: &CloudHypervisorFacts) -> HostProofs {
    HostProofs {
        vcpu_cgroup: facts.vcpu_resize().is_ok(),
        memory_grow: facts.memory_grow,
        memory_shrink: facts.memory_grow && facts.memory_shrink,
        memory_device: false,
        pmem_over_served_device: false,
        pager: false,
    }
}

/// A proof's answer as a node keeps it, for the binary and kernel its key names.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct KeptProof {
    pub key: String,
    pub proved: bool,
    pub found: String,
}

/// The key of `files`: each one's path, size and modification time, in order.
fn files_key(files: &[&std::path::Path]) -> std::io::Result<String> {
    let mut key = String::new();
    for path in files {
        let meta = std::fs::metadata(path)?;
        let modified = meta
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        key.push_str(&format!("{}:{}:{modified};", path.display(), meta.len()));
    }
    Ok(key)
}

/// The answer kept at `file` for `key`, where one is.
pub fn kept_answer(file: &std::path::Path, key: &str) -> Option<KeptProof> {
    let kept: KeptProof = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    (kept.key == key).then_some(kept)
}

/// Keeps `answer` at `file`.
pub fn keep_answer(file: &std::path::Path, answer: &KeptProof) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec(answer).map_err(std::io::Error::other)?;
    let staged = file.with_extension("tmp");
    std::fs::write(&staged, bytes)?;
    std::fs::rename(&staged, file)
}

/// The key a start-up proof's answer is kept under: `files` (the binary, and for a proof that
/// boots a guest its kernel and tools drive) by path, size and modification time, then the host
/// kernel's release and version and the module that serves its KVM, so a replaced file, a new host
/// kernel, or one that serves its KVM another way is proved again.
pub fn host_answer_key(files: &[&std::path::Path]) -> std::io::Result<String> {
    answer_key_on(files, std::path::Path::new("/sys/module"))
}

fn answer_key_on(files: &[&std::path::Path], modules: &std::path::Path) -> std::io::Result<String> {
    let mut key = files_key(files)?;
    for file in ["/proc/sys/kernel/osrelease", "/proc/sys/kernel/version"] {
        key.push_str(std::fs::read_to_string(file).unwrap_or_default().trim());
        key.push(';');
    }
    for module in ["kvm_pvm", "kvm_intel", "kvm_amd"] {
        if modules.join(module).exists() {
            key.push_str(&format!("kvm={module};"));
        }
    }
    Ok(key)
}

/// How many guests a pmem (DAX) proof runs at once. A host whose KVM fails a guest's access to a
/// DAX mapping fails it at some runs only (a nested host let one guest in nine through), and an
/// answer that held is kept, so one guest's luck would have the node lose tenants' guests later.
const PMEM_PROOF_GUESTS: usize = 4;

/// Runs `guest` for each guest of a pmem (DAX) proof at once, each with a directory of its own
/// under `dir`, and answers what the first found where every one held, else why one failed.
pub fn every_pmem_guest(
    dir: &std::path::Path,
    guest: impl Fn(&std::path::Path) -> Result<String, String> + Sync,
) -> Result<String, String> {
    let answers = std::thread::scope(|scope| {
        let running: Vec<_> = (0..PMEM_PROOF_GUESTS)
            .map(|number| {
                let (dir, guest) = (dir.join(number.to_string()), &guest);
                scope.spawn(move || guest(&dir))
            })
            .collect();
        running
            .into_iter()
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|_| Err("a proof guest's thread failed".to_owned()))
            })
            .collect::<Result<Vec<String>, String>>()
    })?;
    let first = answers.into_iter().next().unwrap_or_default();
    Ok(format!(
        "each of {PMEM_PROOF_GUESTS} guests at once: {first}"
    ))
}

#[cfg(test)]
#[path = "proofs.test.rs"]
mod tests;
