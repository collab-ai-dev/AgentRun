//! The VM description translated into the requests of a boot and of a restore.
//!
//! **Boot**, in order: the machine; the vCPU cgroup of a resizable VM; the qualified CPU
//! template; the hot-plug region of a VM whose memory grows; the boot source; each drive in the
//! layout's order; each pmem image; the vsock; each NIC on its inherited TAP queue; the balloon;
//! `InstanceStart`.
//!
//! **Restore**, in order: the vCPU cgroup of a resizable VM; the written pages from the VMM's
//! pagemap; the memory layers; the read advice; the load, which never resumes. The limiters are
//! written after the load, before the vCPUs run ([`reconnect_calls`]).
//!
//! Every VMM runs in its run directory, and every drive but a read-only extra disk is named by a
//! bare link name relative to it, so a restored state's saved names resolve to the new VM's own
//! links.

use std::path::PathBuf;

use agentrun_domain::SandboxLimits;
use agentrun_vmm_driver::boot_line::{self, BootLine};
use agentrun_vmm_driver::jail::descriptors::CHILD_FIRST_FD;
use agentrun_vmm_ir::{
    DeviceLayout, DriveRole, DriveSlot, GuestOs, PmemRole, PmemSlot, Root, VmDescription,
};

use crate::api::ApiCall;
use crate::api::model::{
    Balloon, BootSource, Drive, DriveEngine, DriveUpdate, HotplugMemory, HugePages, MachineConfig,
    MemBackend, MemBackendType, MemoryLayers, MemoryReadAdvice, NetworkInterface,
    NetworkInterfaceUpdate, NetworkOverride, Pmem, ReadAdvice, SnapshotLoad, Topology, VcpuCgroup,
    Vsock, VsockOverride, WrittenPages, WrittenPagesSource,
};
use crate::error::{FirecrackerError, Result};
use crate::limits;

/// The vsock's guest CID.
pub const GUEST_CID: u32 = 3;
/// Where the VMM makes its vsock socket, relative to its run directory; the node moves it.
pub const VSOCK_MADE_AT: &str = "vmm/vsock.sock";
/// The block size of every drive.
pub const BLOCK_SIZE: u32 = 4096;
/// The hot-plug region's block, in MiB.
pub const HOTPLUG_BLOCK_MIB: u64 = 2;
/// The hot-plug region's slot, in MiB.
pub const HOTPLUG_SLOT_MIB: u64 = 128;
/// The longest kernel command line Firecracker holds, its NUL included.
pub const MAX_CMDLINE_BYTES: usize = 2048;
/// What Firecracker appends for the read-only root drive.
pub const FIRECRACKER_ROOT_SUFFIX: &str = " root=/dev/vda ro";
/// The state file a restore links into the VM's delta directory.
pub const RESTORE_STATE: &str = "restore.vmstate";
/// The memory image a restore links into the VM's delta directory.
pub const RESTORE_MEMORY: &str = "restore.memory";
/// The node of a restore's memory device in the run directory.
pub const RESTORE_MEMORY_DEVICE: &str = "restore.memory-device";
/// The link of a restore's pager's socket in the run directory: a name of its own there, as the
/// socket's own path may be longer than an address holds.
pub const RESTORE_PAGER: &str = "restore.pager";

/// The link name of drive `index` in the run directory.
pub fn drive_link(index: usize) -> String {
    format!("d{index}")
}

/// The ID of a pmem device: the mounted image `lower`, each layer `layer_<i>`, a pmem root
/// `root`.
pub fn pmem_id(slot: &PmemSlot) -> String {
    match slot.role {
        PmemRole::OverlayImage { position: 0 } => "lower".into(),
        PmemRole::OverlayImage { position } => format!("layer_{position}"),
        PmemRole::Root => "root".into(),
    }
}

/// The link name of a pmem device in the run directory.
pub fn pmem_link(slot: &PmemSlot) -> String {
    format!("pmem-{}", pmem_id(slot))
}

/// The interface ID of NIC `index`.
pub fn iface_id(index: usize) -> String {
    format!("eth{index}")
}

/// The descriptor NIC `index`'s TAP queue is given at: the first NIC's at 3, then one per NIC.
pub fn tap_fd(index: usize) -> i32 {
    CHILD_FIRST_FD.saturating_add(i32::try_from(index).unwrap_or(i32::MAX - CHILD_FIRST_FD))
}

/// A link the driver makes in the run directory before the VMM opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The name in the run directory.
    pub name: String,
    /// The file it points at.
    pub target: PathBuf,
}

