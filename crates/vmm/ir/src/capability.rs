//! The backends and their capability matrix, as data.
//!
//! A row the design marks "after its proof" or "when proved" is [`Support::AfterProof`]: the
//! node proves the feature once at start ([`HostProofs`]) and refuses each VM that needs an
//! unproved one.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::spec::GuestOs;

/// A VMM backend. A node runs one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Backend {
    /// The default for Linux and Android guests.
    Firecracker,
    /// Linux; the only backend for Windows and macOS guests.
    CloudHypervisor,
    /// Development: the control path with no KVM and no isolation.
    Simulated,
}

impl Backend {
    /// The backend's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Backend::Firecracker => "firecracker",
            Backend::CloudHypervisor => "cloud-hypervisor",
            Backend::Simulated => "simulated",
        }
    }
}

impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Firecracker's block engine. A Firecracker VM restores each drive under the engine its state
/// saved, so the engine is part of the layout tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IoEngine {
    Sync,
    Async,
}

impl IoEngine {
    /// The engine's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            IoEngine::Sync => "sync",
            IoEngine::Async => "async",
        }
    }
}

/// Whether a backend offers a feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Support {
    No,
    Yes,
    /// Only on a host whose start proved it.
    AfterProof,
}

impl Support {
    /// Whether the feature is available, given whether the host proved it.
    pub const fn available(self, proved: bool) -> bool {
        match self {
            Support::No => false,
            Support::Yes => true,
            Support::AfterProof => proved,
        }
    }
}

/// A feature's support and whether only a Linux guest gets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Feature {
    pub support: Support,
    pub linux_only: bool,
}

impl Feature {
    /// Not offered.
    pub const NO: Feature = Feature {
        support: Support::No,
        linux_only: false,
    };
    /// Offered to every guest.
    pub const YES: Feature = Feature {
        support: Support::Yes,
        linux_only: false,
    };

    const fn new(support: Support, linux_only: bool) -> Self {
        Feature {
            support,
            linux_only,
        }
    }

    /// Whether a guest of `os` gets the feature on a host that `proved` it.
    pub fn available(self, os: GuestOs, proved: bool) -> bool {
        (!self.linux_only || os == GuestOs::Linux) && self.support.available(proved)
    }
}

/// What the tools drive is to a backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolsDrivePolicy {
    /// Every VM has one.
    Required,
    /// The backend attaches none.
    Ignored,
}

/// How a backend receives a VM's network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NetworkForm {
    /// The VMM inherits a copy of each of the jail's TAP queues at its spawn.
    InheritedTapQueue,
    /// The node sends each TAP queue over the API socket; a restore takes it as its owner left
    /// it.
    TapQueueOverApi,
}

/// How a backend fixes the guest's CPU baseline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CpuBaseline {
    /// A CPU template applied before the boot.
    PreBootTemplate,
    /// A CPU profile file the VM is created with.
    CpuProfile,
    /// The host's CPU.
    Host,
}

/// The block size a backend gives each drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GuestBlockSizes {
    /// 4096 on every drive.
    Always4096,
    /// 4096 on every drive of a guest that boots the node's kernel. For one that boots firmware,
    /// the sectors its root's runtime names (512 or 4096) on the root, and 512 on the agent disk.
    RootFromManifest,
}

/// How the virtio devices reach the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VirtioTransport {
    /// PCI with MSI-X.
    Pci,
    /// No guest, no transport.
    None,
}

/// Whether a backend's VMs survive a restart of the control process to be adopted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Adoption {
    /// A restarted node adopts a VMM whose owner claim verifies.
    OwnerClaim,
    /// The VMs end with the process that runs them.
    No,
}

/// How a restore reads the guest's memory (`restore.mode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RestoreMode {
    /// Map the memory file privately in pieces (the default).
    Mmap,
    /// Copy the memory in.
    Copy,
    /// Fault the memory in on demand.
    OnDemand,
}

