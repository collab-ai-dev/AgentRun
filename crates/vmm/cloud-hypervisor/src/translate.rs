//! The VM description translated into Cloud Hypervisor's requests: the configuration `vm.create`
//! takes, the NICs `vm.add-net` adds, the kernel command line, the rate limiters, and the IDs
//! every later request names a device by.
//!
//! Every drive follows the device layout: its ID is the layout's (`d<index>`), a writable drive is
//! the local COW engine over the drive's link in the run directory, and a read-only one a raw
//! image. Writable drives get `disk_queues` queues, read-only ones one; every queue has depth 128,
//! and every drive reports half the read-ahead the node wants as its optimal I/O size.

use std::path::{Path, PathBuf};

use agentrun_domain::{SandboxLimits, TokenRate};
use agentrun_vmm_driver::boot_line::{self, BootLine};
use agentrun_vmm_driver::{DriverError, Result};
use agentrun_vmm_ir::{
    DeviceLayout, DriveRole, DriveSlot, GuestOs, PmemRole, Root, RootBacking, VmDescription,
};

use crate::api::model::{
    BalloonConfig, ConsoleConfig, ConsoleMode, CoreScheduling, CpusConfig, DiskConfig,
    DisplayConfig, FsConfig, HotplugMethod, ImageType, InputConfig, InputKind, MemoryConfig,
    NetConfig, PayloadConfig, PmemConfig, RateLimiterConfig, RngConfig, TokenBucket, VmConfig,
    VsockConfig,
};
use crate::config::QUEUE_SIZE;

/// The guest's vsock CID.
pub const GUEST_CID: u32 = 3;
/// The longest kernel command line, its terminating NUL counted.
pub const MAX_CMDLINE_BYTES: usize = 2048;
/// The source of the entropy device.
pub const RNG_SOURCE: &str = "/dev/urandom";
/// The display's device ID.
pub const DISPLAY_ID: &str = "display0";
/// The pointer's device ID.
pub const POINTER_ID: &str = "pointer0";

const MIB: u64 = 1 << 20;

/// What a translation needs besides the description.
#[derive(Clone, Debug)]
pub struct Translation<'a> {
    /// The run directory: writable drives are opened through their links in it.
    pub run_dir: &'a Path,
    /// Where the VMM makes its vsock socket.
    pub vsock_socket: PathBuf,
    /// What a kernel-booted guest boots.
    pub kernel: Option<&'a Path>,
    /// What a firmware-booted guest boots.
    pub firmware: Option<&'a Path>,
    /// The node's base command line.
    pub boot_args: &'a str,
    /// What the line takes from the node after the layout's words.
    pub boot_line: BootLine,
    /// The CPU profile file of the VM's template, where one applies.
    pub cpu_profile: Option<PathBuf>,
    pub max_phys_bits: Option<u8>,
    pub disk_queues: u32,
    pub optimal_io_bytes: u64,
    /// The disks of a Linux guest offer it a flush.
    pub guest_flush: bool,
    /// The node turns free page reporting on (`machine.balloon_free_page_reporting`).
    pub free_page_reporting: bool,
    /// A desktop guest's framebuffer file and size, and where its pointer socket is made.
    pub desktop: Option<DesktopDevices>,
}

/// A desktop guest's devices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopDevices {
    pub framebuffer: PathBuf,
    pub framebuffer_bytes: u64,
    pub pointer_socket: PathBuf,
}

/// The NIC's device ID.
pub fn nic_id(index: usize) -> String {
    format!("net{index}")
}

/// A filesystem device's ID: its tag's.
pub fn fs_id(tag: &str) -> String {
    format!("fs-{tag}")
}

/// A pmem device's ID.
pub fn pmem_id(index: usize) -> String {
    format!("pmem{index}")
}

/// The link in the run directory through which the VMM opens a writable drive.
pub fn drive_link(run_dir: &Path, slot: &DriveSlot) -> PathBuf {
    run_dir.join(format!("drive-{}", slot.index))
}

/// Whether a drive is served by the local COW engine: every writable drive is a delta chain's
/// writer.
pub fn local_cow(slot: &DriveSlot) -> bool {
    !slot.read_only
}