/// What the requests are built with besides the description.
#[derive(Clone, Copy, Debug)]
pub struct DriveOptions {
    /// The engine of raw drives.
    pub raw_engine: DriveEngine,
    /// Writable drives offer discard.
    pub discard: bool,
    /// The optimal I/O size, in blocks.
    pub opt_io_blocks: u32,
    /// The most queues of a writable delta drive.
    pub disk_queues: u16,
}

/// The links of a VM's drives and pmem devices: every drive but a read-only data disk, and every
/// pmem image.
pub fn links(layout: &DeviceLayout) -> Vec<Link> {
    let drives = layout
        .drives()
        .iter()
        .filter(|slot| linked(slot))
        .map(|slot| Link {
            name: drive_link(slot.index),
            target: slot.path.as_path().to_path_buf(),
        });
    let pmem = layout.pmem().iter().map(|slot| Link {
        name: pmem_link(slot),
        target: slot.path.as_path().to_path_buf(),
    });
    drives.chain(pmem).collect()
}

/// Whether a drive is named by its link: a read-only extra disk keeps its absolute path.
fn linked(slot: &DriveSlot) -> bool {
    !(matches!(slot.role, DriveRole::DataDisk { .. }) && slot.read_only)
}

/// The path a drive's request names.
pub fn drive_path(slot: &DriveSlot) -> String {
    if linked(slot) {
        drive_link(slot.index)
    } else {
        slot.path.as_str().to_string()
    }
}

/// The engine of a drive: a writable delta writer runs on the local COW engine, every other drive
/// on the node's raw engine. `is_delta` reads whether a file is a delta; one that it cannot tell
/// starts no VM.
pub fn drive_engine(
    slot: &DriveSlot,
    raw: DriveEngine,
    is_delta: &dyn Fn(&std::path::Path) -> Result<bool>,
) -> Result<DriveEngine> {
    Ok(if !slot.read_only && is_delta(slot.path.as_path())? {
        DriveEngine::LocalCow
    } else {
        raw
    })
}

/// The request of one drive.
pub fn drive_request(
    slot: &DriveSlot,
    engine: DriveEngine,
    description: &VmDescription,
    options: DriveOptions,
) -> Drive {
    let spec = description.spec();
    let writable = !slot.read_only;
    let queues = u16::try_from(spec.boot.vcpus_max())
        .unwrap_or(u16::MAX)
        .min(options.disk_queues);
    Drive {
        drive_id: slot.drive_id(),
        path_on_host: drive_path(slot),
        is_root_device: slot.role == DriveRole::Tools && spec.runtime.boots_kernel(),
        is_read_only: slot.read_only,
        io_engine: engine,
        rate_limiter: if slot.rate_limited() {
            limits::disk_at_boot(&spec.limits)
        } else {
            None
        },
        num_queues: (engine == DriveEngine::LocalCow && writable && queues > 1).then_some(queues),
        discard: writable && options.discard,
        blk_size: BLOCK_SIZE,
        topology: Topology {
            physical_block_exp: 0,
            alignment_offset: 0,
            min_io_size: 0,
            opt_io_size: options.opt_io_blocks,
        },
    }
}

/// The kernel arguments the device layout fixes, after the node's base: the init, the root and
/// the disk access time; `maxcpus` of a resizable VM; the hot-plug state of a VM whose memory
/// grows; the overlay's lower; Android's word; then the node's own words of `line` (reclaim,
/// page reporting, the kernel features it turns off). The line, with what Firecracker appends,
/// must fit its 2,048 bytes.
pub fn kernel_command_line(
    description: &VmDescription,
    base: &str,
    line: &BootLine,
) -> Result<String> {
    let spec = description.spec();
    let layout = description.layout();
    let mut words: Vec<String> = base.split_ascii_whitespace().map(str::to_string).collect();
    words.push("init=/agentrun/init".into());
    let root = match &spec.root {
        Root::Block { .. } => layout
            .drive(DriveRole::TemplateDisk)
            .map(|slot| format!("block:{}", slot.guest_path())),
        Root::Pmem { .. } => layout
            .pmem()
            .iter()
            .find(|slot| slot.role == PmemRole::Root)
            .map(|slot| format!("pmem:{}", slot.guest_path())),
    };
    let Some(root) = root else {
        return Err(FirecrackerError::refused("the VM's root has no device"));
    };
    words.push(format!("agentrun_root={root}"));
    words.push(format!("agentrun_disk_atime={}", spec.disk_atime.as_str()));
    if let Some(mib) = spec.dev_shm_mib {
        words.push(format!("agentrun_dev_shm={mib}"));
    }
    if spec.boot.resizable() {
        words.push(format!("maxcpus={}", spec.size.vcpus()));
    }
    if spec.boot.mem_max_mib().is_some() {
        let state = if spec.boot.mem_movable() {
            "online_movable"
        } else {
            "online"
        };
        words.push(format!("memhp_default_state={state}"));
    }
    words.extend(layout.lower_args());
    if spec.runtime.os == GuestOs::Android {
        words.push("agentrun_android=1".into());
    }
    words.extend(boot_line::node_words(description, base, line));
    let line = words.join(" ");
    if line.len() + FIRECRACKER_ROOT_SUFFIX.len() + 1 > MAX_CMDLINE_BYTES {
        return Err(FirecrackerError::refused(format!(
            "the kernel command line takes {} bytes with Firecracker's root, above {MAX_CMDLINE_BYTES}",
            line.len() + FIRECRACKER_ROOT_SUFFIX.len() + 1
        )));
    }
    Ok(line)
}

