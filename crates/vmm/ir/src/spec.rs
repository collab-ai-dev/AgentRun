//! The VM description: what one VM is built with and runs at, backend-neutral and free of any
//! wire schema.
//!
//! [`VmSpec`] holds the fields; [`VmDescription`] is a spec that passed [`VmDescription::new`],
//! and its serde goes through that check, so a description read from an owner manifest is as
//! valid as one the node built.

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use agentrun_artifact_format::{
    AgentVersion, GuestProfile, MAX_OVERLAY_LAYERS, check_direct, profile,
};
use agentrun_domain::{BootShape, SandboxClass, SandboxLimits, Size};
use agentrun_identity::ObjectDigest;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use snafu::ResultExt;

use crate::error::{DomainSnafu, FormatSnafu, Result, VmmIrError, invalid, unsupported};
use crate::layout::DeviceLayout;
use crate::nic::NicLink;
use crate::path::HostPath;

/// The most images an overlay stack attaches: the mounted image and its layers.
pub const MAX_OVERLAY_IMAGES: usize = 1 + MAX_OVERLAY_LAYERS;
/// The most NICs a VM has: the guest's network init configures one link.
pub const MAX_NICS: usize = 1;
/// The most queue pairs of a NIC: a spawn gives a VMM at most 32 descriptors, one of which may
/// be a resizable VM's vCPU cgroup.
pub const MAX_NIC_QUEUE_PAIRS: u16 = 31;
/// The longest tag of a filesystem device (virtio-fs).
pub const MAX_FS_TAG_BYTES: usize = 36;
/// The largest queue of a filesystem device.
pub const MAX_FS_QUEUE_SIZE: u16 = 1024;
/// A tools drive is padded with zeros to whole steps of 2 MiB.
pub const TOOLS_DRIVE_ALIGN_BYTES: u64 = 2 << 20;

/// The block size a guest sees on a drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub enum BlockSize {
    /// 512-byte blocks: the geometry of a whole disk whose manifest says so.
    B512,
    /// 4096-byte blocks: every Linux drive.
    B4096,
}

impl BlockSize {
    /// The size in bytes.
    pub const fn bytes(self) -> u32 {
        match self {
            BlockSize::B512 => 512,
            BlockSize::B4096 => 4096,
        }
    }
}

impl TryFrom<u32> for BlockSize {
    type Error = VmmIrError;

    fn try_from(bytes: u32) -> Result<Self> {
        match bytes {
            512 => Ok(BlockSize::B512),
            4096 => Ok(BlockSize::B4096),
            _ => invalid("a guest block size", "not 512 or 4096"),
        }
    }
}

impl From<BlockSize> for u32 {
    fn from(size: BlockSize) -> Self {
        size.bytes()
    }
}

/// A node-local image file: its path, the SHA-256 of its bytes, and its size.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageFile {
    pub path: HostPath,
    pub digest: ObjectDigest,
    pub size_bytes: u64,
}

/// The tools drive: the image every Linux guest boots from (the agent disk of a Windows or macOS
/// guest), the wire version of the agent it carries, and the SDK daemon it holds, where it does.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsDrive {
    pub image: ImageFile,
    #[serde(with = "agent_wire")]
    pub agent_wire: AgentVersion,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envd: Option<EnvdRelease>,
}

/// The release of the SDK daemon that a tools image holds, as the image's attestation names it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvdRelease {
    pub version: String,
    /// The upstream commit it was built of.
    pub commit: String,
}

/// What a block root's slot holds.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RootBacking {
    /// An immutable image, attached read-only.
    Image { image: ImageFile },
    /// A retained local chain: the writer file of its newest delta.
    LocalChain { writer: HostPath, size_bytes: u64 },
    /// A read-only device base (a device node in the run directory) under a local writer.
    DeviceUnderWriter {
        device: HostPath,
        writer: HostPath,
        size_bytes: u64,
    },
}