/// The path the VMM opens for a drive.
pub fn drive_path(run_dir: &Path, slot: &DriveSlot) -> PathBuf {
    if local_cow(slot) {
        drive_link(run_dir, slot)
    } else {
        slot.path.as_path().to_path_buf()
    }
}

/// A token bucket that holds `burst_secs` of a rate and refills whole over that time.
fn bucket(per_sec: Option<u64>, burst_secs: u32) -> Option<TokenBucket> {
    let per_sec = per_sec?;
    Some(TokenBucket {
        size: per_sec.saturating_mul(u64::from(burst_secs)),
        refill_time: u64::from(burst_secs) * 1000,
    })
}

/// A device's limiter of a rate; an absent rate frees it (`{}`).
pub fn limiter(rate: Option<TokenRate>) -> RateLimiterConfig {
    match rate {
        None => RateLimiterConfig::default(),
        Some(rate) => RateLimiterConfig {
            bandwidth: bucket(rate.bytes_per_sec(), rate.burst_secs()),
            ops: bucket(rate.operations_per_sec(), rate.burst_secs()),
        },
    }
}

fn limiter_if_any(rate: Option<TokenRate>) -> Option<RateLimiterConfig> {
    let config = limiter(rate);
    (!config.is_empty()).then_some(config)
}

/// The queues of a writable disk of a VM that boots `vcpus`: `disk_queues`, at most one per
/// boot vCPU (the VMM refuses a disk of more queues than boot vCPUs), at least one.
pub fn disk_queues_for(disk_queues: u32, vcpus: u32) -> u32 {
    disk_queues.min(vcpus).max(1)
}

/// Whether the disks of a guest of `os` offer it no flush, which reached an engine that does
/// nothing with it: Linux guests alone, unless the node offers them one (`guest_flush`).
pub fn no_guest_flush(os: GuestOs, guest_flush: bool) -> bool {
    os == GuestOs::Linux && !guest_flush
}

/// One drive's configuration.
pub fn disk_config(
    slot: &DriveSlot,
    run_dir: &Path,
    limits: SandboxLimits,
    disk_queues: u32,
    optimal_io_bytes: u64,
    no_guest_flush: bool,
) -> DiskConfig {
    let cow = local_cow(slot);
    DiskConfig {
        id: slot.drive_id(),
        path: drive_path(run_dir, slot),
        readonly: slot.read_only,
        direct: false,
        num_queues: if slot.read_only { 1 } else { disk_queues },
        queue_size: QUEUE_SIZE,
        image_type: if cow {
            ImageType::LocalCow
        } else {
            ImageType::Raw
        },
        backing_files: cow,
        // A writable disk gives the host back what its guest discards; a read-only one is
        // never written.
        sparse: !slot.read_only,
        guest_block_size: slot.block_size.bytes(),
        guest_optimal_io_size: Some(optimal_io_bytes),
        no_guest_flush,
        rate_limiter_config: if slot.rate_limited() {
            limiter_if_any(limits.disk())
        } else {
            None
        },
    }
}

/// The NIC configurations `vm.add-net` takes, one per NIC; each carries its TAP queue
/// descriptors, two queues per pair, and the offloads named, since the VMM offers none unless
/// named. The egress limit is a transmit-only limiter.
pub fn nic_configs(description: &VmDescription) -> Vec<(NetConfig, usize)> {
    let spec = description.spec();
    spec.nics
        .iter()
        .enumerate()
        .map(|(index, nic)| {
            let limiter = limiter_if_any(spec.limits.egress());
            (
                NetConfig {
                    id: nic_id(index),
                    mac: nic.mac.to_string(),
                    num_queues: 2 * u32::from(nic.queue_pairs),
                    offload_tso: true,
                    offload_ufo: true,
                    offload_csum: true,
                    tx_rate_limit_only: limiter.is_some(),
                    rate_limiter_config: limiter,
                },
                usize::from(nic.queue_pairs),
            )
        })
        .collect()
}

