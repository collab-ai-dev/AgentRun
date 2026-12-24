//! `agentrun-remote-image publish`: a template's objects uploaded to a durable origin, bottom up,
//! and the registration body that names them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_artifact_format::{DiskChainDocument, Frozen, Manifest, ObjectName, RootRole};
use agentrun_identity::ContentDigest;
use agentrun_origin::{
    ClientSettings, NoPermits, Origin, OriginClient, OriginConfig, PhysicalCopy, Upload,
};
use serde::Serialize;
use snafu::ResultExt;

use crate::error::{FormatSnafu, IoSnafu, JsonSnafu, OriginSnafu, Result, invalid};

/// What `publish` needs.
#[derive(Clone, Debug)]
pub struct PublishRequest {
    /// The directory an encode wrote: a complete-local origin.
    pub dir: PathBuf,
    /// The durable origin.
    pub origin: OriginConfig,
    /// The template's manifest: the upper's (or a disk's).
    pub manifest: ContentDigest,
    /// The backend the registration names, where given.
    pub backend: Option<String>,
}

/// An object and its copy on the origin.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct ObjectCopy {
    /// The object's name.
    pub name: String,
    /// Its copy.
    pub copy: String,
}

/// The body of `PUT /v1/templates/{owner}/{name}` this publication fills: the operator adds the
/// start, slots and audience.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Registration {
    /// The backend, where given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    /// The template's manifest digest.
    pub manifest_digest: String,
    /// The template's manifest.
    pub manifest: serde_json::Value,
    /// The manifests of the images under it, bottom up.
    pub lower_manifests: Vec<serde_json::Value>,
    /// The origin the objects went to.
    pub origin: String,
    /// The template's disk chain document's copy.
    pub root: ObjectCopy,
    /// Every object the manifests name, with its copy, by name.
    pub copies: Vec<ObjectCopy>,
    /// The root disk's size in bytes.
    pub virtual_size: u64,
    /// The runtime the template's disk chain document names, if it names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime: Option<serde_json::Value>,
}

/// One image of the template: its manifest and its disk chain document.
struct Image {
    manifest: Frozen<Manifest>,
    document: Frozen<DiskChainDocument>,
}

fn object_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(name)
}

fn load_image(dir: &Path, digest: &ContentDigest) -> Result<Image> {
    let path = object_path(dir, &digest.to_string());
    let bytes = fs::read(&path).context(IoSnafu {
        action: "read the manifest",
        path: &path,
    })?;
    let manifest = Manifest::decode(&bytes).context(FormatSnafu)?;
    if manifest.digest() != *digest {
        return invalid(
            "a manifest",
            format!("{} is stored under another digest", path.display()),
        );
    }
    let Some(chain) = manifest.blobs.iter().find(|b| b.name == "chain") else {
        return invalid(
            "a manifest",
            format!("{digest} names no disk chain document"),
        );
    };
    let path = object_path(dir, &chain.digest.to_string());
    let bytes = fs::read(&path).context(IoSnafu {
        action: "read the disk chain document",
        path: &path,
    })?;
    let document = DiskChainDocument::decode(&bytes).context(FormatSnafu)?;
    if bytes.len() as u64 != chain.size
        || agentrun_identity::ObjectDigest::of_bytes(&bytes) != chain.digest
    {
        return invalid(
            "a disk chain document",
            format!("{} is not its name", path.display()),
        );
    }
    Ok(Image { manifest, document })
}

fn manifest_json(image: &Image) -> Result<serde_json::Value> {
    serde_json::from_slice(image.manifest.bytes()).context(JsonSnafu {
        what: "a manifest".to_owned(),
    })
}

/// The runtime an image's document names, as the document writes it.
fn runtime_json(image: &Image) -> Result<Option<serde_json::Value>> {
    let document: serde_json::Value =
        serde_json::from_slice(image.document.bytes()).context(JsonSnafu {
            what: "a disk chain document".to_owned(),
        })?;
    Ok(document.pointer("/root/runtime").cloned())
}

/// Uploads the template's objects, bottom up and each before what names it, as new copies on
/// the origin, and answers the registration body. The template's manifest names its layers
/// and image of metadata by their manifests, read from the same directory.
pub async fn publish(request: &PublishRequest) -> Result<Registration> {
    let top = load_image(&request.dir, &request.manifest)?;
    let mut images = Vec::new();
    if let RootRole::OverlayUpper {
        layers, metadata, ..
    } = &top.document.root
    {
        for digest in layers.iter().chain(metadata) {
            images.push(load_image(&request.dir, digest)?);
        }
    }
    let lower_manifests = images
        .iter()
        .map(manifest_json)
        .collect::<Result<Vec<_>>>()?;
    images.push(top);

    let client = OriginClient::new(ClientSettings::default()).context(OriginSnafu)?;
    let origin = Origin::open(&request.origin, &client).context(OriginSnafu)?;
    origin.warmed().await.context(OriginSnafu)?;
    let mut copies: BTreeMap<String, ObjectCopy> = BTreeMap::new();
    for image in &images {
        // The layers before the document that names them.
        let mut blobs: Vec<_> = image.manifest.blobs.iter().collect();
        blobs.sort_by_key(|b| b.name == "chain");
        for blob in blobs {
            let name = ObjectName::Content(blob.digest);
            let text = name.to_string();
            if copies.contains_key(&text) {
                continue;
            }
            let path = object_path(&request.dir, &text);
            let file = fs::File::open(&path).context(IoSnafu {
                action: "open the object",
                path: &path,
            })?;
            let copy = PhysicalCopy::mint(name);
            Upload {
                origin: &origin,
                copy,
                size: blob.size,
                resume: None,
            }
            .send(Arc::new(file), Arc::new(NoPermits))
            .await
            .context(OriginSnafu)?;
            copies.insert(
                text.clone(),
                ObjectCopy {
                    name: text,
                    copy: copy.copy.to_string(),
                },
            );
        }
    }
    let Some(top) = images.last() else {
        return invalid("publish", "no image");
    };
    let Some(chain) = top.manifest.blobs.iter().find(|b| b.name == "chain") else {
        return invalid("a manifest", "no disk chain document");
    };
    let Some(root) = copies
        .get(&ObjectName::Content(chain.digest).to_string())
        .cloned()
    else {
        return invalid("publish", "the template's document has no copy");
    };
    Ok(Registration {
        backend: request.backend.clone(),
        manifest_digest: request.manifest.to_string(),
        manifest: manifest_json(top)?,
        lower_manifests,
        origin: origin.id().to_owned(),
        root,
        copies: copies.into_values().collect(),
        virtual_size: top.document.virtual_size,
        runtime: runtime_json(top)?,
    })
}

/// Parses an origin configuration file (TOML, tagged by `kind`).
pub fn read_origin(path: &Path) -> Result<OriginConfig> {
    let text = fs::read_to_string(path).context(IoSnafu {
        action: "read the origin configuration",
        path,
    })?;
    match toml::from_str::<OriginConfig>(&text) {
        Ok(config) => Ok(config),
        Err(error) => invalid("an origin configuration", error.to_string()),
    }
}

#[cfg(test)]
#[path = "publish.test.rs"]
mod tests;