impl RootBacking {
    /// The size the guest sees.
    pub fn size_bytes(&self) -> u64 {
        match self {
            RootBacking::Image { image } => image.size_bytes,
            RootBacking::LocalChain { size_bytes, .. }
            | RootBacking::DeviceUnderWriter { size_bytes, .. } => *size_bytes,
        }
    }

    /// Whether the guest may write the root.
    pub fn writable(&self) -> bool {
        !matches!(self, RootBacking::Image { .. })
    }

    /// The path the VMM opens for the root.
    pub fn attach_path(&self) -> &HostPath {
        match self {
            RootBacking::Image { image } => &image.path,
            RootBacking::LocalChain { writer, .. }
            | RootBacking::DeviceUnderWriter { writer, .. } => writer,
        }
    }

    /// Whether the root stands on a read-only device base.
    pub fn on_device_base(&self) -> bool {
        matches!(self, RootBacking::DeviceUnderWriter { .. })
    }
}

/// What a block root is to the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootLayout {
    /// An overlay root's writable upper.
    OverlayUpper,
    /// A whole disk (a Windows or macOS guest's).
    WholeDisk,
}

/// The VM's root.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Root {
    /// A block device in the template disk's slot.
    Block {
        layout: RootLayout,
        backing: RootBacking,
        block_size: BlockSize,
    },
    /// A persistent-memory image in place of the template disk, mapped before the overlay
    /// stack's pmem images.
    Pmem { image: ImageFile },
}

impl Root {
    /// The root's layout to the guest.
    pub fn layout(&self) -> RootLayout {
        match self {
            Root::Block { layout, .. } => *layout,
            Root::Pmem { .. } => RootLayout::OverlayUpper,
        }
    }
}

/// How an overlay stack's images reach the guest; one transport for all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayTransport {
    /// Read-only virtio-blk drives.
    Block,
    /// Persistent-memory devices, mounted with DAX.
    Pmem,
}

/// An overlay root's lower: its images in attach order (the mounted image, then each layer), the
/// subtrees bound directly from the disk, and the one transport of the images.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayStack {
    pub images: Vec<ImageFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct: Vec<String>,
    pub transport: OverlayTransport,
    /// Where this run opens an image that a device serves, by the image's place in `images`: a
    /// name in the run's own directory, which goes with the run. The image keeps the path that
    /// the node's store holds it under, which a later run looks for.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub served: BTreeMap<usize, HostPath>,
}

impl OverlayStack {
    /// Where this run opens the image at `place`: the device that serves it, else its file.
    pub fn opened(&self, place: usize) -> Option<&HostPath> {
        self.served
            .get(&place)
            .or_else(|| self.images.get(place).map(|image| &image.path))
    }
}

/// A data disk, attached after the overlay images in spec order.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataDisk {
    pub path: HostPath,
    pub size_bytes: u64,
    pub read_only: bool,
    /// A scratch disk: its fate at a capture is the checkpoint's, not the disk's.
    pub scratch: bool,
    /// The disk keeps versions: its chain stands on the base name that such a disk has in
    /// every VM, and no capture leaves it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keeps_versions: bool,
    pub block_size: BlockSize,
}

/// A filesystem device (vhost-user-fs): the guest's tag and the daemon's socket, which the
/// control process lends.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsAttachment {
    pub tag: String,
    pub socket: HostPath,
    pub num_queues: u16,
    pub queue_size: u16,
}

/// A NIC as the guest sees it. Its TAP queues are lent at the VM's start, never named here.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nic {
    pub mac: MacAddress,
    pub queue_pairs: u16,
    /// What the guest configured the NIC with at its boot, which stays in its memory. None for a
    /// guest that its node tells the link at every start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<NicLink>,
}

/// A unicast MAC address, written as six pairs of lower-case hex digits joined by `:`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MacAddress([u8; 6]);

