//! Filesystem profiles and root roles: what a disk chain's image is and what it is for.

use std::fmt;

use agentrun_identity::{ContentDigest, ObjectDigest};

use crate::error::{Result, invalid};
use crate::json::{Members, Reader, Writer};
use crate::names::{is_power_of_two_in, read_hex32, read_uint, write_hex32};

/// The most layers an overlay root names.
pub const MAX_OVERLAY_LAYERS: usize = 4;
/// The most direct subtrees of an overlay root.
pub const MAX_DIRECT_SUBTREES: usize = 16;
/// The longest direct subtree path.
pub const MAX_DIRECT_PATH_BYTES: usize = 128;
/// Paths no direct subtree is at or under.
pub const RESERVED_DIRECT_PATHS: [&str; 6] = ["/proc", "/sys", "/dev", "/run", "/tmp", "/agentrun"];

/// The filesystem of a chain's image, as its superblock describes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilesystemProfile {
    /// An ext4 filesystem.
    Ext4 {
        block_size: u32,
        incompat_features: u32,
        ro_compat_features: u32,
    },
    /// An EROFS image; one whose file data is compressed is never described.
    Erofs {
        block_size: u32,
        inline_data: bool,
        incompat_features: u32,
        extra_devices: u16,
    },
    /// A whole disk (a Windows or macOS guest's), described only by its sectors.
    WholeDisk {
        logical_sector_bytes: u32,
        physical_sector_bytes: u32,
    },
}

/// The block size of an EROFS image that a guest maps.
const EROFS_BLOCK_BYTES: u32 = 4096;
/// The incompatible features of an EROFS image of plain file data: the zero padding that its
/// writers note whether they compress or not, files of chunks, and a device table. Every other one
/// tells of data that the host does not decode and a direct map would show as it is stored.
const EROFS_PLAIN: u32 = 0x1 | 0x4 | 0x8;

impl FilesystemProfile {
    /// The profile's `kind`.
    pub const fn kind(&self) -> &'static str {
        match self {
            FilesystemProfile::Ext4 { .. } => "ext4",
            FilesystemProfile::Erofs { .. } => "erofs",
            FilesystemProfile::WholeDisk { .. } => "whole_disk",
        }
    }

    /// Checks the profile's own fields.
    pub fn validate(&self) -> Result<()> {
        match *self {
            // A guest may have made another filesystem on its disk than the one it got.
            FilesystemProfile::Ext4 { block_size, .. } => {
                if !is_power_of_two_in(u64::from(block_size), 512, 65_536) {
                    return invalid(
                        "a filesystem profile",
                        "a block size that is not a power of two from 512 to 65,536",
                    );
                }
            }
            // An image is mapped straight from its device, page by page.
            FilesystemProfile::Erofs {
                block_size,
                incompat_features,
                ..
            } => {
                if block_size != EROFS_BLOCK_BYTES {
                    return invalid(
                        "a filesystem profile",
                        "EROFS blocks other than 4,096 bytes",
                    );
                }
                if incompat_features & !EROFS_PLAIN != 0 {
                    return invalid(
                        "a filesystem profile",
                        "an EROFS image of compressed data, or with features no reader reads",
                    );
                }
            }
            FilesystemProfile::WholeDisk {
                logical_sector_bytes,
                physical_sector_bytes,
            } => check_sectors(logical_sector_bytes, physical_sector_bytes)?,
        }
        Ok(())
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "kind")?;
        let kind = r.str()?;
        let profile = match &*kind {
            "ext4" => FilesystemProfile::Ext4 {
                block_size: field_uint(r, &mut m, "block_size")?,
                incompat_features: field_uint(r, &mut m, "incompat_features")?,
                ro_compat_features: field_uint(r, &mut m, "ro_compat_features")?,
            },
            "erofs" => FilesystemProfile::Erofs {
                block_size: field_uint(r, &mut m, "block_size")?,
                inline_data: {
                    r.key(&mut m, "inline_data")?;
                    r.bool()?
                },
                incompat_features: field_uint(r, &mut m, "incompat_features")?,
                extra_devices: field_uint(r, &mut m, "extra_devices")?,
            },
            "whole_disk" => FilesystemProfile::WholeDisk {
                logical_sector_bytes: field_uint(r, &mut m, "logical_sector_bytes")?,
                physical_sector_bytes: field_uint(r, &mut m, "physical_sector_bytes")?,
            },
            other => return invalid("a filesystem profile", format!("unknown kind `{other}`")),
        };
        r.end_object(m)?;
        profile.validate()?;
        Ok(profile)
    }

    pub(crate) fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("kind");
        w.str(self.kind());
        match *self {
            FilesystemProfile::Ext4 {
                block_size,
                incompat_features,
                ro_compat_features,
            } => {
                w.key("block_size");
                w.u64(block_size.into());
                w.key("incompat_features");
                w.u64(incompat_features.into());
                w.key("ro_compat_features");
                w.u64(ro_compat_features.into());
            }
            FilesystemProfile::Erofs {
                block_size,
                inline_data,
                incompat_features,
                extra_devices,
            } => {
                w.key("block_size");
                w.u64(block_size.into());
                w.key("inline_data");
                w.bool(inline_data);
                w.key("incompat_features");
                w.u64(incompat_features.into());
                w.key("extra_devices");
                w.u64(extra_devices.into());
            }
            FilesystemProfile::WholeDisk {
                logical_sector_bytes,
                physical_sector_bytes,
            } => {
                w.key("logical_sector_bytes");
                w.u64(logical_sector_bytes.into());
                w.key("physical_sector_bytes");
                w.u64(physical_sector_bytes.into());
            }
        }
        w.end_object();
    }
}

