//! `agentrun-remote-image`'s local commands: an overlay root or a plain disk encoded as remote
//! images into a complete-local origin, and what a manifest binds.

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{
    Architecture, Boot, FilesystemProfile, Manifest, Os, Platform, RootRole, Runtime, check_direct,
};
use agentrun_identity::{ArtifactId, ContentDigest, TenantId};
use agentrun_image_builder::erofs::{ErofsImage, FileSource, check_metadata_image};
use agentrun_image_builder::{EncodeOptions, EncodedImage, ObjectCompression, RemoteImage};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{BuildSnafu, FormatSnafu, IoSnafu, JsonSnafu, Result, invalid};

/// The media type a manifest is stored under in the output.
pub const MANIFEST_MEDIA_TYPE: &str = "application/vnd.agentrun.manifest.v1+json";

/// Who the encoded images belong to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    /// The owning tenant.
    pub tenant: TenantId,
    /// Whether every tenant of the cell may read them.
    pub published: bool,
}

impl Owner {
    /// A new artifact ID for one image: a random UUIDv7, as a standalone node mints one.
    pub(crate) fn artifact(&self) -> ArtifactId {
        ArtifactId::new_v7(self.published, self.tenant)
    }
}

/// `encode-overlay`'s inputs.
#[derive(Clone, Debug)]
pub struct OverlayEncode {
    /// The EROFS layers, base first.
    pub layers: Vec<PathBuf>,
    /// The image of metadata over two or more layers.
    pub metadata: Option<PathBuf>,
    /// The writable disk.
    pub upper: PathBuf,
    /// The direct subtrees.
    pub direct: Vec<String>,
    /// The runtime of a root that is not Linux's default.
    pub runtime: Option<Runtime>,
    /// The output directory: a complete-local origin.
    pub out: PathBuf,
    /// Who the images belong to.
    pub owner: Owner,
    /// How layer files are stored.
    pub compression: ObjectCompression,
}

/// One encoded image in a report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImageEntry {
    /// Its role.
    pub role: String,
    /// The image file.
    pub image: String,
    /// Its artifact.
    pub artifact_id: String,
    /// Its manifest's content digest (the manifest is stored under it).
    pub manifest_digest: String,
    /// Its disk chain document's name.
    pub document: String,
    /// Its layer object's name.
    pub layer: String,
    /// The layer object's size.
    pub layer_size: u64,
    /// The disk's size.
    pub virtual_size: u64,
}

/// What an encode wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EncodeReport {
    /// The image a template registers: the upper (or the plain disk).
    pub manifest_digest: String,
    /// Every image, bottom up.
    pub images: Vec<ImageEntry>,
    /// The output directory.
    pub out: PathBuf,
}

pub(crate) fn entry(role: &str, image: &Path, encoded: &EncodedImage) -> ImageEntry {
    ImageEntry {
        role: role.to_owned(),
        image: image.display().to_string(),
        artifact_id: encoded.manifest.document().artifact_id.to_string(),
        manifest_digest: encoded.manifest.digest().to_string(),
        document: encoded.chain.name.to_string(),
        layer: encoded.layer.name.to_string(),
        layer_size: encoded.layer.size,
        virtual_size: encoded.document.document().virtual_size,
    }
}

/// Stores a manifest in the output under its content digest.
pub(crate) fn store_manifest(out: &Path, encoded: &EncodedImage) -> Result<()> {
    let path = out.join(encoded.manifest.digest().to_string());
    let bytes = encoded.manifest.bytes();
    if fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64) {
        return Ok(());
    }
    let temp = out.join(format!(".manifest.{}.partial", std::process::id()));
    fs::write(&temp, bytes).context(IoSnafu {
        action: "write",
        path: &temp,
    })?;
    fs::rename(&temp, &path).context(IoSnafu {
        action: "name the manifest",
        path: &path,
    })
}

pub(crate) fn prepare_out(out: &Path) -> Result<()> {
    fs::create_dir_all(out).context(IoSnafu {
        action: "create the output",
        path: out,
    })
}

pub(crate) fn options(compression: ObjectCompression) -> EncodeOptions {
    EncodeOptions {
        compression,
        ..EncodeOptions::default()
    }
}