impl MacAddress {
    /// A unicast address that is not all zeros.
    pub fn new(octets: [u8; 6]) -> Result<Self> {
        if octets[0] & 1 == 1 {
            return invalid("a MAC address", "a multicast address");
        }
        if octets == [0; 6] {
            return invalid("a MAC address", "all zeros");
        }
        Ok(MacAddress(octets))
    }

    /// Parses `aa:bb:cc:dd:ee:ff` in lower case.
    pub fn parse(text: &str) -> Result<Self> {
        let parts: Vec<&str> = text.split(':').collect();
        let [a, b, c, d, e, f] = parts.as_slice() else {
            return invalid("a MAC address", "not six octets joined by `:`");
        };
        let mut octets = [0u8; 6];
        for (out, part) in octets.iter_mut().zip([a, b, c, d, e, f]) {
            if part.len() != 2 || !part.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
                return invalid("a MAC address", "an octet not two lower-case hex digits");
            }
            *out = u8::from_str_radix(part, 16)
                .or_else(|_| invalid("a MAC address", "an octet not hex"))?;
        }
        MacAddress::new(octets)
    }

    /// The six octets.
    pub const fn octets(&self) -> [u8; 6] {
        self.0
    }
}

impl fmt::Display for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

impl fmt::Debug for MacAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MacAddress({self})")
    }
}

impl TryFrom<String> for MacAddress {
    type Error = VmmIrError;

    fn try_from(text: String) -> Result<Self> {
        MacAddress::parse(&text)
    }
}

impl From<MacAddress> for String {
    fn from(mac: MacAddress) -> Self {
        mac.to_string()
    }
}

/// The access-time mode of the guest's writable disks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskAtime {
    Noatime,
    Relatime,
}

impl DiskAtime {
    /// The mode's text, as the kernel argument spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            DiskAtime::Noatime => "noatime",
            DiskAtime::Relatime => "relatime",
        }
    }
}

/// A guest's operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestOs {
    Linux,
    Android,
    Windows,
    Macos,
}

impl GuestOs {
    /// Every system.
    pub const ALL: [GuestOs; 4] = [
        GuestOs::Linux,
        GuestOs::Android,
        GuestOs::Windows,
        GuestOs::Macos,
    ];

    /// The system's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            GuestOs::Linux => "linux",
            GuestOs::Android => "android",
            GuestOs::Windows => "windows",
            GuestOs::Macos => "macos",
        }
    }
}

impl From<agentrun_artifact_format::Os> for GuestOs {
    fn from(os: agentrun_artifact_format::Os) -> Self {
        match os {
            agentrun_artifact_format::Os::Linux => GuestOs::Linux,
            agentrun_artifact_format::Os::Android => GuestOs::Android,
            agentrun_artifact_format::Os::Windows => GuestOs::Windows,
            agentrun_artifact_format::Os::Macos => GuestOs::Macos,
        }
    }
}

/// A guest's CPU architecture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestArch {
    X86_64,
    Aarch64,
}

impl GuestArch {
    /// The architecture's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            GuestArch::X86_64 => "x86_64",
            GuestArch::Aarch64 => "aarch64",
        }
    }
}

impl From<agentrun_artifact_format::Architecture> for GuestArch {
    fn from(arch: agentrun_artifact_format::Architecture) -> Self {
        match arch {
            agentrun_artifact_format::Architecture::X86_64 => GuestArch::X86_64,
            agentrun_artifact_format::Architecture::Aarch64 => GuestArch::Aarch64,
        }
    }
}

/// How a guest boots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestBoot {
    /// The node's Linux kernel, from the tools drive.
    LinuxKernel,
    /// UEFI firmware from a whole disk.
    Uefi,
}

/// The guest's runtime: its platform and how it boots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestRuntime {
    pub os: GuestOs,
    pub architecture: GuestArch,
    pub boot: GuestBoot,
}

