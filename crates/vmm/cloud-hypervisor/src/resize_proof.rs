//! The start-up proofs of a resize on Cloud Hypervisor.
//!
//! - vCPU resize is decided with no VM: the binary lists `vcpu_cgroup`, the host kernel moves a
//!   thread into a threaded cgroup by its own write of `0` to `cgroup.threads`, and a scratch leaf
//!   of the node's tree takes a threaded `vcpus` child with the `cpu` controller
//!   ([`threaded_cpu`]). A vCPU thread whose move still fails stops before its first guest
//!   instruction and fails its VM, not the node.
//! - Memory grow and shrink are proved with one VM ([`prove_memory_resize_on`]): one vCPU,
//!   128 MiB of boot memory and a virtio-mem region of one 128 MiB step, booted on the node's
//!   kernel with no disk (its kernel waits for its root forever, once every driver probed). The
//!   step is plugged and unplugged again, each read through `vm.info`.
//!
//! The answers become the driver's proofs ([`CloudHypervisorDriver::set_proofs`]): until they
//! do, a VM that needs one is refused at its create.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_domain::MEMORY_STEP_MIB;
use agentrun_vmm_driver::jail::cgroup::{CgroupLeaf, CgroupTree};
use agentrun_vmm_driver::proofs::CloudHypervisorFacts;
use agentrun_vmm_driver::vmm_log::{VMM_LOG_FILE, warn_tail};
use agentrun_vmm_ir::HostProofs;

use crate::api::ApiClient;
use crate::api::endpoint;
use crate::api::model::{
    ConsoleConfig, ConsoleMode, CoreScheduling, CpusConfig, HotplugMethod, MemoryConfig,
    PayloadConfig, ResizeBody, RngConfig, VmConfig, VmInfo, VsockConfig,
};
use crate::driver::{CloudHypervisorDriver, Inner, with_causes};
use crate::spawn::staged_vsock_socket;
use crate::translate::{GUEST_CID, RNG_SOURCE};

/// The binary feature by which each vCPU thread moves itself into the child lent to it.
pub const VCPU_CGROUP_FEATURE: &str = "vcpu_cgroup";
/// The scratch leaf the vCPU proof makes under the tree's `vms/`, and removes.
pub const SCRATCH_LEAF: &str = "vcpu-proof";
/// The proof VM's vCPUs.
pub const PROOF_VCPUS: u32 = 1;
/// The proof VM's boot memory, in MiB.
pub const PROOF_BOOT_MIB: u64 = 128;
/// The step the proof plugs and unplugs, in MiB: the whole of its region.
pub const PROOF_STEP_MIB: u64 = MEMORY_STEP_MIB;
/// How long the guest has, from the first `vm.resize`, to boot to its virtio-mem driver.
pub const PROOF_BOOT_BOUND: Duration = Duration::from_secs(10);
/// How long each step may take.
pub const PROOF_STEP_BOUND: Duration = Duration::from_secs(5);
/// How often the plugged size is read: the poll a real resize uses.
const PROOF_POLL: Duration = Duration::from_millis(5);
/// The proof guest's command line: the shared proof prefix (no console, a kernel that stops at
/// a panic without rebooting, no AT keyboard probe), a root it waits for forever, and plugged
/// memory onlined movable, so the step can be unplugged again.
pub const PROOF_BOOT_ARGS: &str =
    "console=off panic=0 i8042.dumbkbd root=/dev/vda rootwait memhp_default_state=online_movable";

const MIB: u64 = 1 << 20;

/// What the memory resize proof found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryAnswer {
    /// A running guest plugged one step within its bound.
    pub grow: bool,
    /// It unplugged the step again within its bound.
    pub shrink: bool,
    /// What was found, or why the proof failed.
    pub found: String,
    /// The answer is the guest kernel's, and a node keeps it: both steps held, or the step plugged
    /// and not one block of it was given back, as with a kernel that lacks the option. A guest
    /// that plugged nothing may be one that a slow host has not booted yet: that, and what was
    /// left half done, is proved again at the next start.
    pub is_final: bool,
}

