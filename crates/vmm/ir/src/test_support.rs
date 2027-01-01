//! Valid VM descriptions for the tests of this crate and of the crates above it (feature
//! `test-support`).

use agentrun_artifact_format::AgentVersion;
use agentrun_domain::{BootShape, SandboxClass, SandboxLimits, Size};
use agentrun_identity::ObjectDigest;
use snafu::ResultExt;

use crate::error::{DomainSnafu, Result};
use crate::path::HostPath;
use crate::spec::{
    BlockSize, DiskAtime, GuestArch, GuestBoot, GuestOs, GuestRuntime, ImageFile, MacAddress, Nic,
    OverlayStack, OverlayTransport, Root, RootBacking, RootLayout, ToolsDrive, VmDescription,
    VmSpec,
};

fn image(path: &str, fill: u8, size_bytes: u64) -> Result<ImageFile> {
    Ok(ImageFile {
        path: HostPath::new(path)?,
        digest: ObjectDigest::from_bytes([fill; 32]),
        size_bytes,
    })
}

/// A fixed 2 vCPU, 2 GiB Linux guest under `dir`: an overlay root on a local chain, two block
/// overlay images, and no NIC.
pub fn linux_spec(dir: &str) -> Result<VmSpec> {
    let boot =
        BootShape::new(2, 2048, false, None, false).context(DomainSnafu { what: "a boot" })?;
    let size = Size::new(2, 2048).context(DomainSnafu { what: "a size" })?;
    Ok(VmSpec {
        runtime: GuestRuntime::linux(GuestArch::X86_64),
        boot,
        size,
        cpu_template: ObjectDigest::from_bytes([7; 32]),
        limits: SandboxLimits::UNLIMITED,
        priority: SandboxClass::LatencySensitive,
        root: Root::Block {
            layout: RootLayout::OverlayUpper,
            backing: RootBacking::LocalChain {
                writer: HostPath::new(format!("{dir}/drive-0.cow"))?,
                size_bytes: 1 << 30,
            },
            block_size: BlockSize::B4096,
        },
        tools: ToolsDrive {
            image: image(&format!("{dir}/tools.erofs"), 1, 64 << 20)?,
            agent_wire: AgentVersion { major: 1, minor: 7 },
            envd: None,
        },
        overlay: Some(OverlayStack {
            images: vec![
                image(&format!("{dir}/lower-0.erofs"), 2, 256 << 20)?,
                image(&format!("{dir}/lower-1.erofs"), 3, 128 << 20)?,
            ],
            direct: Vec::new(),
            transport: OverlayTransport::Block,
            served: std::collections::BTreeMap::new(),
        }),
        data_disks: Vec::new(),
        filesystems: Vec::new(),
        nics: Vec::new(),
        metadata_service: false,
        free_page_hinting: true,
        disk_atime: DiskAtime::Noatime,
        dev_shm_mib: None,
        sentry: false,
        root_keeps_versions: false,
    })
}

/// [`linux_spec`] with one NIC of one queue pair.
pub fn networked_spec(dir: &str) -> Result<VmSpec> {
    let mut spec = linux_spec(dir)?;
    spec.nics = vec![Nic {
        mac: MacAddress::new([0x02, 0, 0, 0, 0, 1])?,
        queue_pairs: 1,
        link: None,
    }];
    Ok(spec)
}

/// [`linux_spec`], resizable: up to 4 vCPUs and 4 GiB, running at 2 and 2 GiB.
pub fn resizable_spec(dir: &str) -> Result<VmSpec> {
    let mut spec = linux_spec(dir)?;
    spec.boot =
        BootShape::new(4, 2048, true, Some(4096), true).context(DomainSnafu { what: "a boot" })?;
    Ok(spec)
}

/// A macOS guest under `dir`: firmware, one writable disk of 512-byte sectors, and no overlay.
pub fn macos_spec(dir: &str) -> Result<VmSpec> {
    let mut spec = linux_spec(dir)?;
    spec.runtime = GuestRuntime {
        os: GuestOs::Macos,
        architecture: GuestArch::X86_64,
        boot: GuestBoot::Uefi,
    };
    spec.overlay = None;
    spec.root = Root::Block {
        layout: RootLayout::WholeDisk,
        backing: RootBacking::LocalChain {
            writer: HostPath::new(format!("{dir}/drive-0.cow"))?,
            size_bytes: 1 << 30,
        },
        block_size: BlockSize::B512,
    };
    Ok(spec)
}

/// The checked description of [`linux_spec`].
pub fn linux_description(dir: &str) -> Result<VmDescription> {
    VmDescription::new(linux_spec(dir)?)
}