fn check_sectors(logical: u32, physical: u32) -> Result<()> {
    if !is_power_of_two_in(u64::from(logical), 512, 65_536)
        || !is_power_of_two_in(u64::from(physical), u64::from(logical), 65_536)
    {
        return invalid(
            "a sector geometry",
            "sectors that are not powers of two from 512 to 65,536, physical at least logical",
        );
    }
    Ok(())
}

fn field_uint<T: TryFrom<u64>>(
    r: &mut Reader<'_>,
    m: &mut Members,
    name: &'static str,
) -> Result<T> {
    r.key(m, name)?;
    read_uint(r, name)
}

/// A guest's operating system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Os {
    Linux,
    Windows,
    Android,
    Macos,
}

impl Os {
    /// The system's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Os::Linux => "linux",
            Os::Windows => "windows",
            Os::Android => "android",
            Os::Macos => "macos",
        }
    }

    fn parse(text: &str) -> Result<Self> {
        match text {
            "linux" => Ok(Os::Linux),
            "windows" => Ok(Os::Windows),
            "android" => Ok(Os::Android),
            "macos" => Ok(Os::Macos),
            _ => invalid("a platform", format!("unknown operating system `{text}`")),
        }
    }
}

/// A guest's CPU architecture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Architecture {
    X86_64,
    Aarch64,
}

impl Architecture {
    /// The architecture's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Architecture::X86_64 => "x86_64",
            Architecture::Aarch64 => "aarch64",
        }
    }

    fn parse(text: &str) -> Result<Self> {
        match text {
            "x86_64" => Ok(Architecture::X86_64),
            "aarch64" => Ok(Architecture::Aarch64),
            _ => invalid("a platform", format!("unknown architecture `{text}`")),
        }
    }
}

/// A guest's platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Platform {
    pub os: Os,
    pub architecture: Architecture,
}

/// Firmware a UEFI guest boots, by content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Firmware {
    pub sha256: ObjectDigest,
    pub size_bytes: u64,
}

/// A disk's sector sizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SectorGeometry {
    pub logical_sector_bytes: u32,
    pub physical_sector_bytes: u32,
}

/// The VM shape a firmware-booted guest needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VmShape {
    pub vcpus: u32,
    pub memory_mib: u64,
}

/// How a guest boots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Boot {
    /// The node's Linux kernel.
    LinuxKernel,
    /// UEFI firmware, its state volatile (`firmware_state: "volatile"`).
    Uefi {
        firmware: Firmware,
        disk: SectorGeometry,
        vm_shape: Option<VmShape>,
    },
}

/// The runtime of a guest that is not the default Linux one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Runtime {
    pub platform: Platform,
    pub boot: Boot,
}

