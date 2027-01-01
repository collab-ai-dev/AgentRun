//! A whole disk encoded as a template: the disk of a Windows or macOS guest, which boots its own
//! firmware. Its partition table is checked ([`WholeDisk::check`]) and nothing past it is read
//! as anything but bytes.

use std::path::PathBuf;

use agentrun_artifact_format::{
    Boot, FilesystemProfile, Firmware, RootRole, Runtime, SectorGeometry, VmShape,
};
use agentrun_identity::ObjectDigest;
use agentrun_image_builder::{ObjectCompression, RemoteImage, WholeDisk};
use serde::Deserialize;
use snafu::ResultExt;

use crate::encode::{
    EncodeReport, Owner, PlatformText, entry, options, prepare_out, store_manifest,
};
use crate::error::{BuildSnafu, FormatSnafu, JsonSnafu, Result, invalid};

/// `encode-disk`'s inputs.
#[derive(Clone, Debug)]
pub struct DiskEncode {
    /// The raw disk image.
    pub image: PathBuf,
    /// The guest's runtime, whose sectors the disk must have been made with.
    pub runtime: Runtime,
    /// The output directory: a complete-local origin.
    pub out: PathBuf,
    /// Who the image belongs to.
    pub owner: Owner,
    /// How the layer file is stored.
    pub compression: ObjectCompression,
}

/// Encodes a whole disk as one layer over an all-zero base; its holes are not read. The disk is
/// the template.
pub fn encode_whole_disk(request: &DiskEncode) -> Result<EncodeReport> {
    let Boot::Uefi { disk, .. } = request.runtime.boot else {
        return invalid(
            "encode-disk",
            "a runtime that boots the node's Linux kernel has an overlay root, not a whole disk",
        );
    };
    WholeDisk::check(&request.image, disk).context(BuildSnafu)?;
    prepare_out(&request.out)?;
    let encoded = RemoteImage::encode(
        &request.image,
        RootRole::WholeDisk {
            runtime: request.runtime,
        },
        FilesystemProfile::WholeDisk {
            logical_sector_bytes: disk.logical_sector_bytes,
            physical_sector_bytes: disk.physical_sector_bytes,
        },
        None,
        request.owner.artifact(),
        &request.out,
        &options(request.compression),
    )
    .context(BuildSnafu)?;
    store_manifest(&request.out, &encoded)?;
    Ok(EncodeReport {
        manifest_digest: encoded.manifest.digest().to_string(),
        images: vec![entry("whole_disk", &request.image, &encoded)],
        out: request.out.clone(),
    })
}

/// A firmware guest's runtime as `--runtime` names it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeText {
    platform: PlatformText,
    boot: BootText,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum BootText {
    #[serde(rename = "uefi")]
    Uefi {
        firmware: FirmwareText,
        /// What the firmware keeps of a run: nothing.
        #[serde(default)]
        firmware_state: Option<String>,
        disk: SectorText,
        #[serde(default)]
        vm_shape: Option<ShapeText>,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FirmwareText {
    sha256: String,
    size_bytes: u64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SectorText {
    logical_sector_bytes: u32,
    physical_sector_bytes: u32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShapeText {
    vcpus: u32,
    memory_mib: u64,
}

/// Parses a whole disk's `--runtime`: the runtime of a guest that some node can boot.
pub fn parse_disk_runtime(text: &str) -> Result<Runtime> {
    let parsed: RuntimeText = serde_json::from_str(text).context(JsonSnafu {
        what: "a whole disk's runtime".to_owned(),
    })?;
    let BootText::Uefi {
        firmware,
        firmware_state,
        disk,
        vm_shape,
    } = parsed.boot;
    if firmware_state.is_some_and(|state| state != "volatile") {
        return invalid("a runtime", "a firmware state other than `volatile`");
    }
    let sha256 = match ObjectDigest::parse(&format!("sha256:{}", firmware.sha256)) {
        Ok(digest) => digest,
        Err(error) => return invalid("a runtime", format!("the firmware's digest: {error}")),
    };
    let runtime = Runtime {
        platform: parsed.platform.whole_disk()?,
        boot: Boot::Uefi {
            firmware: Firmware {
                sha256,
                size_bytes: firmware.size_bytes,
            },
            disk: SectorGeometry {
                logical_sector_bytes: disk.logical_sector_bytes,
                physical_sector_bytes: disk.physical_sector_bytes,
            },
            vm_shape: vm_shape.map(|shape| VmShape {
                vcpus: shape.vcpus,
                memory_mib: shape.memory_mib,
            }),
        },
    };
    runtime.validate().context(FormatSnafu)?;
    runtime.check_launch().context(FormatSnafu)?;
    Ok(runtime)
}

#[cfg(test)]
#[path = "disk.test.rs"]
mod tests;