impl MemoryAnswer {
    /// A proof that proved nothing, and is run again at the next start.
    pub fn failed(found: impl Into<String>) -> Self {
        MemoryAnswer {
            grow: false,
            shrink: false,
            found: found.into(),
            is_final: false,
        }
    }

    /// What the node tells its operator where the proof did not prove both.
    pub fn hint(&self) -> Option<&'static str> {
        if !self.grow {
            Some(
                "this node resizes no guest's memory: the guest kernel needs CONFIG_VIRTIO_MEM \
                 and CONFIG_MEMORY_HOTPLUG",
            )
        } else if !self.shrink {
            Some(
                "this node grows guests' memory and shrinks none: the guest kernel needs \
                 CONFIG_MEMORY_HOTREMOVE",
            )
        } else {
            None
        }
    }
}

/// The verdict of the memory proof over a booted guest from the MiB plugged after the grow and
/// after the shrink (`None` where none was read, or the step was not asked), and whether its VMM
/// had `exited` by then: what a VMM that exited did not prove is not kept.
pub fn memory_verdict(
    after_grow: Option<u64>,
    after_shrink: Option<u64>,
    exited: bool,
) -> MemoryAnswer {
    let mut answer = guest_verdict(after_grow, after_shrink);
    if exited && !answer.shrink {
        answer.found.push_str("; the proof's VMM exited");
        answer.is_final = false;
    }
    answer
}

fn guest_verdict(after_grow: Option<u64>, after_shrink: Option<u64>) -> MemoryAnswer {
    let shown = |mib: Option<u64>| mib.map_or_else(|| "unknown".to_owned(), |mib| mib.to_string());
    match (after_grow, after_shrink) {
        (Some(grown), Some(0)) if grown >= PROOF_STEP_MIB => MemoryAnswer {
            grow: true,
            shrink: true,
            found: format!("one {PROOF_STEP_MIB} MiB step plugged and unplugged"),
            is_final: true,
        },
        (Some(grown), left) if grown >= PROOF_STEP_MIB => MemoryAnswer {
            grow: true,
            shrink: false,
            found: format!(
                "one {PROOF_STEP_MIB} MiB step plugged; {} MiB stayed plugged {} s after the \
                 unplug was asked",
                shown(left),
                PROOF_STEP_BOUND.as_secs()
            ),
            is_final: left == Some(grown),
        },
        (grown, _) => MemoryAnswer::failed(format!(
            "{} MiB of a {PROOF_STEP_MIB} MiB step plugged within {} s of the boot",
            shown(grown),
            (PROOF_BOOT_BOUND + PROOF_STEP_BOUND).as_secs()
        )),
    }
}

/// The MiB of its region a guest has plugged: what `vm.info` counts it as holding, above the
/// proof's boot memory. The proof's VM has no balloon.
pub fn plugged_mib(info: &VmInfo) -> Option<u64> {
    let actual = info.memory_actual_size?;
    Some((actual / MIB).saturating_sub(PROOF_BOOT_MIB))
}

/// The proof VM's configuration: one vCPU, 128 MiB of boot memory and a virtio-mem region of
/// one step, `kernel` booted with [`PROOF_BOOT_ARGS`], no disk, no balloon, and the vsock and
/// entropy device every VM of the driver has.
pub fn proof_vm_config(
    kernel: &Path,
    vsock_socket: PathBuf,
    max_phys_bits: Option<u8>,
) -> VmConfig {
    VmConfig {
        cpus: CpusConfig {
            boot_vcpus: PROOF_VCPUS,
            max_vcpus: PROOF_VCPUS,
            kvm_hyperv: false,
            max_phys_bits,
            profile: None,
            core_scheduling: CoreScheduling::Off,
            cpuid_overrides: Vec::new(),
        },
        memory: MemoryConfig {
            size: PROOF_BOOT_MIB * MIB,
            mergeable: false,
            shared: false,
            hugepages: false,
            prefault: false,
            thp: false,
            hotplug_method: Some(HotplugMethod::VirtioMem),
            hotplug_size: Some(PROOF_STEP_MIB * MIB),
            hotplugged_size: None,
        },
        payload: PayloadConfig {
            kernel: Some(kernel.to_path_buf()),
            firmware: None,
            cmdline: Some(PROOF_BOOT_ARGS.to_owned()),
        },
        disks: Vec::new(),
        pmem: Vec::new(),
        fs: Vec::new(),
        rng: RngConfig {
            src: PathBuf::from(RNG_SOURCE),
        },
        serial: ConsoleConfig {
            mode: ConsoleMode::Null,
        },
        console: ConsoleConfig {
            mode: ConsoleMode::Off,
        },
        vsock: VsockConfig {
            cid: GUEST_CID,
            socket: vsock_socket,
        },
        balloon: None,
        display: None,
        input: Vec::new(),
    }
}