/// What every name of a guest runtime among a node's capabilities begins with.
pub const RUNTIME_CAPABILITY_PREFIX: &str = "guest-runtime/";

impl Runtime {
    /// The Linux runtime of `architecture`, which a root that names no runtime boots under.
    pub const fn linux(architecture: Architecture) -> Runtime {
        Runtime {
            platform: Platform {
                os: Os::Linux,
                architecture,
            },
            boot: Boot::LinuxKernel,
        }
    }

    /// The capability that names this runtime: a node states its own, and a start of a template
    /// requires its template's. It is the digest of the runtime's one encoding, because two
    /// firmware files, two sector sizes and two shapes are three runtimes of one system.
    pub fn capability(&self) -> String {
        let mut w = Writer::new();
        self.write(&mut w);
        let digest = ObjectDigest::of_bytes(w.as_bytes());
        format!(
            "{RUNTIME_CAPABILITY_PREFIX}{}",
            hex::encode(digest.as_bytes())
        )
    }

    /// What the saved state of a guest of this runtime is marked with beside its VMM's own
    /// format; none for a Linux guest's. Only a node of the runtime restores such a state: the
    /// memory of a firmware guest holds the services of that very firmware, and an Android
    /// guest's node boots, binds and asks its guests as Android ones.
    pub fn state_mark(&self) -> Option<String> {
        if self.platform.os == Os::Linux && matches!(self.boot, Boot::LinuxKernel) {
            return None;
        }
        let capability = self.capability();
        let digest = capability.trim_start_matches(RUNTIME_CAPABILITY_PREFIX);
        let short: String = digest.chars().take(32).collect();
        Some(format!("{}-{short}", self.platform.os.as_str()))
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "platform")?;
        let mut p = r.object()?;
        r.key(&mut p, "os")?;
        let os = Os::parse(&r.str()?)?;
        r.key(&mut p, "architecture")?;
        let architecture = Architecture::parse(&r.str()?)?;
        r.end_object(p)?;
        r.key(&mut m, "boot")?;
        let mut b = r.object()?;
        r.key(&mut b, "kind")?;
        let kind = r.str()?;
        let boot = match &*kind {
            "linux_kernel" => Boot::LinuxKernel,
            "uefi" => {
                r.key(&mut b, "firmware")?;
                let mut f = r.object()?;
                r.key(&mut f, "sha256")?;
                let sha256 = ObjectDigest::from_bytes(read_hex32(r, "a firmware digest")?);
                let size_bytes = field_uint(r, &mut f, "size_bytes")?;
                r.end_object(f)?;
                r.key(&mut b, "firmware_state")?;
                if r.str()? != "volatile" {
                    return invalid("a UEFI boot", "a firmware state other than `volatile`");
                }
                r.key(&mut b, "disk")?;
                let mut d = r.object()?;
                let disk = SectorGeometry {
                    logical_sector_bytes: field_uint(r, &mut d, "logical_sector_bytes")?,
                    physical_sector_bytes: field_uint(r, &mut d, "physical_sector_bytes")?,
                };
                r.end_object(d)?;
                let vm_shape = if r.optional_key(&mut b, "vm_shape")? {
                    let mut s = r.object()?;
                    let shape = VmShape {
                        vcpus: field_uint(r, &mut s, "vcpus")?,
                        memory_mib: field_uint(r, &mut s, "memory_mib")?,
                    };
                    r.end_object(s)?;
                    Some(shape)
                } else {
                    None
                };
                Boot::Uefi {
                    firmware: Firmware { sha256, size_bytes },
                    disk,
                    vm_shape,
                }
            }
            other => return invalid("a runtime", format!("unknown boot `{other}`")),
        };
        r.end_object(b)?;
        r.end_object(m)?;
        let runtime = Runtime {
            platform: Platform { os, architecture },
            boot,
        };
        runtime.validate()?;
        Ok(runtime)
    }

    /// Checks the runtime's own fields: only Linux runs on `aarch64`, a firmware boot's disk has
    /// sectors of 512 or 4,096 bytes, logical and physical alike, and macOS alone names the one
    /// shape its firmware's tables fit.
    pub fn validate(&self) -> Result<()> {
        let Platform { os, architecture } = self.platform;
        if os != Os::Linux && architecture != Architecture::X86_64 {
            return invalid(
                "a runtime",
                format!(
                    "{} on {}, for which no kernel and no firmware is built",
                    os.as_str(),
                    architecture.as_str()
                ),
            );
        }
        let Boot::Uefi {
            firmware,
            disk,
            vm_shape,
        } = &self.boot
        else {
            return Ok(());
        };
        if firmware.size_bytes == 0 {
            return invalid("a UEFI boot", "an empty firmware");
        }
        if disk.logical_sector_bytes != disk.physical_sector_bytes
            || !matches!(disk.logical_sector_bytes, 512 | 4_096)
        {
            return invalid(
                "a UEFI boot",
                format!(
                    "sectors of {} logical and {} physical bytes, not both 512 or both 4,096",
                    disk.logical_sector_bytes, disk.physical_sector_bytes
                ),
            );
        }
        match (self.platform.os, vm_shape) {
            (Os::Macos, None) => invalid(
                "a macOS runtime",
                "no VM shape: its firmware's tables fit one, which the runtime names",
            ),
            (Os::Macos, Some(shape)) if shape.vcpus == 0 || shape.memory_mib == 0 => {
                invalid("a VM shape", "no vCPU or no memory")
            }
            (Os::Macos, Some(_)) | (_, None) => Ok(()),
            (os, Some(_)) => invalid(
                "a runtime",
                format!(
                    "a VM shape, which macOS alone names and {} does not",
                    os.as_str()
                ),
            ),
        }
    }

    fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("platform");
        w.begin_object();
        w.key("os");
        w.str(self.platform.os.as_str());
        w.key("architecture");
        w.str(self.platform.architecture.as_str());
        w.end_object();
        w.key("boot");
        w.begin_object();
        w.key("kind");
        match &self.boot {
            Boot::LinuxKernel => w.str("linux_kernel"),
            Boot::Uefi {
                firmware,
                disk,
                vm_shape,
            } => {
                w.str("uefi");
                w.key("firmware");
                w.begin_object();
                w.key("sha256");
                write_hex32(w, firmware.sha256.as_bytes());
                w.key("size_bytes");
                w.u64(firmware.size_bytes);
                w.end_object();
                w.key("firmware_state");
                w.str("volatile");
                w.key("disk");
                w.begin_object();
                w.key("logical_sector_bytes");
                w.u64(disk.logical_sector_bytes.into());
                w.key("physical_sector_bytes");
                w.u64(disk.physical_sector_bytes.into());
                w.end_object();
                if let Some(shape) = vm_shape {
                    w.key("vm_shape");
                    w.begin_object();
                    w.key("vcpus");
                    w.u64(shape.vcpus.into());
                    w.key("memory_mib");
                    w.u64(shape.memory_mib);
                    w.end_object();
                }
            }
        }
        w.end_object();
        w.end_object();
    }
}