/// What a boot is built with.
#[derive(Clone, Copy, Debug)]
pub struct BootInputs<'a> {
    pub description: &'a VmDescription,
    pub kernel: &'a str,
    pub boot_args: &'a str,
    /// What the line takes from the node after the layout's words.
    pub boot_line: BootLine,
    /// The pinned CPU template's body, where the node qualified a catalog.
    pub cpu_template: Option<&'a serde_json::Value>,
    pub track_dirty_pages: bool,
    pub drives: DriveOptions,
}

/// The requests of a boot, in order.
pub fn boot_calls(
    inputs: BootInputs<'_>,
    is_delta: &dyn Fn(&std::path::Path) -> Result<bool>,
) -> Result<Vec<ApiCall>> {
    let description = inputs.description;
    let spec = description.spec();
    let layout = description.layout();
    let mut calls = vec![ApiCall::MachineConfig(MachineConfig {
        vcpu_count: spec.boot.vcpus_max(),
        mem_size_mib: spec.boot.boot_mem_mib(),
        smt: false,
        track_dirty_pages: inputs.track_dirty_pages,
    })];
    if spec.boot.resizable() {
        calls.push(ApiCall::VcpuCgroup(VcpuCgroup { confine: true }));
    }
    if let Some(template) = inputs.cpu_template {
        calls.push(ApiCall::CpuConfig(template.clone()));
    }
    if let Some(max) = spec.boot.mem_max_mib() {
        calls.push(ApiCall::HotplugMemory(HotplugMemory {
            total_size_mib: max.saturating_sub(spec.boot.boot_mem_mib()),
            block_size_mib: HOTPLUG_BLOCK_MIB,
            slot_size_mib: HOTPLUG_SLOT_MIB,
        }));
    }
    calls.push(ApiCall::BootSource(BootSource {
        kernel_image_path: inputs.kernel.to_string(),
        boot_args: kernel_command_line(description, inputs.boot_args, &inputs.boot_line)?,
    }));
    for slot in layout.drives() {
        let engine = drive_engine(slot, inputs.drives.raw_engine, is_delta)?;
        calls.push(ApiCall::Drive(drive_request(
            slot,
            engine,
            description,
            inputs.drives,
        )));
    }
    for slot in layout.pmem() {
        calls.push(ApiCall::Pmem(Pmem {
            id: pmem_id(slot),
            path_on_host: pmem_link(slot),
            root_device: false,
            read_only: slot.role != PmemRole::Root,
        }));
    }
    calls.push(ApiCall::Vsock(Vsock {
        guest_cid: GUEST_CID,
        uds_path: VSOCK_MADE_AT.into(),
    }));
    for (index, nic) in spec.nics.iter().enumerate() {
        calls.push(ApiCall::NetworkInterface(NetworkInterface {
            iface_id: iface_id(index),
            host_dev_name: format!("fd:{}", tap_fd(index)),
            guest_mac: nic.mac.to_string(),
            tx_rate_limiter: limits::egress_at_boot(&spec.limits),
        }));
    }
    calls.push(ApiCall::Balloon(Balloon {
        amount_mib: 0,
        deflate_on_oom: true,
        stats_polling_interval_s: 0,
        free_page_reporting: true,
        free_page_hinting: spec.free_page_hinting,
    }));
    calls.push(ApiCall::InstanceStart);
    Ok(calls)
}

/// Where a load takes the guest's memory from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadMemory {
    /// A file the VMM maps privately in pieces (an image, a layered memory's base, a device),
    /// with its data runs where the node knows them.
    File {
        path: String,
        runs: Option<Vec<[u64; 2]>>,
    },
    /// A pager's socket.
    Uffd { path: String },
}

