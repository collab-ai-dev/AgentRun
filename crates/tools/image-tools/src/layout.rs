//! An OCI image layout: `oci-layout`, `index.json` and content-addressed blobs.

use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use agentrun_identity::ObjectDigest;
use agentrun_image_builder::{
    ContentStore, DigestReader, LayerCompression, LayerStats, StagingTree, apply_layer,
};
use snafu::ResultExt;

use crate::error::{BuildSnafu, IoSnafu, JsonSnafu, MismatchSnafu, Result, bad_layout, invalid};
use crate::oci::{
    ANNOTATION_CONTAINERD_NAME, ANNOTATION_REF_NAME, Descriptor, Document, ImageConfig,
    ImageManifest, Index, MAX_DOCUMENT_BYTES, MEDIA_OCI_INDEX, PlatformSpec, parse_digest,
    parse_document,
};

/// The layout's marker file.
pub const OCI_LAYOUT_FILE: &str = "oci-layout";
/// The layout's index.
pub const INDEX_FILE: &str = "index.json";
/// The marker's content.
const OCI_LAYOUT_CONTENT: &str = "{\"imageLayoutVersion\":\"1.0.0\"}";
/// How deep indexes may nest.
const MAX_NESTING: usize = 4;

/// An image resolved in a layout: its manifest and configuration, checked against their
/// descriptors.
#[derive(Clone, Debug)]
pub struct ResolvedImage {
    /// The manifest's digest: the image's identity.
    pub manifest_digest: ObjectDigest,
    /// The manifest.
    pub manifest: ImageManifest,
    /// The configuration.
    pub config: ImageConfig,
    /// The platform the configuration states.
    pub platform: PlatformSpec,
}

impl ResolvedImage {
    /// The layers' diff IDs.
    pub fn diff_ids(&self) -> Result<Vec<[u8; 32]>> {
        self.config.diff_ids()
    }
}

/// An OCI image layout on disk.
#[derive(Clone, Debug)]
pub struct OciLayout {
    root: PathBuf,
}