impl GuestRuntime {
    /// A Linux guest booting the node's kernel.
    pub const fn linux(architecture: GuestArch) -> Self {
        GuestRuntime {
            os: GuestOs::Linux,
            architecture,
            boot: GuestBoot::LinuxKernel,
        }
    }

    /// What the node does for a guest of this runtime and may ask of it.
    pub const fn profile(&self) -> &'static GuestProfile {
        match (self.os, self.boot) {
            (GuestOs::Linux, GuestBoot::LinuxKernel) => &profile::LINUX,
            (GuestOs::Android, GuestBoot::LinuxKernel) => &profile::ANDROID,
            (GuestOs::Windows, GuestBoot::Uefi) => &profile::WINDOWS,
            (GuestOs::Macos, GuestBoot::Uefi) => &profile::MACOS,
            _ => &profile::UNIMPLEMENTED,
        }
    }

    /// Whether the guest boots a kernel (and so its tools drive is the first drive).
    pub const fn boots_kernel(&self) -> bool {
        matches!(self.boot, GuestBoot::LinuxKernel)
    }
}

/// The fields of a VM description, unchecked. [`VmDescription::new`] checks them together.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VmSpec {
    pub runtime: GuestRuntime,
    pub boot: BootShape,
    /// The size the VM runs at; a resize records the size reached here.
    pub size: Size,
    /// The digest of the CPU template the VM runs under.
    pub cpu_template: ObjectDigest,
    pub limits: SandboxLimits,
    pub priority: SandboxClass,
    pub root: Root,
    pub tools: ToolsDrive,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay: Option<OverlayStack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data_disks: Vec<DataDisk>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filesystems: Vec<FsAttachment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nics: Vec<Nic>,
    pub metadata_service: bool,
    pub free_page_hinting: bool,
    pub disk_atime: DiskAtime,
    /// The size of the guest's `/dev/shm` in MiB; none leaves the guest's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_shm_mib: Option<u32>,
    /// Whether the guest runs its workload under the sentry.
    pub sentry: bool,
    /// Whether the root keeps versions: its disk is laid out so that versions of it can be
    /// taken while the guest runs, and the guest's root overlay keeps its syncs, so that a cut
    /// of the disk holds what the guest wrote back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub root_keeps_versions: bool,
}

/// A checked VM description.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VmDescription(VmSpec);

impl VmDescription {
    /// Checks a spec's fields together.
    pub fn new(spec: VmSpec) -> Result<Self> {
        check(&spec)?;
        Ok(VmDescription(spec))
    }

    /// The fields.
    pub fn spec(&self) -> &VmSpec {
        &self.0
    }

    /// The fields, to change and check again.
    pub fn into_spec(self) -> VmSpec {
        self.0
    }

    /// The same VM at another size within its boot shape: what a resize records.
    pub fn with_size(&self, size: Size) -> Result<Self> {
        self.0
            .boot
            .check(size)
            .context(DomainSnafu { what: "a size" })?;
        let mut spec = self.0.clone();
        spec.size = size;
        Ok(VmDescription(spec))
    }

    /// The VM as a later run takes it: no image is opened where this run opened it, for that
    /// name ends with this run.
    #[must_use]
    pub fn for_next_run(mut self) -> Self {
        if let Some(overlay) = self.0.overlay.as_mut() {
            overlay.served.clear();
        }
        self
    }

    /// The device layout every reader of the drives follows.
    pub fn layout(&self) -> DeviceLayout {
        DeviceLayout::of(self)
    }

    /// The guest's memory at its current size, in bytes.
    pub fn memory_bytes(&self) -> u64 {
        self.0.size.mem_mib().saturating_mul(1 << 20)
    }

    /// Whether the VM has a network.
    pub fn networked(&self) -> bool {
        !self.0.nics.is_empty()
    }
}

impl Serialize for VmDescription {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for VmDescription {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let spec = VmSpec::deserialize(deserializer)?;
        VmDescription::new(spec).map_err(serde::de::Error::custom)
    }
}