/// Reads `plugged` until what it answers is `reached`, `deadline` passes or the VMM `exited`;
/// answers the last size read.
pub fn poll_plugged(
    plugged: &dyn Fn() -> Option<u64>,
    reached: impl Fn(u64) -> bool,
    deadline: Instant,
    exited: &dyn Fn() -> bool,
) -> Option<u64> {
    let mut last = None;
    loop {
        if let Some(mib) = plugged() {
            last = Some(mib);
            if reached(mib) {
                return last;
            }
        }
        if Instant::now() >= deadline || exited() {
            return last;
        }
        std::thread::sleep(PROOF_POLL);
    }
}

/// The memory resize proof over the API of a VMM that serves no VM yet: `vm.create` with
/// `config`, `vm.boot`, then `vm.resize` up one step at once (the guest's driver takes it as it
/// probes, within the boot's bound and the step's) and back to the boot memory, each step read
/// through `vm.info`. Each request is bounded by `request`; `exited` tells whether the VMM is
/// gone. The caller ends the VMM.
pub fn prove_memory_resize_on(
    api: &ApiClient,
    config: &VmConfig,
    request: Duration,
    exited: &dyn Fn() -> bool,
) -> MemoryAnswer {
    let bound = || Instant::now() + request;
    if let Err(error) = api.put(endpoint::CREATE, config, &[], bound()) {
        return MemoryAnswer::failed(format!("vm.create: {}", with_causes(&error)));
    }
    if let Err(error) = api.put_empty(endpoint::BOOT, &[], bound()) {
        return MemoryAnswer::failed(format!("vm.boot: {}", with_causes(&error)));
    }
    let ask = |plugged_mib: u64| {
        let body = ResizeBody {
            desired_ram: Some((PROOF_BOOT_MIB + plugged_mib) * MIB),
            desired_balloon: None,
        };
        api.put(endpoint::RESIZE, &body, &[], bound()).map(drop)
    };
    let plugged = || {
        api.get::<VmInfo>(endpoint::INFO, bound())
            .ok()
            .as_ref()
            .and_then(plugged_mib)
    };
    if let Err(error) = ask(PROOF_STEP_MIB) {
        return MemoryAnswer::failed(format!("vm.resize: {}", with_causes(&error)));
    }
    let grown = poll_plugged(
        &plugged,
        |mib| mib >= PROOF_STEP_MIB,
        Instant::now() + PROOF_BOOT_BOUND + PROOF_STEP_BOUND,
        exited,
    );
    let shrunk = match grown {
        Some(mib) if mib >= PROOF_STEP_MIB => match ask(0) {
            Ok(()) => poll_plugged(
                &plugged,
                |mib| mib == 0,
                Instant::now() + PROOF_STEP_BOUND,
                exited,
            ),
            Err(_) => None,
        },
        _ => None,
    };
    memory_verdict(grown, shrunk, exited())
}

