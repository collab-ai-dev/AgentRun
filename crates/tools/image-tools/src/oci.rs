//! OCI image documents: descriptors, indexes, manifests, configurations, and platforms.

use std::collections::BTreeMap;
use std::fmt;

use agentrun_identity::ObjectDigest;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{JsonSnafu, Result, bad_layout, invalid};

/// An OCI image index.
pub const MEDIA_OCI_INDEX: &str = "application/vnd.oci.image.index.v1+json";
/// An OCI image manifest.
pub const MEDIA_OCI_MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";
/// An OCI image configuration.
pub const MEDIA_OCI_CONFIG: &str = "application/vnd.oci.image.config.v1+json";
/// A Docker manifest list.
pub const MEDIA_DOCKER_LIST: &str = "application/vnd.docker.distribution.manifest.list.v2+json";
/// A Docker image manifest.
pub const MEDIA_DOCKER_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";
/// A Docker image configuration.
pub const MEDIA_DOCKER_CONFIG: &str = "application/vnd.docker.container.image.v1+json";
/// The annotation an OCI layout names an image by.
pub const ANNOTATION_REF_NAME: &str = "org.opencontainers.image.ref.name";
/// The annotation containerd names an image by.
pub const ANNOTATION_CONTAINERD_NAME: &str = "io.containerd.image.name";
/// The largest index, manifest or configuration read.
pub const MAX_DOCUMENT_BYTES: u64 = 4 << 20;

/// A content descriptor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Descriptor {
    /// The content's media type.
    #[serde(rename = "mediaType")]
    pub media_type: String,
    /// `sha256:<hex>`.
    pub digest: String,
    /// The content's size.
    pub size: u64,
    /// Annotations.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub annotations: BTreeMap<String, String>,
    /// The platform of a manifest an index names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<OciPlatform>,
}

impl Descriptor {
    /// The content's digest: SHA-256 only.
    pub fn digest(&self) -> Result<ObjectDigest> {
        parse_digest(&self.digest)
    }

    /// Whether it names an index.
    pub fn is_index(&self) -> bool {
        self.media_type == MEDIA_OCI_INDEX || self.media_type == MEDIA_DOCKER_LIST
    }
}

/// Parses `sha256:<64 lower-case hex>`; another algorithm is refused.
pub fn parse_digest(text: &str) -> Result<ObjectDigest> {
    match ObjectDigest::parse(text) {
        Ok(digest) => Ok(digest),
        Err(_) => invalid(
            "a digest",
            format!("`{text}` is not sha256:<64 hex digits>"),
        ),
    }
}

/// A platform as a descriptor states it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OciPlatform {
    /// The CPU architecture (`amd64`, `arm64`).
    pub architecture: String,
    /// The operating system.
    pub os: String,
    /// The OS version.
    #[serde(
        rename = "os.version",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub os_version: Option<String>,
    /// The CPU variant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

/// An image index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    /// 2.
    #[serde(rename = "schemaVersion")]
    pub schema_version: u32,
    /// The index's media type.
    #[serde(rename = "mediaType", default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// The manifests it names.
    pub manifests: Vec<Descriptor>,
    /// Annotations.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub annotations: BTreeMap<String, String>,
}

/// An image manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageManifest {
    /// 2.
    #[serde(rename = "schemaVersion")]
    pub schema_version: u32,
    /// The manifest's media type.
    #[serde(rename = "mediaType", default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// The configuration.
    pub config: Descriptor,
    /// The layers, base first.
    pub layers: Vec<Descriptor>,
    /// Annotations.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub annotations: BTreeMap<String, String>,
}

/// The parts of an image configuration a build reads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ImageConfig {
    /// The architecture.
    #[serde(default)]
    pub architecture: String,
    /// The operating system.
    #[serde(default)]
    pub os: String,
    /// The variant.
    #[serde(default)]
    pub variant: Option<String>,
    /// The execution parameters, kept whole for the report.
    #[serde(default)]
    pub config: Option<serde_json::Value>,
    /// The layers' diff IDs.
    pub rootfs: RootFs,
}

/// An image configuration's `rootfs`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RootFs {
    /// `layers`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The SHA-256 of each layer's uncompressed tar stream, base first.
    pub diff_ids: Vec<String>,
}