/// What a chain's image is for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RootRole {
    /// A writable ext4 disk.
    Disk,
    /// A firmware-booted guest's whole disk.
    WholeDisk { runtime: Runtime },
    /// An overlay root's writable ext4 disk, naming its layers (base first) and, over two or
    /// more, the image of metadata, each by its manifest's content digest.
    OverlayUpper {
        layers: Vec<ContentDigest>,
        metadata: Option<ContentDigest>,
        direct: Vec<String>,
        runtime: Option<Runtime>,
    },
    /// One read-only EROFS layer of an overlay root.
    OverlayLower,
    /// The image of metadata over the named layers, base first: one extra device per layer.
    OverlayMetadata { layers: Vec<ContentDigest> },
}

impl RootRole {
    /// The role's `kind`.
    pub const fn kind(&self) -> &'static str {
        match self {
            RootRole::Disk => "disk",
            RootRole::WholeDisk { .. } => "whole_disk",
            RootRole::OverlayUpper { .. } => "overlay_upper",
            RootRole::OverlayLower => "overlay_lower",
            RootRole::OverlayMetadata { .. } => "overlay_metadata",
        }
    }

    /// Checks the role's own fields.
    pub fn validate(&self) -> Result<()> {
        match self {
            RootRole::Disk | RootRole::OverlayLower => {}
            RootRole::WholeDisk { runtime } => {
                runtime.validate()?;
                if !matches!(runtime.boot, Boot::Uefi { .. }) {
                    return invalid("a whole disk root", "a runtime that does not boot UEFI");
                }
            }
            RootRole::OverlayUpper {
                layers,
                metadata,
                direct,
                runtime,
            } => {
                check_layers(layers, 1)?;
                if metadata.is_some() != (layers.len() >= 2) {
                    return invalid(
                        "an overlay upper root",
                        "an image of metadata must be named exactly when two or more layers are",
                    );
                }
                if metadata.is_some_and(|metadata| layers.contains(&metadata)) {
                    return invalid(
                        "an overlay upper root",
                        "an image of metadata that is one of its layers",
                    );
                }
                check_direct(direct)?;
                if let Some(runtime) = runtime {
                    runtime.validate()?;
                    if !matches!(runtime.boot, Boot::LinuxKernel) {
                        return invalid(
                            "an overlay upper root",
                            "a runtime that boots firmware, which mounts no overlay",
                        );
                    }
                }
            }
            RootRole::OverlayMetadata { layers } => check_layers(layers, 2)?,
        }
        Ok(())
    }

    /// Checks that `filesystem` is the one this role needs.
    pub fn check_filesystem(&self, filesystem: &FilesystemProfile) -> Result<()> {
        let fits = match (self, filesystem) {
            (RootRole::Disk | RootRole::OverlayUpper { .. }, FilesystemProfile::Ext4 { .. }) => {
                true
            }
            (
                RootRole::OverlayLower,
                FilesystemProfile::Erofs {
                    inline_data,
                    extra_devices,
                    ..
                },
            ) => !inline_data && *extra_devices == 0,
            (
                RootRole::OverlayMetadata { layers },
                FilesystemProfile::Erofs {
                    inline_data,
                    extra_devices,
                    ..
                },
            ) => !inline_data && usize::from(*extra_devices) == layers.len(),
            (
                RootRole::WholeDisk { runtime },
                FilesystemProfile::WholeDisk {
                    logical_sector_bytes,
                    physical_sector_bytes,
                },
            ) => {
                let of_image = SectorGeometry {
                    logical_sector_bytes: *logical_sector_bytes,
                    physical_sector_bytes: *physical_sector_bytes,
                };
                if let Boot::Uefi { disk, .. } = &runtime.boot
                    && *disk != of_image
                {
                    return invalid(
                        "a disk chain document",
                        format!(
                            "a whole disk partitioned in sectors of {} logical and {} physical \
                             bytes, whose runtime presents {} and {}",
                            of_image.logical_sector_bytes,
                            of_image.physical_sector_bytes,
                            disk.logical_sector_bytes,
                            disk.physical_sector_bytes
                        ),
                    );
                }
                matches!(runtime.boot, Boot::Uefi { .. })
            }
            _ => false,
        };
        if !fits {
            return invalid(
                "a disk chain document",
                format!(
                    "a `{}` root over a `{}` filesystem it cannot be",
                    self.kind(),
                    filesystem.kind()
                ),
            );
        }
        Ok(())
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "kind")?;
        let kind = r.str()?;
        let role = match &*kind {
            "disk" => RootRole::Disk,
            "overlay_lower" => RootRole::OverlayLower,
            "whole_disk" => {
                r.key(&mut m, "runtime")?;
                RootRole::WholeDisk {
                    runtime: Runtime::read(r)?,
                }
            }
            "overlay_upper" => {
                r.key(&mut m, "layers")?;
                let layers = read_digests(r)?;
                let metadata = if r.optional_key(&mut m, "metadata")? {
                    Some(ContentDigest::from_bytes(read_hex32(
                        r,
                        "an image of metadata",
                    )?))
                } else {
                    None
                };
                r.key(&mut m, "direct")?;
                let mut direct = Vec::new();
                let mut e = r.array()?;
                while r.next_element(&mut e)? {
                    if direct.len() == MAX_DIRECT_SUBTREES {
                        return invalid("an overlay upper root", "too many direct subtrees");
                    }
                    direct.push(r.string()?);
                }
                let runtime = if r.optional_key(&mut m, "runtime")? {
                    Some(Runtime::read(r)?)
                } else {
                    None
                };
                RootRole::OverlayUpper {
                    layers,
                    metadata,
                    direct,
                    runtime,
                }
            }
            "overlay_metadata" => {
                r.key(&mut m, "layers")?;
                RootRole::OverlayMetadata {
                    layers: read_digests(r)?,
                }
            }
            other => return invalid("a root role", format!("unknown kind `{other}`")),
        };
        r.end_object(m)?;
        role.validate()?;
        Ok(role)
    }

    pub(crate) fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("kind");
        w.str(self.kind());
        match self {
            RootRole::Disk | RootRole::OverlayLower => {}
            RootRole::WholeDisk { runtime } => {
                w.key("runtime");
                runtime.write(w);
            }
            RootRole::OverlayUpper {
                layers,
                metadata,
                direct,
                runtime,
            } => {
                w.key("layers");
                write_digests(w, layers);
                if let Some(metadata) = metadata {
                    w.key("metadata");
                    write_hex32(w, metadata.as_bytes());
                }
                w.key("direct");
                w.begin_array();
                for path in direct {
                    w.element();
                    w.str(path);
                }
                w.end_array();
                if let Some(runtime) = runtime {
                    w.key("runtime");
                    runtime.write(w);
                }
            }
            RootRole::OverlayMetadata { layers } => {
                w.key("layers");
                write_digests(w, layers);
            }
        }
        w.end_object();
    }
}