/// What a backend offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityMatrix {
    pub backend: Backend,
    /// The guest systems the backend runs.
    pub guest_systems: Vec<GuestOs>,
    /// Whether an overlay root boots.
    pub overlay_root: bool,
    /// Whether a Windows or macOS whole disk boots.
    pub whole_disk_root: bool,
    /// A local writer over a read-only device base.
    pub local_writer_over_device_base: bool,
    /// Overlay images (and a root) as pmem.
    pub overlay_pmem: bool,
    /// Pmem over a block device the remote process serves.
    pub pmem_over_served_device: Support,
    pub tools_drive: ToolsDrivePolicy,
    pub vhost_user_fs: Feature,
    /// A restore maps the memory file privately.
    pub restore_private_map: bool,
    /// A restore takes its memory from a memory device.
    pub restore_memory_device: Support,
    /// A pager serves a restored guest's memory (`userfaultfd`).
    pub restore_pager: Support,
    pub free_page_reporting: Feature,
    pub dirty_tracking: bool,
    /// A running guest's disk is cut apart from its memory, and the guest runs on.
    pub disk_capture: bool,
    /// A data disk that keeps versions: the driver cuts a list of running disks under names
    /// that the caller gives, and its engine stands on a fold at its next cut.
    pub disk_versions: bool,
    pub vcpu_resize: Feature,
    pub memory_grow: Feature,
    pub memory_shrink: Feature,
    /// Hotplug of filesystem devices (`attach_fs`, `detach_fs`).
    pub hotplug: Feature,
    pub network: NetworkForm,
    /// A restored guest's clock continues from its saved value, where its profile asks for it.
    pub restored_clock_continues: bool,
    pub adoption: Adoption,
    pub cpu_baseline: CpuBaseline,
    /// Whether a node may configure a CPU template catalog.
    pub cpu_template_catalog: bool,
    pub guest_block_sizes: GuestBlockSizes,
    pub virtio_transport: VirtioTransport,
    /// The most virtio devices a VM has, where the backend bounds them.
    pub max_virtio_devices: Option<usize>,
    /// The snapshot layout tag.
    pub layout_tag: String,
    /// The restore modes the backend takes.
    pub restore_modes: Vec<RestoreMode>,
    /// Whether the backend keeps a stock of pre-spawned VMM processes.
    pub process_pool: bool,
    /// Whether the VMs run inside the control process.
    pub in_process: bool,
}

impl CapabilityMatrix {
    /// Firecracker's row, whose layout tag names its block engine.
    pub fn firecracker(io_engine: IoEngine) -> Self {
        CapabilityMatrix {
            backend: Backend::Firecracker,
            guest_systems: vec![GuestOs::Linux, GuestOs::Android],
            overlay_root: true,
            whole_disk_root: false,
            local_writer_over_device_base: true,
            overlay_pmem: true,
            pmem_over_served_device: Support::AfterProof,
            tools_drive: ToolsDrivePolicy::Required,
            vhost_user_fs: Feature::NO,
            restore_private_map: true,
            restore_memory_device: Support::AfterProof,
            restore_pager: Support::AfterProof,
            free_page_reporting: Feature::YES,
            dirty_tracking: true,
            disk_capture: true,
            disk_versions: true,
            vcpu_resize: Feature::new(Support::AfterProof, false),
            memory_grow: Feature::new(Support::AfterProof, false),
            memory_shrink: Feature::new(Support::AfterProof, false),
            hotplug: Feature::NO,
            network: NetworkForm::InheritedTapQueue,
            restored_clock_continues: true,
            adoption: Adoption::OwnerClaim,
            cpu_baseline: CpuBaseline::PreBootTemplate,
            cpu_template_catalog: true,
            guest_block_sizes: GuestBlockSizes::Always4096,
            virtio_transport: VirtioTransport::Pci,
            // The PCI bus less the host bridge.
            max_virtio_devices: Some(31),
            layout_tag: format!("fc-v1/{}", io_engine.as_str()),
            restore_modes: vec![RestoreMode::Mmap],
            process_pool: true,
            in_process: false,
        }
    }