fn check(spec: &VmSpec) -> Result<()> {
    spec.boot
        .check(spec.size)
        .context(DomainSnafu { what: "the size" })?;
    check_runtime(spec)?;
    check_image(
        "the tools drive",
        &spec.tools.image,
        TOOLS_DRIVE_ALIGN_BYTES,
    )?;
    check_root(spec)?;
    if let Some(overlay) = &spec.overlay {
        check_overlay(overlay)?;
    }
    for disk in &spec.data_disks {
        check_size(
            "a data disk",
            disk.size_bytes,
            u64::from(disk.block_size.bytes()),
        )?;
    }
    check_paths(spec)?;
    check_nics(&spec.nics)?;
    check_filesystems(spec)?;
    Ok(())
}

fn check_runtime(spec: &VmSpec) -> Result<()> {
    let runtime = spec.runtime;
    match (runtime.os, runtime.boot) {
        (GuestOs::Linux | GuestOs::Android, GuestBoot::LinuxKernel)
        | (GuestOs::Windows | GuestOs::Macos, GuestBoot::Uefi) => {}
        (os, _) => {
            return unsupported(
                "the guest runtime",
                format!("a {} guest boots the other way", os.as_str()),
            );
        }
    }
    if runtime.os != GuestOs::Linux && runtime.architecture != GuestArch::X86_64 {
        return unsupported(
            "the guest runtime",
            format!(
                "no {} guest boots on {}",
                runtime.os.as_str(),
                runtime.architecture.as_str()
            ),
        );
    }
    if spec.sentry && runtime.os != GuestOs::Linux {
        return unsupported("sentry mode", "only a Linux guest runs the sentry");
    }
    Ok(())
}

fn check_root(spec: &VmSpec) -> Result<()> {
    let kernel = spec.runtime.boots_kernel();
    match &spec.root {
        Root::Block {
            layout,
            backing,
            block_size,
        } => {
            match (layout, kernel) {
                (RootLayout::OverlayUpper, true) | (RootLayout::WholeDisk, false) => {}
                (RootLayout::OverlayUpper, false) => {
                    return unsupported("the root", "a firmware-booted guest boots a whole disk");
                }
                (RootLayout::WholeDisk, true) => {
                    return unsupported("the root", "a kernel-booted guest has an overlay root");
                }
            }
            if *layout == RootLayout::OverlayUpper && *block_size != BlockSize::B4096 {
                return invalid("the root", "an overlay upper has 4096-byte blocks");
            }
            if *layout == RootLayout::OverlayUpper && !backing.writable() {
                return invalid("the root", "an overlay upper is writable");
            }
            if let RootBacking::Image { image } = backing {
                check_image("the root image", image, u64::from(block_size.bytes()))?;
            } else {
                check_size(
                    "the root",
                    backing.size_bytes(),
                    u64::from(block_size.bytes()),
                )?;
            }
        }
        Root::Pmem { image } => {
            if !kernel {
                return unsupported("the root", "a firmware-booted guest has no pmem root");
            }
            check_image("the pmem root", image, 4096)?;
        }
    }
    match (&spec.overlay, spec.root.layout()) {
        (None, RootLayout::OverlayUpper) => invalid(
            "the overlay stack",
            "an overlay root needs its lower images",
        ),
        (Some(_), RootLayout::WholeDisk) => {
            unsupported("the overlay stack", "a whole disk has no overlay")
        }
        _ => Ok(()),
    }
}

fn check_overlay(overlay: &OverlayStack) -> Result<()> {
    if overlay.images.is_empty() || overlay.images.len() > MAX_OVERLAY_IMAGES {
        return invalid("the overlay stack", "1 to 5 images");
    }
    for image in &overlay.images {
        check_image("an overlay image", image, 4096)?;
    }
    if let Some(place) = (overlay.served.keys()).find(|place| **place >= overlay.images.len()) {
        return invalid(
            "the overlay stack",
            format!("a device serves image {place}, which the stack does not have"),
        );
    }
    check_direct(&overlay.direct).context(FormatSnafu {
        what: "the direct subtrees",
    })
}