/// Whether `word` of a base command line names the guest's root, which the driver renders: a
/// `root=`, a `rootflags=`, `ro` or `rw`.
fn names_root(word: &str) -> bool {
    word.starts_with("root=") || word.starts_with("rootflags=") || word == "ro" || word == "rw"
}

/// The kernel command line of a kernel-booted guest: the node's base without the words that
/// name the root, then what the boot shape and the device layout fix, in the order the init
/// reads them (the tools drive as the read-only root, as Firecracker appends it, before the
/// init), then the node's own words of `line` (reclaim, page reporting, the kernel features it
/// turns off).
pub fn kernel_cmdline(description: &VmDescription, base: &str, line: &BootLine) -> Result<String> {
    let spec = description.spec();
    let layout = description.layout();
    let mut args: Vec<String> = base
        .split_ascii_whitespace()
        .filter(|word| !names_root(word))
        .map(str::to_string)
        .collect();
    if spec.boot.resizable() {
        args.push(format!("maxcpus={}", spec.size.vcpus()));
    }
    if spec.boot.mem_max_mib().is_some() {
        let state = if spec.boot.mem_movable() {
            "online_movable"
        } else {
            "online"
        };
        args.push(format!("memhp_default_state={state}"));
    }
    if let Some(tools) = layout.drive(DriveRole::Tools) {
        args.push(format!("root={}", tools.guest_path()));
        args.push("ro".to_string());
    }
    args.push("init=/agentrun/init".to_string());
    if let Some(root) = root_argument(description, &layout) {
        args.push(format!("agentrun_root={root}"));
    }
    args.push(format!("agentrun_disk_atime={}", spec.disk_atime.as_str()));
    if let Some(mib) = spec.dev_shm_mib {
        args.push(format!("agentrun_dev_shm={mib}"));
    }
    args.extend(layout.lower_args());
    if spec.runtime.os == GuestOs::Android {
        args.push("agentrun_android=1".to_string());
    }
    args.extend(boot_line::node_words(description, base, line));
    let line = args.join(" ");
    if line.len() >= MAX_CMDLINE_BYTES {
        return Err(DriverError::unsupported(
            "the kernel command line",
            format!(
                "{} bytes, above the {} a guest kernel takes",
                line.len(),
                MAX_CMDLINE_BYTES - 1
            ),
        ));
    }
    if !line.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
        return Err(DriverError::unsupported(
            "the kernel command line",
            "a character that is not visible ASCII",
        ));
    }
    Ok(line)
}

/// `agentrun_root`: the root's transport and device.
fn root_argument(description: &VmDescription, layout: &DeviceLayout) -> Option<String> {
    match &description.spec().root {
        Root::Block { .. } => layout
            .drive(DriveRole::TemplateDisk)
            .map(|slot| format!("block:{}", slot.guest_path())),
        Root::Pmem { .. } => layout
            .pmem()
            .iter()
            .find(|slot| slot.role == PmemRole::Root)
            .map(|slot| format!("pmem:{}", slot.guest_path())),
    }
}