/// Encodes an overlay root: a manifest per layer, one for the image of metadata over two or
/// more (checked against the layers first), and the upper's naming them; the upper is the
/// template.
pub fn encode_overlay(request: &OverlayEncode) -> Result<EncodeReport> {
    let count = request.layers.len();
    if !(1..=4).contains(&count) {
        return invalid("encode-overlay", format!("{count} layers, not 1 to 4"));
    }
    if request.metadata.is_some() != (count >= 2) {
        return invalid(
            "encode-overlay",
            "an image of metadata is named exactly when two or more layers are",
        );
    }
    let mut direct = request.direct.clone();
    direct.sort();
    check_direct(&direct).context(FormatSnafu)?;
    prepare_out(&request.out)?;
    let opts = options(request.compression);
    let mut images = Vec::new();
    let mut layer_digests: Vec<ContentDigest> = Vec::with_capacity(count);
    for layer in &request.layers {
        let profile = RemoteImage::profile(layer).context(BuildSnafu)?;
        let metadata = RemoteImage::erofs_metadata(layer).context(BuildSnafu)?;
        let encoded = RemoteImage::encode(
            layer,
            RootRole::OverlayLower,
            profile,
            Some(metadata),
            request.owner.artifact(),
            &request.out,
            &opts,
        )
        .context(BuildSnafu)?;
        store_manifest(&request.out, &encoded)?;
        layer_digests.push(encoded.manifest.digest());
        images.push(entry("overlay_lower", layer, &encoded));
    }
    let metadata_digest = match &request.metadata {
        Some(path) => {
            let image = ErofsImage::open(FileSource::open(path).context(BuildSnafu)?)
                .context(BuildSnafu)?;
            let layers = request
                .layers
                .iter()
                .map(|l| {
                    FileSource::open(l)
                        .and_then(ErofsImage::open)
                        .context(BuildSnafu)
                })
                .collect::<Result<Vec<_>>>()?;
            check_metadata_image(&image, &layers).context(BuildSnafu)?;
            let profile = RemoteImage::profile(path).context(BuildSnafu)?;
            let metadata = RemoteImage::erofs_metadata(path).context(BuildSnafu)?;
            let encoded = RemoteImage::encode(
                path,
                RootRole::OverlayMetadata {
                    layers: layer_digests.clone(),
                },
                profile,
                Some(metadata),
                request.owner.artifact(),
                &request.out,
                &opts,
            )
            .context(BuildSnafu)?;
            store_manifest(&request.out, &encoded)?;
            images.push(entry("overlay_metadata", path, &encoded));
            Some(encoded.manifest.digest())
        }
        None => None,
    };
    let profile = RemoteImage::profile(&request.upper).context(BuildSnafu)?;
    if !matches!(profile, FilesystemProfile::Ext4 { .. }) {
        return invalid("encode-overlay", "an upper that is not an ext4 disk");
    }
    let encoded = RemoteImage::encode(
        &request.upper,
        RootRole::OverlayUpper {
            layers: layer_digests,
            metadata: metadata_digest,
            direct,
            runtime: request.runtime,
        },
        profile,
        None,
        request.owner.artifact(),
        &request.out,
        &opts,
    )
    .context(BuildSnafu)?;
    store_manifest(&request.out, &encoded)?;
    images.push(entry("overlay_upper", &request.upper, &encoded));
    Ok(EncodeReport {
        manifest_digest: encoded.manifest.digest().to_string(),
        images,
        out: request.out.clone(),
    })
}

/// Encodes a plain ext4 disk as one layer over an all-zero base: for comparing readers; no node
/// registers it as a template.
pub fn encode_disk(
    image: &Path,
    out: &Path,
    owner: Owner,
    compression: ObjectCompression,
) -> Result<EncodeReport> {
    let profile = RemoteImage::profile(image).context(BuildSnafu)?;
    if !matches!(profile, FilesystemProfile::Ext4 { .. }) {
        return invalid("encode", "an image that is not an ext4 disk");
    }
    prepare_out(out)?;
    let encoded = RemoteImage::encode(
        image,
        RootRole::Disk,
        profile,
        None,
        owner.artifact(),
        out,
        &options(compression),
    )
    .context(BuildSnafu)?;
    store_manifest(out, &encoded)?;
    Ok(EncodeReport {
        manifest_digest: encoded.manifest.digest().to_string(),
        images: vec![entry("disk", image, &encoded)],
        out: out.to_path_buf(),
    })
}