/// Whether a leaf of `tree` takes a threaded `vcpus` child with the `cpu` controller, as a
/// resizable VM's leaf is made: a scratch leaf is made under `vms/` and removed again.
pub fn threaded_cpu(tree: &CgroupTree) -> Result<(), String> {
    let leaf = CgroupLeaf::at(tree.vms().join(SCRATCH_LEAF));
    // One a stopped start left is removed first: a leaf is made once.
    let _ = leaf.remove();
    let found = leaf
        .make(true)
        .map_err(|error| format!("{}: {error}", leaf.path().display()))
        .and_then(|()| {
            let path = leaf.vcpus().join("cgroup.type");
            let kind = fs::read_to_string(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            if kind.trim() == "threaded" {
                Ok(())
            } else {
                Err(format!("{} reads {:?}", path.display(), kind.trim()))
            }
        });
    if let Err(error) = leaf.remove()
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(
            leaf = %leaf.path().display(),
            %error,
            "the vCPU proof's scratch leaf was not removed"
        );
    }
    found
}

impl Inner {
    /// The proofs each VM is checked against: the settings' until the start-up proofs answer.
    pub(crate) fn proofs(&self) -> HostProofs {
        match self.proofs.read() {
            Ok(proofs) => *proofs,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    /// The memory resize proof on `kernel`, in a VMM spawned as a fixed VM's is (its jail, its
    /// account, a leaf of its own), which is ended before the proof answers.
    fn prove_memory_resize(&self, kernel: &Path) -> MemoryAnswer {
        let taken = match self.spawn(false, None, false) {
            Ok(taken) => taken,
            Err(error) => {
                return MemoryAnswer::failed(format!(
                    "the proof's VMM did not start: {}",
                    with_causes(&error)
                ));
            }
        };
        let memory_max = self
            .config
            .overhead
            .memory_max_bytes(PROOF_BOOT_MIB + PROOF_STEP_MIB, PROOF_VCPUS);
        let answer = match taken.spawned.leaf.write_memory_max(memory_max) {
            Err(error) => MemoryAnswer::failed(format!("the proof's leaf memory.max: {error}")),
            Ok(()) => {
                let config = proof_vm_config(
                    kernel,
                    staged_vsock_socket(&taken.run_dir),
                    self.config.max_phys_bits,
                );
                let process = &taken.spawned.process;
                prove_memory_resize_on(&taken.api, &config, self.config.timeouts.control, &|| {
                    process.exit().status().is_some()
                })
            }
        };
        if !answer.grow {
            warn_tail(
                &taken.backend_id.to_string(),
                "a memory resize proof that plugged nothing",
                &taken.run_dir.vmm_dir().join(VMM_LOG_FILE),
            );
        }
        self.end_units(vec![taken]);
        answer
    }
}

impl CloudHypervisorDriver {
    /// The proofs each VM is checked against.
    pub fn proofs(&self) -> HostProofs {
        self.inner.proofs()
    }

    /// Records what the start-up proofs proved: a VM that needs a feature they did not prove is
    /// refused `unsupported` from now on.
    pub fn set_proofs(&self, proofs: HostProofs) {
        match self.inner.proofs.write() {
            Ok(mut held) => *held = proofs,
            Err(poisoned) => *poisoned.into_inner() = proofs,
        }
    }

    /// The memory resize proof on the guest kernel `kernel`: one VM, booted with no disk, plugs
    /// one 128 MiB step and unplugs it. Its VMM is ended before the proof answers.
    pub fn prove_memory_resize(&self, kernel: &Path) -> MemoryAnswer {
        self.inner.prove_memory_resize(kernel)
    }

    /// What the proofs take of this node: the binary's `vcpu_cgroup`, a threaded `cpu` child
    /// under a scratch leaf of the node's tree, the host kernel, and `memory`, the memory resize
    /// proof's answer.
    pub fn resize_facts(&self, memory: &MemoryAnswer) -> CloudHypervisorFacts {
        let config = &self.inner.config;
        CloudHypervisorFacts {
            vcpu_cgroup_feature: config
                .binary_version
                .missing([VCPU_CGROUP_FEATURE])
                .is_empty(),
            threaded_cpu: threaded_cpu(&config.cgroups),
            kvm_abi: config.kvm_abi,
            memory_grow: memory.grow,
            memory_shrink: memory.shrink,
        }
    }
}

#[cfg(test)]
#[path = "resize_proof.test.rs"]
mod tests;
