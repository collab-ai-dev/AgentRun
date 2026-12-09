//! The vCPU cgroup proof a node runs at start: a VM of two vCPUs in a resizable process whose
//! `vcpus` child is capped at one vCPU, booted on the node's kernel with no drive, must have both
//! vCPU threads in that child and no other VMM thread there (a kernel worker KVM starts from a
//! vCPU thread may share it). The VM never runs a guest's userspace: its kernel stops at its
//! missing root, which leaves its vCPU threads in place. The VM ends before the proof answers.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use agentrun_vmm_driver::jail::run_dir::API_SOCKET;
use agentrun_vmm_ir::{JailNetwork, JailShape};

use crate::api::model::{BootSource, MachineConfig, VcpuCgroup};
use crate::api::{ApiCall, ApiClient};
use crate::driver::FirecrackerDriver;
use crate::process::{LaunchRequest, Launched};

/// How long the whole proof may take.
const PROOF_BOUND: Duration = Duration::from_secs(20);
/// The proof VM's memory.
const PROOF_MEM_MIB: u64 = 128;
/// The proof VM's vCPUs, and the cap of its `vcpus` child.
const PROOF_VCPUS: u32 = 2;
const PROOF_CAP: u32 = 1;
/// The name prefix of a Firecracker vCPU thread, and of every other thread of its own.
const VCPU_THREAD: &str = "fc_vcpu";
const VMM_THREAD: &str = "fc_";

/// What the proof read of the VMM's threads: the thread IDs of its vCPUs, of its other own
/// threads, and of the threads its `vcpus` child holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadPlacement {
    pub vcpus: BTreeSet<u32>,
    pub others: BTreeSet<u32>,
    pub child: BTreeSet<u32>,
}

impl ThreadPlacement {
    /// Reads the threads of process `pid` and of the child whose `cgroup.threads` is
    /// `child_threads`.
    pub fn read(pid: u32, child_threads: &Path) -> std::io::Result<ThreadPlacement> {
        let mut placement = ThreadPlacement::default();
        for entry in fs::read_dir(format!("/proc/{pid}/task"))?.flatten() {
            let Some(tid) = entry
                .file_name()
                .to_str()
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            let comm = fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
            let comm = comm.trim();
            if comm.starts_with(VCPU_THREAD) {
                placement.vcpus.insert(tid);
            } else if tid == pid || comm.starts_with(VMM_THREAD) || comm == "firecracker" {
                placement.others.insert(tid);
            }
        }
        placement.child = fs::read_to_string(child_threads)?
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect();
        Ok(placement)
    }

    /// The proof's verdict over `vcpus` vCPUs: what it found, or why it fails.
    pub fn verdict(&self, vcpus: u32) -> Result<String, String> {
        if self.vcpus.len() != vcpus as usize {
            return Err(format!(
                "the VMM runs {} vCPU threads, not {vcpus}",
                self.vcpus.len()
            ));
        }
        let outside: Vec<&u32> = self.vcpus.difference(&self.child).collect();
        if !outside.is_empty() {
            return Err(format!(
                "vCPU threads {outside:?} are outside the vcpus child"
            ));
        }
        let strays: Vec<&u32> = self.others.intersection(&self.child).collect();
        if !strays.is_empty() {
            return Err(format!(
                "VMM threads {strays:?} that run no vCPU are in the vcpus child"
            ));
        }
        Ok(format!(
            "a VM of {vcpus} vCPUs capped at {PROOF_CAP} has its {} vCPU threads, and no other VMM thread, in its vcpus child",
            self.vcpus.len()
        ))
    }
}

impl FirecrackerDriver {
    /// The vCPU cgroup proof over the kernel `kernel`: what it found, or why it fails. The
    /// proof's VM is ended, its run directory and leaf given back, before it answers.
    pub fn prove_vcpu_cgroup(&self, kernel: &Path) -> Result<String, String> {
        let deadline = Instant::now() + PROOF_BOUND;
        let launched = self
            .host
            .launch(LaunchRequest {
                shape: JailShape::new(JailNetwork::Isolated, true),
                tap_queues: Vec::new(),
                chain_dir: None,
                deadline,
            })
            .map_err(|error| format!("the proof's VMM did not start: {error}"))?;
        let verdict = self.vcpu_proof_on(&launched, kernel, deadline);
        let _ = launched.process.kill();
        let _ = launched.process.exit().wait(self.config.timeouts.kill_exit);
        let _ = launched.run_dir.remove();
        if let Some(dir) = &launched.chain_dir {
            crate::host::remove_chain_dir(dir);
        }
        self.host.retire(launched.leaf.clone(), true);
        verdict
    }

    fn vcpu_proof_on(
        &self,
        launched: &Launched,
        kernel: &Path,
        deadline: Instant,
    ) -> Result<String, String> {
        let bytes = self
            .config
            .overhead
            .memory_max_bytes(PROOF_MEM_MIB, PROOF_VCPUS);
        self.host
            .set_memory_max(&launched.leaf, launched.memory_max.as_ref(), bytes)
            .map_err(|error| format!("the leaf's memory.max: {error}"))?;
        self.host
            .set_vcpu_cap(&launched.leaf, PROOF_CAP)
            .map_err(|error| format!("the vcpus child's cpu.max: {error}"))?;
        let api = ApiClient::new(
            launched.run_dir.vmm_dir().join(API_SOCKET),
            self.config.runtime.clone(),
        );
        let calls = [
            ApiCall::MachineConfig(MachineConfig {
                vcpu_count: PROOF_VCPUS,
                mem_size_mib: PROOF_MEM_MIB,
                smt: false,
                track_dirty_pages: false,
            }),
            ApiCall::VcpuCgroup(VcpuCgroup { confine: true }),
            ApiCall::BootSource(BootSource {
                kernel_image_path: kernel.to_string_lossy().into_owned(),
                // No console, and a kernel that stops at its missing root without rebooting.
                boot_args: crate::proofs::PROBE_BOOT_ARGS.to_owned(),
            }),
            ApiCall::InstanceStart,
        ];
        for call in &calls {
            api.call(call, &[], self.config.timeouts.control)
                .map_err(|error| format!("{}: {error}", call.name()))?;
        }
        let child = launched.leaf.vcpu_threads();
        let mut last = Err("no thread was read".to_owned());
        while Instant::now() < deadline {
            let placement = ThreadPlacement::read(launched.process.pid(), &child)
                .map_err(|error| format!("read the VMM's threads: {error}"))?;
            last = placement.verdict(PROOF_VCPUS);
            if last.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        last
    }
}

#[cfg(test)]
#[path = "vcpu_proof.test.rs"]
mod tests;