impl OciLayout {
    /// Opens the layout at `root`: its marker must state version 1.0.0.
    pub fn open(root: &Path) -> Result<Self> {
        let marker = root.join(OCI_LAYOUT_FILE);
        let bytes = fs::read(&marker).context(IoSnafu {
            action: "read",
            path: &marker,
        })?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).context(JsonSnafu {
            what: "the oci-layout marker",
        })?;
        if value.get("imageLayoutVersion").and_then(|v| v.as_str()) != Some("1.0.0") {
            return bad_layout("an oci-layout marker that is not version 1.0.0");
        }
        Ok(OciLayout {
            root: root.to_path_buf(),
        })
    }

    /// Creates an empty layout at `root`, which must not exist.
    pub fn create(root: &Path) -> Result<Self> {
        fs::create_dir(root).context(IoSnafu {
            action: "create the layout",
            path: root,
        })?;
        let blobs = root.join("blobs").join("sha256");
        fs::create_dir_all(&blobs).context(IoSnafu {
            action: "create",
            path: &blobs,
        })?;
        let marker = root.join(OCI_LAYOUT_FILE);
        fs::write(&marker, OCI_LAYOUT_CONTENT).context(IoSnafu {
            action: "write",
            path: &marker,
        })?;
        let layout = OciLayout {
            root: root.to_path_buf(),
        };
        layout.write_index(&Index {
            schema_version: 2,
            media_type: Some(MEDIA_OCI_INDEX.to_owned()),
            manifests: Vec::new(),
            annotations: Default::default(),
        })?;
        Ok(layout)
    }

    /// The layout's directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where the blob `digest` is.
    pub fn blob_path(&self, digest: &ObjectDigest) -> PathBuf {
        let text = digest.to_string();
        let hex = text.trim_start_matches("sha256:");
        self.root.join("blobs").join("sha256").join(hex)
    }

    /// Whether the layout holds the blob at its size.
    pub fn has_blob(&self, digest: &ObjectDigest, size: u64) -> bool {
        fs::metadata(self.blob_path(digest)).is_ok_and(|m| m.is_file() && m.len() == size)
    }

    /// Reads a small blob whole and checks it against its descriptor's size and digest.
    pub fn read_blob(&self, descriptor: &Descriptor, limit: u64) -> Result<Vec<u8>> {
        let digest = descriptor.digest()?;
        if descriptor.size > limit {
            return bad_layout(format!(
                "{} is {} bytes, past {limit}",
                descriptor.digest, descriptor.size
            ));
        }
        let path = self.blob_path(&digest);
        let mut bytes = Vec::with_capacity(descriptor.size as usize);
        File::open(&path)
            .context(IoSnafu {
                action: "open the blob",
                path: &path,
            })?
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .context(IoSnafu {
                action: "read the blob",
                path: &path,
            })?;
        check_bytes(&descriptor.digest, &digest, descriptor.size, &bytes)?;
        Ok(bytes)
    }

    /// The layout's index.
    pub fn index(&self) -> Result<Index> {
        let path = self.root.join(INDEX_FILE);
        let bytes = fs::read(&path).context(IoSnafu {
            action: "read",
            path: &path,
        })?;
        if bytes.len() as u64 > MAX_DOCUMENT_BYTES {
            return bad_layout("an index.json past 4 MiB");
        }
        match parse_document(&bytes, Some(MEDIA_OCI_INDEX))? {
            Document::Index(index) => Ok(index),
            Document::Manifest(_) => bad_layout("an index.json that is a manifest"),
        }
    }

    /// Writes the layout's index.
    pub fn write_index(&self, index: &Index) -> Result<()> {
        let path = self.root.join(INDEX_FILE);
        let bytes = serde_json::to_vec(index).context(JsonSnafu { what: "the index" })?;
        let temp = self.root.join(".index.json.partial");
        fs::write(&temp, &bytes).context(IoSnafu {
            action: "write",
            path: &temp,
        })?;
        fs::rename(&temp, &path).context(IoSnafu {
            action: "rename into",
            path: &path,
        })
    }

    /// Writes a blob whose digest is `digest`; a blob already held at its size is kept.
    pub fn write_blob(&self, digest: &ObjectDigest, bytes: &[u8]) -> Result<()> {
        check_bytes(&digest.to_string(), digest, bytes.len() as u64, bytes)?;
        if self.has_blob(digest, bytes.len() as u64) {
            return Ok(());
        }
        let path = self.blob_path(digest);
        let temp = path.with_extension("partial");
        let mut file = File::create(&temp).context(IoSnafu {
            action: "create",
            path: &temp,
        })?;
        file.write_all(bytes).context(IoSnafu {
            action: "write",
            path: &temp,
        })?;
        fs::rename(&temp, &path).context(IoSnafu {
            action: "rename into",
            path: &path,
        })
    }

    /// Resolves an image by `reference` (a name the index annotates, or a digest; none where
    /// the index holds one image) and, through any index, to `platform`; reads and checks its
    /// manifest and configuration.
    pub fn resolve(
        &self,
        reference: Option<&str>,
        platform: &PlatformSpec,
    ) -> Result<ResolvedImage> {
        let index = self.index()?;
        let mut descriptor = self.pick(&index, reference)?;
        for _ in 0..MAX_NESTING {
            let bytes = self.read_blob(&descriptor, MAX_DOCUMENT_BYTES)?;
            match parse_document(&bytes, Some(&descriptor.media_type))? {
                Document::Index(nested) => {
                    descriptor = pick_platform(&nested, platform)?;
                }
                Document::Manifest(manifest) => {
                    return self.finish(descriptor.digest()?, manifest, platform);
                }
            }
        }
        bad_layout("indexes nested past 4 levels")
    }

    fn pick(&self, index: &Index, reference: Option<&str>) -> Result<Descriptor> {
        let names: Vec<&str> = index
            .manifests
            .iter()
            .filter_map(|d| d.annotations.get(ANNOTATION_REF_NAME).map(String::as_str))
            .collect();
        let Some(reference) = reference else {
            return match index.manifests.as_slice() {
                [one] => Ok(one.clone()),
                [] => bad_layout("the layout holds no image"),
                _ => bad_layout(format!(
                    "the layout holds {} images; name one with --reference (names: {})",
                    index.manifests.len(),
                    names.join(", ")
                )),
            };
        };
        if reference.starts_with("sha256:") {
            let digest = parse_digest(reference)?;
            if let Some(found) = index.manifests.iter().find(|d| d.digest == reference) {
                return Ok(found.clone());
            }
            let path = self.blob_path(&digest);
            let size = fs::metadata(&path)
                .context(IoSnafu {
                    action: "find the blob",
                    path: &path,
                })?
                .len();
            let bytes = self.read_blob(
                &Descriptor {
                    media_type: String::new(),
                    digest: reference.to_owned(),
                    size,
                    annotations: Default::default(),
                    platform: None,
                },
                MAX_DOCUMENT_BYTES,
            )?;
            let media_type = match parse_document(&bytes, None)? {
                Document::Index(_) => crate::oci::MEDIA_OCI_INDEX,
                Document::Manifest(_) => crate::oci::MEDIA_OCI_MANIFEST,
            };
            return Ok(Descriptor {
                media_type: media_type.to_owned(),
                digest: reference.to_owned(),
                size,
                annotations: Default::default(),
                platform: None,
            });
        }
        let tag = reference
            .rsplit_once(':')
            .map(|(_, t)| t)
            .filter(|t| !t.contains('/'));
        let matches: Vec<&Descriptor> = index
            .manifests
            .iter()
            .filter(|d| {
                let name = d.annotations.get(ANNOTATION_REF_NAME).map(String::as_str);
                let full = d
                    .annotations
                    .get(ANNOTATION_CONTAINERD_NAME)
                    .map(String::as_str);
                name == Some(reference) || full == Some(reference) || (tag.is_some() && name == tag)
            })
            .collect();
        match matches.as_slice() {
            [] => bad_layout(format!(
                "no image named `{reference}` (names: {})",
                names.join(", ")
            )),
            [first, rest @ ..] if rest.iter().all(|d| d.digest == first.digest) => {
                Ok((*first).clone())
            }
            _ => bad_layout(format!("`{reference}` names more than one image")),
        }
    }

    fn finish(
        &self,
        manifest_digest: ObjectDigest,
        manifest: ImageManifest,
        platform: &PlatformSpec,
    ) -> Result<ResolvedImage> {
        let bytes = self.read_blob(&manifest.config, MAX_DOCUMENT_BYTES)?;
        let config = ImageConfig::parse(&bytes)?;
        if !platform.matches(&config.os, &config.architecture, config.variant.as_deref()) {
            return bad_layout(format!(
                "the image is {}/{}, not {platform}",
                config.os, config.architecture
            ));
        }
        if config.rootfs.diff_ids.len() != manifest.layers.len() {
            return bad_layout(format!(
                "{} layers and {} diff IDs",
                manifest.layers.len(),
                config.rootfs.diff_ids.len()
            ));
        }
        for layer in &manifest.layers {
            if LayerCompression::from_media_type(&layer.media_type).is_none() {
                return bad_layout(format!("a layer of media type `{}`", layer.media_type));
            }
            layer.digest()?;
        }
        config.diff_ids()?;
        let platform = PlatformSpec {
            os: config.os.clone(),
            architecture: config.architecture.clone(),
            variant: config.variant.clone(),
        };
        Ok(ResolvedImage {
            manifest_digest,
            manifest,
            config,
            platform,
        })
    }

    /// Applies the image's layers `range`, in order, to `tree`: each layer's bytes are checked
    /// against its descriptor's digest and size, and its uncompressed stream against its diff
    /// ID.
    pub fn apply_layers(
        &self,
        image: &ResolvedImage,
        range: Range<usize>,
        tree: &mut StagingTree,
        store: &mut ContentStore,
    ) -> Result<Vec<LayerStats>> {
        let diff_ids = image.diff_ids()?;
        let mut out = Vec::with_capacity(range.len());
        for i in range {
            let Some(layer) = image.manifest.layers.get(i) else {
                return invalid(
                    "a layer",
                    format!("layer {i} of {}", image.manifest.layers.len()),
                );
            };
            let Some(compression) = LayerCompression::from_media_type(&layer.media_type) else {
                return bad_layout(format!("a layer of media type `{}`", layer.media_type));
            };
            let digest = layer.digest()?;
            let path = self.blob_path(&digest);
            let file = File::open(&path).context(IoSnafu {
                action: "open the layer",
                path: &path,
            })?;
            let mut reader = DigestReader::new(BufReader::with_capacity(1 << 20, file));
            let stats = apply_layer(tree, store, &mut reader, compression).context(BuildSnafu)?;
            let (actual, size) = reader.finish().context(IoSnafu {
                action: "read the layer",
                path: &path,
            })?;
            check_digest(&layer.digest, &digest, layer.size, &actual, size)?;
            if stats.diff_id != diff_ids[i] {
                return MismatchSnafu {
                    what: format!("layer {}'s uncompressed stream", layer.digest),
                    expected: image.config.rootfs.diff_ids[i].clone(),
                    actual: ObjectDigest::from_bytes(stats.diff_id).to_string(),
                }
                .fail();
            }
            out.push(stats);
        }
        Ok(out)
    }
}

