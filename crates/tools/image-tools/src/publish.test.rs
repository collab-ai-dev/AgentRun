use std::path::{Path, PathBuf};

use agentrun_identity::{ContentDigest, TenantId};
use agentrun_image_builder::ObjectCompression;
use agentrun_origin::{FilesystemConfig, OriginConfig};

use super::{PublishRequest, publish, read_origin};
use crate::encode::{EncodeReport, OverlayEncode, Owner, encode_overlay};
use crate::testimage::{fake_upper, template};

fn encoded(dir: &Path, over_base: bool) -> (PathBuf, EncodeReport) {
    let built = template(dir, over_base);
    let upper = fake_upper(&dir.join("upper.ext4"));
    let out = dir.join("encoded");
    let (layers, metadata) = if over_base {
        (
            vec![built.join("lower.erofs"), built.join("layer-2.erofs")],
            Some(built.join("metadata.erofs")),
        )
    } else {
        (vec![built.join("lower.erofs")], None)
    };
    let report = encode_overlay(&OverlayEncode {
        layers,
        metadata,
        upper,
        direct: Vec::new(),
        runtime: None,
        out: out.clone(),
        owner: Owner {
            tenant: TenantId::parse("t0a1b2c3").unwrap(),
            published: false,
        },
        compression: ObjectCompression::Lz4 { block_kib: 16 },
    })
    .unwrap();
    (out, report)
}

fn origin(root: &Path) -> OriginConfig {
    OriginConfig::Filesystem(FilesystemConfig {
        id: "local".to_owned(),
        root: root.to_path_buf(),
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn every_object_goes_up_as_a_copy_and_the_body_names_them() {
    let dir = tempfile::tempdir().unwrap();
    let (out, report) = encoded(dir.path(), true);
    let root = dir.path().join("origin");
    let registration = publish(&PublishRequest {
        dir: out.clone(),
        origin: origin(&root),
        manifest: ContentDigest::parse(&report.manifest_digest).unwrap(),
        backend: Some("firecracker".to_owned()),
    })
    .await
    .unwrap();
    assert_eq!(registration.manifest_digest, report.manifest_digest);
    assert_eq!(registration.origin, "local");
    assert_eq!(registration.backend.as_deref(), Some("firecracker"));
    // Two layers and the image of metadata under the upper.
    assert_eq!(registration.lower_manifests.len(), 3);
    // A layer object and a document per image.
    assert_eq!(registration.copies.len(), 8);
    let upper = report.images.last().unwrap();
    assert_eq!(registration.root.name, upper.document);
    // Each copy holds the object's bytes under `objects/<name>.<copy>`.
    for copy in &registration.copies {
        let stored = root.join(format!("objects/{}.{}", copy.name, copy.copy));
        assert_eq!(
            std::fs::read(&stored).unwrap(),
            std::fs::read(out.join(&copy.name)).unwrap(),
            "{}",
            copy.name
        );
    }
    let names: Vec<&str> = registration
        .copies
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);
    // The manifests travel inline as their stored JSON.
    let stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join(&report.manifest_digest)).unwrap()).unwrap();
    assert_eq!(registration.manifest, stored);
    let body = serde_json::to_value(&registration).unwrap();
    assert!(body["root"]["copy"].is_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_root_of_one_layer_publishes_two_images() {
    let dir = tempfile::tempdir().unwrap();
    let (out, report) = encoded(dir.path(), false);
    let registration = publish(&PublishRequest {
        dir: out,
        origin: origin(&dir.path().join("origin")),
        manifest: ContentDigest::parse(&report.manifest_digest).unwrap(),
        backend: None,
    })
    .await
    .unwrap();
    assert_eq!(registration.lower_manifests.len(), 1);
    assert_eq!(registration.copies.len(), 4);
    assert!(
        serde_json::to_value(&registration)
            .unwrap()
            .get("backend")
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manifest_the_directory_lacks_or_misnames_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (out, report) = encoded(dir.path(), false);
    let missing = publish(&PublishRequest {
        dir: out.clone(),
        origin: origin(&dir.path().join("origin")),
        manifest: ContentDigest::from_bytes([9; 32]),
        backend: None,
    })
    .await;
    assert!(missing.is_err());
    // A manifest stored under another manifest's digest.
    let lower = &report.images[0].manifest_digest;
    std::fs::copy(out.join(lower), out.join(&report.manifest_digest)).unwrap();
    let misnamed = publish(&PublishRequest {
        dir: out,
        origin: origin(&dir.path().join("origin")),
        manifest: ContentDigest::parse(&report.manifest_digest).unwrap(),
        backend: None,
    })
    .await;
    assert!(misnamed.is_err());
}

#[test]
fn origin_configurations_parse_from_toml() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("origin.toml");
    std::fs::write(
        &path,
        "kind = \"filesystem\"\nid = \"local\"\nroot = \"/srv/origin\"\n",
    )
    .unwrap();
    assert_eq!(read_origin(&path).unwrap().id(), "local");
    std::fs::write(
        &path,
        "kind = \"filesystem\"\nid = \"local\"\nroot = \"/x\"\nextra = 1\n",
    )
    .unwrap();
    assert!(read_origin(&path).is_err());
    std::fs::write(&path, "kind = \"ftp\"\n").unwrap();
    assert!(read_origin(&path).is_err());
    assert!(read_origin(&dir.path().join("missing.toml")).is_err());
}