impl fmt::Display for RootRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.kind())
    }
}

fn read_digests(r: &mut Reader<'_>) -> Result<Vec<ContentDigest>> {
    let mut out = Vec::new();
    let mut e = r.array()?;
    while r.next_element(&mut e)? {
        if out.len() == MAX_OVERLAY_LAYERS {
            return invalid("an overlay root", "more than 4 layers");
        }
        out.push(ContentDigest::from_bytes(read_hex32(
            r,
            "a layer's digest",
        )?));
    }
    Ok(out)
}

fn write_digests(w: &mut Writer, digests: &[ContentDigest]) {
    w.begin_array();
    for digest in digests {
        w.element();
        write_hex32(w, digest.as_bytes());
    }
    w.end_array();
}

fn check_layers(layers: &[ContentDigest], min: usize) -> Result<()> {
    if layers.len() < min || layers.len() > MAX_OVERLAY_LAYERS {
        return invalid(
            "an overlay root",
            format!("{} layers, not {min} to {MAX_OVERLAY_LAYERS}", layers.len()),
        );
    }
    for (i, layer) in layers.iter().enumerate() {
        if layers.iter().skip(i + 1).any(|other| other == layer) {
            return invalid("an overlay root", "a layer named twice");
        }
    }
    Ok(())
}