/// What a restore is built with.
#[derive(Clone, Debug)]
pub struct RestoreInputs<'a> {
    pub description: &'a VmDescription,
    /// The VM takes its written pages from pagemap (a descriptor rides with the request).
    pub pagemap: bool,
    /// The memory layers lent (their run table and layers ride with the request).
    pub layers: Option<u32>,
    pub advice: Option<ReadAdvice>,
    /// The state file the VMM loads: its link in the VM's delta directory.
    pub state: String,
    pub memory: LoadMemory,
    pub track_dirty_pages: bool,
}

/// The requests of a restore up to its load, in order.
pub fn restore_calls(inputs: &RestoreInputs<'_>) -> Vec<ApiCall> {
    let spec = inputs.description.spec();
    let mut calls = Vec::new();
    if spec.boot.resizable() {
        calls.push(ApiCall::VcpuCgroup(VcpuCgroup { confine: true }));
    }
    if inputs.pagemap {
        calls.push(ApiCall::WrittenPages(WrittenPages {
            source: WrittenPagesSource::Pagemap,
        }));
    }
    if let Some(layers) = inputs.layers {
        calls.push(ApiCall::MemoryLayers(MemoryLayers { layers }));
    }
    if let Some(advice) = inputs.advice {
        calls.push(ApiCall::MemoryReadAdvice(MemoryReadAdvice { advice }));
    }
    let mem_backend = match &inputs.memory {
        LoadMemory::File { path, .. } => MemBackend {
            backend_type: MemBackendType::File,
            backend_path: path.clone(),
        },
        LoadMemory::Uffd { path } => MemBackend {
            backend_type: MemBackendType::Uffd,
            backend_path: path.clone(),
        },
    };
    let mem_runs = match &inputs.memory {
        LoadMemory::File { runs, .. } => runs.clone(),
        LoadMemory::Uffd { .. } => None,
    };
    calls.push(ApiCall::SnapshotLoad(SnapshotLoad {
        snapshot_path: inputs.state.clone(),
        mem_backend,
        track_dirty_pages: inputs.track_dirty_pages,
        resume_vm: false,
        huge_pages: HugePages::None,
        vsock_override: VsockOverride {
            uds_path: VSOCK_MADE_AT.into(),
        },
        network_overrides: (0..spec.nics.len())
            .map(|index| NetworkOverride {
                iface_id: iface_id(index),
                host_dev_name: format!("fd:{}", tap_fd(index)),
            })
            .collect(),
        mem_runs,
    }));
    calls
}

/// The limiters a restore writes whole after its load, before the vCPUs run: each writable
/// drive's and each NIC's where the sandbox's bucket is not the checkpoint's; none where they
/// are the same, or neither has one.
pub fn reconnect_calls(description: &VmDescription, saved: &SandboxLimits) -> Vec<ApiCall> {
    let to = &description.spec().limits;
    calls_for(
        description,
        limits::disk_at_restore(saved, to),
        limits::egress_at_restore(saved, to),
    )
}

/// The limiters that move a running VM from the limits `from` to the limits `to`, each written
/// whole: a bucket `to` does not have is written empty where `from` had it, and a kind neither
/// has is not written.
pub fn limiter_calls(
    description: &VmDescription,
    from: &SandboxLimits,
    to: &SandboxLimits,
) -> Vec<ApiCall> {
    calls_for(
        description,
        limits::disk_at_change(from, to),
        limits::egress_at_change(from, to),
    )
}

/// The requests that write `disk` on each rate-limited drive and `egress` on each NIC.
fn calls_for(
    description: &VmDescription,
    disk: Option<crate::api::model::RateLimiter>,
    egress: Option<crate::api::model::RateLimiter>,
) -> Vec<ApiCall> {
    let mut calls = Vec::new();
    if let Some(limiter) = disk {
        for slot in description.layout().drives() {
            if slot.rate_limited() {
                calls.push(ApiCall::PatchDrive(DriveUpdate {
                    drive_id: slot.drive_id(),
                    path_on_host: None,
                    rate_limiter: Some(limiter),
                }));
            }
        }
    }
    if let Some(limiter) = egress {
        for index in 0..description.spec().nics.len() {
            calls.push(ApiCall::PatchNetworkInterface(NetworkInterfaceUpdate {
                iface_id: iface_id(index),
                tx_rate_limiter: limiter,
            }));
        }
    }
    calls
}

#[cfg(test)]
#[path = "plan.test.rs"]
mod tests;