    /// Cloud Hypervisor's row.
    pub fn cloud_hypervisor() -> Self {
        CapabilityMatrix {
            backend: Backend::CloudHypervisor,
            guest_systems: vec![GuestOs::Linux, GuestOs::Windows, GuestOs::Macos],
            overlay_root: true,
            whole_disk_root: true,
            local_writer_over_device_base: true,
            overlay_pmem: true,
            pmem_over_served_device: Support::Yes,
            tools_drive: ToolsDrivePolicy::Required,
            vhost_user_fs: Feature::new(Support::Yes, true),
            restore_private_map: true,
            restore_memory_device: Support::Yes,
            restore_pager: Support::No,
            free_page_reporting: Feature::new(Support::Yes, true),
            dirty_tracking: true,
            disk_capture: false,
            disk_versions: true,
            vcpu_resize: Feature::new(Support::AfterProof, true),
            memory_grow: Feature::new(Support::AfterProof, true),
            memory_shrink: Feature::new(Support::AfterProof, true),
            hotplug: Feature::new(Support::Yes, true),
            network: NetworkForm::TapQueueOverApi,
            restored_clock_continues: true,
            adoption: Adoption::OwnerClaim,
            cpu_baseline: CpuBaseline::CpuProfile,
            cpu_template_catalog: true,
            guest_block_sizes: GuestBlockSizes::RootFromManifest,
            virtio_transport: VirtioTransport::Pci,
            max_virtio_devices: None,
            layout_tag: "ch-v1".to_string(),
            restore_modes: vec![RestoreMode::Mmap, RestoreMode::Copy, RestoreMode::OnDemand],
            process_pool: true,
            in_process: false,
        }
    }

    /// The simulated backend's row: no memory device, no dirty tracking, every resize
    /// accepted and recorded, a jail's TAP queues accepted structurally, in process. It takes
    /// memory layers as Firecracker does (it maps nothing), so a node over it captures layers.
    pub fn simulated() -> Self {
        CapabilityMatrix {
            backend: Backend::Simulated,
            guest_systems: GuestOs::ALL.to_vec(),
            overlay_root: true,
            whole_disk_root: true,
            local_writer_over_device_base: true,
            overlay_pmem: false,
            pmem_over_served_device: Support::No,
            tools_drive: ToolsDrivePolicy::Ignored,
            vhost_user_fs: Feature::NO,
            restore_private_map: true,
            restore_memory_device: Support::No,
            restore_pager: Support::No,
            free_page_reporting: Feature::NO,
            dirty_tracking: false,
            disk_capture: true,
            disk_versions: true,
            vcpu_resize: Feature::YES,
            memory_grow: Feature::YES,
            memory_shrink: Feature::YES,
            hotplug: Feature::NO,
            network: NetworkForm::InheritedTapQueue,
            restored_clock_continues: false,
            adoption: Adoption::No,
            cpu_baseline: CpuBaseline::Host,
            cpu_template_catalog: false,
            guest_block_sizes: GuestBlockSizes::RootFromManifest,
            virtio_transport: VirtioTransport::None,
            max_virtio_devices: None,
            layout_tag: "sim-v1".to_string(),
            restore_modes: vec![RestoreMode::Mmap],
            process_pool: false,
            in_process: true,
        }
    }
}

/// What the node proved about its host at start, for the features offered only after a proof.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct HostProofs {
    /// vCPU threads move into a leaf's `vcpus` child.
    pub vcpu_cgroup: bool,
    /// A guest's memory grows (a 128 MiB step is plugged).
    pub memory_grow: bool,
    /// A guest's memory shrinks (a 128 MiB step is unplugged).
    pub memory_shrink: bool,
    /// A restore maps a memory device.
    pub memory_device: bool,
    /// Pmem stands on a served block device.
    pub pmem_over_served_device: bool,
    /// A pager serves a restored guest's memory.
    pub pager: bool,
}

impl HostProofs {
    /// A host that proved every feature.
    pub const ALL: HostProofs = HostProofs {
        vcpu_cgroup: true,
        memory_grow: true,
        memory_shrink: true,
        memory_device: true,
        pmem_over_served_device: true,
        pager: true,
    };
}

#[cfg(test)]
#[path = "capability.test.rs"]
mod tests;
