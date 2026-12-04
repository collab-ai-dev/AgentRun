//! Tiny OCI images built in tests: tar layers, a configuration, a manifest, an index, as blobs
//! and as an OCI layout.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use agentrun_identity::ObjectDigest;

use crate::layout::OciLayout;
use crate::oci::{
    ANNOTATION_REF_NAME, Descriptor, ImageManifest, Index, MEDIA_OCI_CONFIG, MEDIA_OCI_INDEX,
    MEDIA_OCI_MANIFEST, OciPlatform, PlatformSpec,
};
use crate::template::{TemplateOptions, UpperMode, build_template};

/// One layer: its tar entries.
pub(crate) struct LayerSpec {
    pub(crate) files: Vec<(String, Vec<u8>)>,
    pub(crate) dirs: Vec<String>,
    pub(crate) gzip: bool,
}

impl LayerSpec {
    pub(crate) fn new(gzip: bool) -> Self {
        LayerSpec {
            files: Vec::new(),
            dirs: Vec::new(),
            gzip,
        }
    }

    pub(crate) fn file(mut self, path: &str, data: &[u8]) -> Self {
        self.files.push((path.to_owned(), data.to_vec()));
        self
    }

    pub(crate) fn dir(mut self, path: &str) -> Self {
        self.dirs.push(path.to_owned());
        self
    }

    /// The uncompressed tar stream.
    pub(crate) fn tar(&self) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for dir in &self.dirs {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Directory);
            header.set_mode(0o755);
            header.set_size(0);
            header.set_mtime(1_600_000_000);
            header.set_uid(0);
            header.set_gid(0);
            builder
                .append_data(&mut header, dir, std::io::empty())
                .unwrap();
        }
        for (path, data) in &self.files {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Regular);
            header.set_mode(0o644);
            header.set_size(data.len() as u64);
            header.set_mtime(1_600_000_000);
            header.set_uid(0);
            header.set_gid(0);
            builder
                .append_data(&mut header, path, data.as_slice())
                .unwrap();
        }
        builder.into_inner().unwrap()
    }
}

/// An image's blobs and descriptors.
pub(crate) struct TestImage {
    pub(crate) blobs: BTreeMap<String, Vec<u8>>,
    pub(crate) manifest: Descriptor,
    pub(crate) config: Descriptor,
    pub(crate) layers: Vec<Descriptor>,
}

fn descriptor(media_type: &str, bytes: &[u8]) -> Descriptor {
    Descriptor {
        media_type: media_type.to_owned(),
        digest: ObjectDigest::of_bytes(bytes).to_string(),
        size: bytes.len() as u64,
        annotations: BTreeMap::new(),
        platform: None,
    }
}

impl TestImage {
    /// An image of `layers` for `architecture`, with a configuration naming `cmd`.
    pub(crate) fn build(layers: &[LayerSpec], architecture: &str, cmd: &[&str]) -> Self {
        let mut blobs = BTreeMap::new();
        let mut descriptors = Vec::new();
        let mut diff_ids = Vec::new();
        for layer in layers {
            let tar = layer.tar();
            diff_ids.push(ObjectDigest::of_bytes(&tar).to_string());
            let (bytes, media) = if layer.gzip {
                let mut gz =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
                gz.write_all(&tar).unwrap();
                (
                    gz.finish().unwrap(),
                    "application/vnd.oci.image.layer.v1.tar+gzip",
                )
            } else {
                (tar, "application/vnd.oci.image.layer.v1.tar")
            };
            let d = descriptor(media, &bytes);
            blobs.insert(d.digest.clone(), bytes);
            descriptors.push(d);
        }
        let config = serde_json::json!({
            "architecture": architecture,
            "os": "linux",
            "config": {
                "Env": ["PATH=/usr/bin:/bin", "LANG=C.UTF-8"],
                "Cmd": cmd,
                "WorkingDir": "/srv",
            },
            "rootfs": {"type": "layers", "diff_ids": diff_ids},
        });
        let config_bytes = serde_json::to_vec(&config).unwrap();
        let config = descriptor(MEDIA_OCI_CONFIG, &config_bytes);
        blobs.insert(config.digest.clone(), config_bytes);
        let manifest = ImageManifest {
            schema_version: 2,
            media_type: Some(MEDIA_OCI_MANIFEST.to_owned()),
            config: config.clone(),
            layers: descriptors.clone(),
            annotations: BTreeMap::new(),
        };
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
        let mut manifest_descriptor = descriptor(MEDIA_OCI_MANIFEST, &manifest_bytes);
        manifest_descriptor.platform = Some(OciPlatform {
            architecture: architecture.to_owned(),
            os: "linux".to_owned(),
            os_version: None,
            variant: None,
        });
        blobs.insert(manifest_descriptor.digest.clone(), manifest_bytes);
        TestImage {
            blobs,
            manifest: manifest_descriptor,
            config,
            layers: descriptors,
        }
    }
}