fn check_image(what: &'static str, image: &ImageFile, align: u64) -> Result<()> {
    check_size(what, image.size_bytes, align)
}

fn check_size(what: &'static str, size_bytes: u64, align: u64) -> Result<()> {
    if size_bytes == 0 {
        return invalid(what, "an empty disk");
    }
    if !size_bytes.is_multiple_of(align) {
        return invalid(
            what,
            format!("a size that is not whole {align}-byte blocks"),
        );
    }
    Ok(())
}

/// Two drives never name one file: a VMM would open it twice. Scratch disks of one shape are
/// the exception, before their writers are laid out.
fn check_paths(spec: &VmSpec) -> Result<()> {
    let mut seen: HashSet<&HostPath> = HashSet::new();
    let mut paths: Vec<&HostPath> = vec![&spec.tools.image.path];
    match &spec.root {
        Root::Block { backing, .. } => {
            paths.push(backing.attach_path());
            if let RootBacking::DeviceUnderWriter { device, .. } = backing {
                paths.push(device);
            }
        }
        Root::Pmem { image } => paths.push(&image.path),
    }
    if let Some(overlay) = &spec.overlay {
        paths.extend(overlay.images.iter().map(|image| &image.path));
        paths.extend(overlay.served.values());
    }
    paths.extend(
        (spec.data_disks.iter())
            .filter(|disk| !disk.scratch)
            .map(|disk| &disk.path),
    );
    for path in paths {
        if !seen.insert(path) {
            return invalid("the drives", format!("{path} is attached twice"));
        }
    }
    // Two scratch disks of one shape name one shared base before their start lays a writer of
    // its own over it for each: neither is the file that a VMM opens. A scratch disk still
    // never names what another kind of drive does.
    for disk in spec.data_disks.iter().filter(|disk| disk.scratch) {
        if seen.contains(&disk.path) {
            return invalid("the drives", format!("{} is attached twice", disk.path));
        }
    }
    Ok(())
}

fn check_nics(nics: &[Nic]) -> Result<()> {
    if nics.len() > MAX_NICS {
        return unsupported("the NICs", "a VM has at most one NIC");
    }
    for nic in nics {
        if nic.queue_pairs == 0 || nic.queue_pairs > MAX_NIC_QUEUE_PAIRS {
            return invalid("a NIC", "1 to 31 queue pairs");
        }
    }
    Ok(())
}

fn check_filesystems(spec: &VmSpec) -> Result<()> {
    let mut tags = HashSet::new();
    for fs in &spec.filesystems {
        if spec.runtime.os != GuestOs::Linux {
            return unsupported("a filesystem device", "only a Linux guest mounts one");
        }
        if fs.tag.is_empty()
            || fs.tag.len() > MAX_FS_TAG_BYTES
            || !fs.tag.bytes().all(|b| b.is_ascii_graphic())
        {
            return invalid("a filesystem tag", "1 to 36 visible ASCII characters");
        }
        if !tags.insert(fs.tag.as_str()) {
            return invalid("a filesystem tag", format!("`{}` is used twice", fs.tag));
        }
        if fs.num_queues == 0 {
            return invalid("a filesystem device", "at least one queue");
        }
        if !fs.queue_size.is_power_of_two() || fs.queue_size > MAX_FS_QUEUE_SIZE {
            return invalid(
                "a filesystem device",
                "a queue size that is a power of two up to 1024",
            );
        }
    }
    Ok(())
}

/// The agent's wire version as `major.minor` text.
mod agent_wire {
    use agentrun_artifact_format::AgentVersion;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(
        version: &AgentVersion,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(version)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<AgentVersion, D::Error> {
        let text = String::deserialize(deserializer)?;
        AgentVersion::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
#[path = "spec.test.rs"]
mod tests;