/// What a manifest binds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Inspection {
    /// Its content digest.
    pub manifest_digest: String,
    /// Its artifact.
    pub artifact_id: String,
    /// Its kind.
    pub kind: String,
    /// Its owner.
    pub tenant_id: String,
    /// Whether every tenant may read it.
    pub published: bool,
    /// Its parent.
    pub parent: Option<String>,
    /// Its blobs: name, digest, size, media type.
    pub blobs: Vec<InspectedBlob>,
    /// The bytes it binds in all.
    pub total_bytes: u64,
}

/// One blob a manifest binds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InspectedBlob {
    /// Its name.
    pub name: String,
    /// Its digest.
    pub digest: String,
    /// Its size.
    pub size: u64,
    /// Its media type.
    pub media_type: String,
}

/// What the manifest at `path` binds, without reading an object: its bytes must be the
/// manifest's one encoding.
pub fn inspect(path: &Path) -> Result<Inspection> {
    let bytes = fs::read(path).context(IoSnafu {
        action: "read the manifest",
        path,
    })?;
    let frozen = Manifest::decode(&bytes).context(FormatSnafu)?;
    let manifest = frozen.document();
    Ok(Inspection {
        manifest_digest: frozen.digest().to_string(),
        artifact_id: manifest.artifact_id.to_string(),
        kind: manifest.kind.to_string(),
        tenant_id: manifest.tenant().to_string(),
        published: manifest.artifact_id.is_published(),
        parent: manifest.parent.map(|p| p.to_string()),
        total_bytes: manifest.blobs.iter().map(|b| b.size).sum(),
        blobs: manifest
            .blobs
            .iter()
            .map(|b| InspectedBlob {
                name: b.name.clone(),
                digest: b.digest.to_string(),
                size: b.size,
                media_type: b.media_type.clone(),
            })
            .collect(),
    })
}

/// A runtime as `--runtime` names it: `{"platform": {"os", "architecture"}, "boot":
/// {"kind": "linux_kernel"}}`; an overlay root boots the node's kernel.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeText {
    platform: PlatformText,
    boot: BootText,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlatformText {
    os: String,
    architecture: String,
}

impl PlatformText {
    fn architecture(&self) -> Result<Architecture> {
        match self.architecture.as_str() {
            "x86_64" => Ok(Architecture::X86_64),
            "aarch64" => Ok(Architecture::Aarch64),
            other => invalid("a runtime", format!("architecture `{other}`")),
        }
    }

    /// The platform of a guest whose root is a whole disk.
    pub(crate) fn whole_disk(&self) -> Result<Platform> {
        let os = match self.os.as_str() {
            "windows" => Os::Windows,
            "macos" => Os::Macos,
            other => return invalid("a runtime", format!("a whole disk of system `{other}`")),
        };
        Ok(Platform {
            os,
            architecture: self.architecture()?,
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BootText {
    kind: String,
}

/// Parses an overlay root's `--runtime`.
pub fn parse_runtime(text: &str) -> Result<Runtime> {
    let parsed: RuntimeText = serde_json::from_str(text).context(JsonSnafu {
        what: "a runtime".to_owned(),
    })?;
    let os = match parsed.platform.os.as_str() {
        "linux" => Os::Linux,
        "android" => Os::Android,
        other => return invalid("a runtime", format!("an overlay root of system `{other}`")),
    };
    let architecture = parsed.platform.architecture()?;
    if parsed.boot.kind != "linux_kernel" {
        return invalid("a runtime", "an overlay root boots the node's Linux kernel");
    }
    let runtime = Runtime {
        platform: Platform { os, architecture },
        boot: Boot::LinuxKernel,
    };
    runtime.validate().context(FormatSnafu)?;
    Ok(runtime)
}

#[cfg(test)]
#[path = "encode.test.rs"]
mod tests;