/// The configuration of a VM's create.
pub fn vm_config(description: &VmDescription, with: &Translation<'_>) -> Result<VmConfig> {
    let spec = description.spec();
    let layout = description.layout();
    let os = spec.runtime.os;
    let payload = if spec.runtime.boots_kernel() {
        let Some(kernel) = with.kernel else {
            return Err(DriverError::unsupported(
                "the create",
                "a kernel-booted guest and no guest kernel",
            ));
        };
        PayloadConfig {
            kernel: Some(kernel.to_path_buf()),
            firmware: None,
            cmdline: Some(kernel_cmdline(
                description,
                with.boot_args,
                &with.boot_line,
            )?),
        }
    } else {
        let Some(firmware) = with.firmware else {
            return Err(DriverError::unsupported(
                "the create",
                "a firmware-booted guest and no firmware",
            ));
        };
        PayloadConfig {
            kernel: None,
            firmware: Some(firmware.to_path_buf()),
            cmdline: None,
        }
    };
    let boot_mib = spec.boot.boot_mem_mib();
    let region_mib = spec.boot.memory_region_mib();
    let plugged_mib = spec.size.mem_mib().saturating_sub(boot_mib);
    let memory = MemoryConfig {
        size: boot_mib * MIB,
        mergeable: false,
        // A vhost-user device maps the guest's memory: it must be shared.
        shared: !spec.filesystems.is_empty(),
        hugepages: false,
        prefault: false,
        thp: false,
        hotplug_method: (region_mib > 0).then_some(HotplugMethod::VirtioMem),
        hotplug_size: (region_mib > 0).then_some(region_mib * MIB),
        hotplugged_size: (plugged_mib > 0).then_some(plugged_mib * MIB),
    };
    let disks = layout
        .drives()
        .iter()
        .map(|slot| {
            disk_config(
                slot,
                with.run_dir,
                spec.limits,
                disk_queues_for(with.disk_queues, spec.boot.vcpus_max()),
                with.optimal_io_bytes,
                no_guest_flush(os, with.guest_flush),
            )
        })
        .collect();
    let pmem = pmem_configs(&layout);
    let fs = spec
        .filesystems
        .iter()
        .map(|fs| FsConfig {
            id: fs_id(&fs.tag),
            tag: fs.tag.clone(),
            socket: fs.socket.as_path().to_path_buf(),
            num_queues: fs.num_queues,
            queue_size: fs.queue_size,
        })
        .collect();
    let balloon = (os == GuestOs::Linux && spec.free_page_hinting && with.free_page_reporting)
        .then_some(BalloonConfig {
            size: 0,
            deflate_on_oom: true,
            free_page_reporting: true,
        });
    let (display, input) = match (&with.desktop, os) {
        (Some(desktop), GuestOs::Macos) => (
            Some(DisplayConfig {
                id: DISPLAY_ID.to_string(),
                path: desktop.framebuffer.clone(),
                size: desktop.framebuffer_bytes,
            }),
            vec![InputConfig {
                id: POINTER_ID.to_string(),
                kind: InputKind::Tablet,
                socket: desktop.pointer_socket.clone(),
            }],
        ),
        (None, GuestOs::Macos) => {
            return Err(DriverError::unsupported(
                "the create",
                "a macOS guest on a node with no desktop devices",
            ));
        }
        _ => (None, Vec::new()),
    };
    Ok(VmConfig {
        cpus: CpusConfig {
            boot_vcpus: spec.boot.vcpus_max(),
            max_vcpus: spec.boot.vcpus_max(),
            kvm_hyperv: os == GuestOs::Windows,
            max_phys_bits: with.max_phys_bits,
            profile: with.cpu_profile.clone(),
            core_scheduling: CoreScheduling::Off,
        },
        memory,
        payload,
        disks,
        pmem,
        fs,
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
            socket: with.vsock_socket.clone(),
        },
        balloon,
        display,
        input,
    })
}

/// Each pmem device of a VM, at this node's path of its image: a boot and a restore name the same
/// devices. Every one is a read-only lower: writes stay in the VMM's private copy.
pub fn pmem_configs(layout: &DeviceLayout) -> Vec<PmemConfig> {
    layout
        .pmem()
        .iter()
        .map(|slot| PmemConfig {
            id: pmem_id(slot.index),
            file: slot.path.as_path().to_path_buf(),
            size: slot.size_bytes,
            discard_writes: true,
        })
        .collect()
}

/// The writable drives of a VM that the local COW engine serves, with the writer each link
/// names.
pub fn writable_drives(description: &VmDescription) -> Vec<DriveSlot> {
    description
        .layout()
        .drives()
        .iter()
        .filter(|slot| local_cow(slot))
        .cloned()
        .collect()
}

/// The writer file a writable drive starts on: the description's writer.
pub fn writer_of(description: &VmDescription, slot: &DriveSlot) -> PathBuf {
    match (&description.spec().root, slot.role) {
        (
            Root::Block {
                backing:
                    RootBacking::LocalChain { writer, .. }
                    | RootBacking::DeviceUnderWriter { writer, .. },
                ..
            },
            DriveRole::TemplateDisk,
        ) => writer.as_path().to_path_buf(),
        _ => slot.path.as_path().to_path_buf(),
    }
}

#[cfg(test)]
#[path = "translate.test.rs"]
mod tests;