/// An index of several images, with its bytes.
pub(crate) fn index_of(images: &[&TestImage]) -> (Vec<u8>, Descriptor) {
    let index = Index {
        schema_version: 2,
        media_type: Some(MEDIA_OCI_INDEX.to_owned()),
        manifests: images.iter().map(|i| i.manifest.clone()).collect(),
        annotations: BTreeMap::new(),
    };
    let bytes = serde_json::to_vec(&index).unwrap();
    let d = descriptor(MEDIA_OCI_INDEX, &bytes);
    (bytes, d)
}

/// Writes images into a new layout at `dir`, each named in its index by `name`.
pub(crate) fn write_layout(dir: &Path, images: &[(&TestImage, &str)]) -> OciLayout {
    let layout = OciLayout::create(dir).unwrap();
    let mut index = layout.index().unwrap();
    for (image, name) in images {
        for (digest, bytes) in &image.blobs {
            layout
                .write_blob(&ObjectDigest::parse(digest).unwrap(), bytes)
                .unwrap();
        }
        let mut d = image.manifest.clone();
        d.annotations
            .insert(ANNOTATION_REF_NAME.to_owned(), (*name).to_owned());
        index.manifests.push(d);
    }
    layout.write_index(&index).unwrap();
    layout
}

/// The base image and a child that adds a layer, the typical pair of an explicit base.
pub(crate) fn base_and_child() -> (TestImage, TestImage) {
    let base_layers = || {
        vec![
            LayerSpec::new(true)
                .dir("etc/")
                .file("etc/hosts", b"")
                .file("etc/os-release", b"ID=base\n")
                .dir("usr/bin/")
                .file("usr/bin/tool", b"#!/bin/sh\necho base\n"),
        ]
    };
    let base = TestImage::build(&base_layers(), "amd64", &["/bin/sh"]);
    let mut child_layers = base_layers();
    child_layers.push(
        LayerSpec::new(false)
            .file("srv/app.py", b"print('hi')\n")
            .file("etc/os-release", b"ID=child\n")
            .file("usr/bin/.wh.tool", b""),
    );
    let child = TestImage::build(&child_layers, "amd64", &["python3", "/srv/app.py"]);
    (base, child)
}

/// A sparse file whose superblock reads as a template's writable disk.
pub(crate) fn fake_upper(path: &Path) -> PathBuf {
    let file = std::fs::File::create(path).unwrap();
    file.set_len(32 << 20).unwrap();
    let mut sb = vec![0u8; 1024];
    sb[0x18..0x1c].copy_from_slice(&2u32.to_le_bytes());
    sb[0x38..0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    sb[0x60..0x64].copy_from_slice(&0x2c2u32.to_le_bytes());
    file.write_all_at(&sb, 1024).unwrap();
    file.write_all_at(&[7u8; 8192], 8 << 20).unwrap();
    path.to_path_buf()
}

/// Builds the child image of the test layout, over the base where asked.
pub(crate) fn template(dir: &Path, over_base: bool) -> PathBuf {
    let (base, child) = base_and_child();
    let layout = dir.join("layout");
    if !layout.exists() {
        write_layout(&layout, &[(&base, "base"), (&child, "child")]);
    }
    let output = dir.join(if over_base { "based" } else { "plain" });
    build_template(&TemplateOptions {
        layout,
        reference: Some("child".to_owned()),
        platform: PlatformSpec::parse("linux/amd64").unwrap(),
        size: 64 << 20,
        direct: Vec::new(),
        base: over_base.then(|| "base".to_owned()),
        output: output.clone(),
        upper: UpperMode::TreeOnly,
    })
    .unwrap();
    output
}