/// Checks direct subtrees: at most 16, each absolute and normalized with components of
/// `[A-Za-z0-9._-]`, at most 128 bytes, ascending and disjoint, none at or under a reserved
/// path.
pub fn check_direct(paths: &[String]) -> Result<()> {
    if paths.len() > MAX_DIRECT_SUBTREES {
        return invalid("direct subtrees", "more than 16");
    }
    for (i, path) in paths.iter().enumerate() {
        check_direct_path(path)?;
        if let Some(previous) = i.checked_sub(1).and_then(|p| paths.get(p)) {
            if previous.as_bytes() >= path.as_bytes() {
                return invalid("direct subtrees", "not ascending");
            }
            if is_at_or_under(path, previous) {
                return invalid("direct subtrees", "one is under another");
            }
        }
    }
    Ok(())
}

fn is_at_or_under(path: &str, base: &str) -> bool {
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn check_direct_path(path: &str) -> Result<()> {
    if path.len() > MAX_DIRECT_PATH_BYTES {
        return invalid("a direct subtree", "longer than 128 bytes");
    }
    let Some(rest) = path.strip_prefix('/') else {
        return invalid("a direct subtree", "not absolute");
    };
    for part in rest.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || !part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return invalid(
                "a direct subtree",
                "not a normalized path of plain components",
            );
        }
    }
    if RESERVED_DIRECT_PATHS
        .iter()
        .any(|reserved| is_at_or_under(path, reserved))
    {
        return invalid("a direct subtree", "at or under a reserved path");
    }
    Ok(())
}

#[cfg(test)]
#[path = "roles.test.rs"]
mod tests;