fn check_digest(
    what: &str,
    digest: &ObjectDigest,
    size: u64,
    actual: &[u8; 32],
    actual_size: u64,
) -> Result<()> {
    if actual_size != size {
        return MismatchSnafu {
            what: format!("blob {what}"),
            expected: format!("{size} bytes"),
            actual: format!("{actual_size} bytes"),
        }
        .fail();
    }
    if actual != digest.as_bytes() {
        return MismatchSnafu {
            what: format!("blob {what}"),
            expected: digest.to_string(),
            actual: ObjectDigest::from_bytes(*actual).to_string(),
        }
        .fail();
    }
    Ok(())
}

/// Checks bytes against a descriptor's digest and size.
pub(crate) fn check_bytes(
    what: &str,
    digest: &ObjectDigest,
    size: u64,
    bytes: &[u8],
) -> Result<()> {
    let actual = ObjectDigest::of_bytes(bytes);
    check_digest(what, digest, size, actual.as_bytes(), bytes.len() as u64)
}

/// The manifest an index names for `platform`; attestation manifests (platform
/// `unknown/unknown`) are skipped.
pub(crate) fn pick_platform(index: &Index, platform: &PlatformSpec) -> Result<Descriptor> {
    let mut seen = Vec::new();
    for descriptor in &index.manifests {
        let Some(p) = &descriptor.platform else {
            continue;
        };
        seen.push(format!("{}/{}", p.os, p.architecture));
        if platform.matches(&p.os, &p.architecture, p.variant.as_deref()) {
            return Ok(descriptor.clone());
        }
    }
    bad_layout(format!(
        "no manifest for {platform} (platforms: {})",
        seen.join(", ")
    ))
}

#[cfg(test)]
#[path = "layout.test.rs"]
mod tests;