impl ImageConfig {
    /// Parses a configuration.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let config: ImageConfig = serde_json::from_slice(bytes).context(JsonSnafu {
            what: "an image configuration",
        })?;
        if config.rootfs.kind != "layers" {
            return bad_layout(format!("a rootfs of type `{}`", config.rootfs.kind));
        }
        Ok(config)
    }

    /// The diff IDs as digests.
    pub fn diff_ids(&self) -> Result<Vec<[u8; 32]>> {
        self.rootfs
            .diff_ids
            .iter()
            .map(|d| parse_digest(d).map(|d| *d.as_bytes()))
            .collect()
    }
}

/// An index or a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Document {
    /// An index of manifests.
    Index(Index),
    /// One image's manifest.
    Manifest(ImageManifest),
}

/// Parses an index or a manifest, by its own media type, else `hint`, else its shape.
pub fn parse_document(bytes: &[u8], hint: Option<&str>) -> Result<Document> {
    let value: serde_json::Value = serde_json::from_slice(bytes).context(JsonSnafu {
        what: "an image index or manifest",
    })?;
    let own = value.get("mediaType").and_then(|m| m.as_str());
    let media = own.or(hint).unwrap_or_default();
    let is_index = match media {
        MEDIA_OCI_INDEX | MEDIA_DOCKER_LIST => true,
        MEDIA_OCI_MANIFEST | MEDIA_DOCKER_MANIFEST => false,
        _ => value.get("manifests").is_some(),
    };
    if value.get("schemaVersion").and_then(|v| v.as_u64()) != Some(2) {
        return bad_layout("a document whose schemaVersion is not 2");
    }
    if is_index {
        let index: Index = serde_json::from_value(value).context(JsonSnafu {
            what: "an image index",
        })?;
        Ok(Document::Index(index))
    } else {
        let manifest: ImageManifest = serde_json::from_value(value).context(JsonSnafu {
            what: "an image manifest",
        })?;
        Ok(Document::Manifest(manifest))
    }
}

/// A platform as an operator names it: `os/architecture[/variant]`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PlatformSpec {
    /// The operating system.
    pub os: String,
    /// The architecture, in OCI's spelling.
    pub architecture: String,
    /// The variant.
    pub variant: Option<String>,
}

fn normalize_architecture(arch: &str) -> &str {
    match arch {
        "x86_64" | "x86-64" => "amd64",
        "aarch64" => "arm64",
        other => other,
    }
}

impl PlatformSpec {
    /// Parses `os/architecture[/variant]`.
    pub fn parse(text: &str) -> Result<Self> {
        let parts: Vec<&str> = text.split('/').collect();
        let valid = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
        };
        match parts.as_slice() {
            [os, arch] if valid(os) && valid(arch) => Ok(PlatformSpec {
                os: (*os).to_owned(),
                architecture: normalize_architecture(arch).to_owned(),
                variant: None,
            }),
            [os, arch, variant] if valid(os) && valid(arch) && valid(variant) => Ok(PlatformSpec {
                os: (*os).to_owned(),
                architecture: normalize_architecture(arch).to_owned(),
                variant: Some((*variant).to_owned()),
            }),
            _ => invalid(
                "a platform",
                format!("`{text}` is not os/architecture[/variant]"),
            ),
        }
    }

    /// Linux on the host's architecture.
    pub fn host() -> Self {
        PlatformSpec {
            os: "linux".to_owned(),
            architecture: normalize_architecture(std::env::consts::ARCH).to_owned(),
            variant: None,
        }
    }

    /// Whether a platform is this one; a variant is compared only where this one names it
    /// (arm64 without a variant is `v8`).
    pub fn matches(&self, os: &str, architecture: &str, variant: Option<&str>) -> bool {
        if os != self.os || normalize_architecture(architecture) != self.architecture {
            return false;
        }
        let Some(want) = &self.variant else {
            return true;
        };
        let have = variant.or(if self.architecture == "arm64" {
            Some("v8")
        } else {
            None
        });
        have == Some(want.as_str())
    }
}

impl fmt::Display for PlatformSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.os, self.architecture)?;
        if let Some(variant) = &self.variant {
            write!(f, "/{variant}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "oci.test.rs"]
mod tests;
