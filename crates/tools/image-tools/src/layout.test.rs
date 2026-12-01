use agentrun_identity::ObjectDigest;
use agentrun_image_builder::{ContentStore, Metadata, StagingTree};

use super::OciLayout;
use crate::oci::{ANNOTATION_REF_NAME, Descriptor, PlatformSpec};
use crate::testimage::{LayerSpec, TestImage, base_and_child, index_of, write_layout};

fn amd64() -> PlatformSpec {
    PlatformSpec::parse("linux/amd64").unwrap()
}

fn simple() -> TestImage {
    TestImage::build(
        &[
            LayerSpec::new(true).dir("etc/").file("etc/a", b"a"),
            LayerSpec::new(false).file("etc/b", b"b"),
        ],
        "amd64",
        &["/bin/true"],
    )
}

#[test]
fn an_image_resolves_by_name_digest_or_alone() {
    let dir = tempfile::tempdir().unwrap();
    let image = simple();
    let layout = write_layout(&dir.path().join("layout"), &[(&image, "1.0")]);
    let alone = layout.resolve(None, &amd64()).unwrap();
    assert_eq!(alone.manifest_digest.to_string(), image.manifest.digest);
    assert_eq!(alone.manifest.layers.len(), 2);
    assert_eq!(alone.platform.to_string(), "linux/amd64");
    for reference in [
        "1.0",
        "docker.io/library/app:1.0",
        image.manifest.digest.as_str(),
    ] {
        let found = layout.resolve(Some(reference), &amd64()).unwrap();
        assert_eq!(found.manifest_digest, alone.manifest_digest, "{reference}");
    }
    let error = layout.resolve(Some("2.0"), &amd64()).unwrap_err();
    assert!(
        error.to_string().contains("1.0"),
        "names what it holds: {error}"
    );
}

#[test]
fn a_layout_of_several_images_needs_a_reference() {
    let dir = tempfile::tempdir().unwrap();
    let (base, child) = base_and_child();
    let layout = write_layout(
        &dir.path().join("layout"),
        &[(&base, "base"), (&child, "child")],
    );
    let error = layout.resolve(None, &amd64()).unwrap_err();
    assert!(error.to_string().contains("--reference"), "{error}");
    let child_found = layout.resolve(Some("child"), &amd64()).unwrap();
    assert_eq!(child_found.manifest.layers.len(), 2);
}

#[test]
fn an_index_resolves_to_the_platform() {
    let dir = tempfile::tempdir().unwrap();
    let amd = simple();
    let arm = TestImage::build(
        &[LayerSpec::new(false).file("arm", b"arm")],
        "arm64",
        &["sh"],
    );
    let layout = OciLayout::create(&dir.path().join("layout")).unwrap();
    for image in [&amd, &arm] {
        for (digest, bytes) in &image.blobs {
            layout
                .write_blob(&ObjectDigest::parse(digest).unwrap(), bytes)
                .unwrap();
        }
    }
    let (bytes, mut descriptor) = index_of(&[&amd, &arm]);
    layout
        .write_blob(&ObjectDigest::parse(&descriptor.digest).unwrap(), &bytes)
        .unwrap();
    descriptor
        .annotations
        .insert(ANNOTATION_REF_NAME.to_owned(), "multi".to_owned());
    let mut index = layout.index().unwrap();
    index.manifests.push(descriptor);
    layout.write_index(&index).unwrap();

    let found = layout.resolve(Some("multi"), &amd64()).unwrap();
    assert_eq!(found.manifest_digest.to_string(), amd.manifest.digest);
    let arm64 = PlatformSpec::parse("linux/arm64").unwrap();
    let found = layout.resolve(Some("multi"), &arm64).unwrap();
    assert_eq!(found.manifest_digest.to_string(), arm.manifest.digest);
    let s390 = PlatformSpec::parse("linux/s390x").unwrap();
    let error = layout.resolve(Some("multi"), &s390).unwrap_err();
    assert!(error.to_string().contains("linux/amd64"), "{error}");
}

#[test]
fn an_image_of_another_platform_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let arm = TestImage::build(&[LayerSpec::new(false).file("x", b"x")], "arm64", &["sh"]);
    let layout = write_layout(&dir.path().join("layout"), &[(&arm, "arm")]);
    assert!(layout.resolve(None, &amd64()).is_err());
}

fn apply(layout: &OciLayout, reference: &str) -> crate::Result<StagingTree> {
    let scratch = tempfile::tempdir().unwrap();
    let mut store = ContentStore::create(&scratch.path().join("spill")).unwrap();
    let image = layout.resolve(Some(reference), &amd64())?;
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    let stats = layout.apply_layers(
        &image,
        0..image.manifest.layers.len(),
        &mut tree,
        &mut store,
    )?;
    assert_eq!(stats.len(), image.manifest.layers.len());
    Ok(tree)
}

#[test]
fn layers_apply_in_order_checked_against_their_descriptors() {
    let dir = tempfile::tempdir().unwrap();
    let layout = write_layout(&dir.path().join("layout"), &[(&simple(), "app")]);
    let tree = apply(&layout, "app").unwrap();
    assert!(tree.find(b"etc/a", false).unwrap().is_some());
    assert!(tree.find(b"etc/b", false).unwrap().is_some());
}

#[test]
fn a_damaged_layer_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let image = simple();
    let layout = write_layout(&dir.path().join("layout"), &[(&image, "app")]);
    // The plain layer, its bytes changed inside a file's data: the tar still reads.
    let plain = &image.layers[1];
    let path = layout.blob_path(&ObjectDigest::parse(&plain.digest).unwrap());
    let mut bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes[512], b'b', "the entry's data follows its header");
    bytes[512] = b'c';
    std::fs::write(&path, &bytes).unwrap();
    let error = apply(&layout, "app").unwrap_err();
    assert!(error.to_string().contains(&plain.digest), "{error}");

    // A layer cut short.
    let gz = &image.layers[0];
    let path = layout.blob_path(&ObjectDigest::parse(&gz.digest).unwrap());
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    assert!(apply(&layout, "app").is_err());
}

#[test]
fn a_layer_whose_stream_is_not_its_diff_id_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let image = simple();
    // A configuration naming another diff ID for the second layer.
    let config = image.blobs[&image.config.digest].clone();
    let mut value: serde_json::Value = serde_json::from_slice(&config).unwrap();
    value["rootfs"]["diff_ids"][1] =
        serde_json::Value::String(format!("sha256:{}", "0".repeat(64)));
    let config = serde_json::to_vec(&value).unwrap();
    let config_descriptor = Descriptor {
        digest: ObjectDigest::of_bytes(&config).to_string(),
        size: config.len() as u64,
        ..image.config.clone()
    };
    let manifest = crate::oci::ImageManifest {
        schema_version: 2,
        media_type: Some(crate::oci::MEDIA_OCI_MANIFEST.to_owned()),
        config: config_descriptor.clone(),
        layers: image.layers.clone(),
        annotations: Default::default(),
    };
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
    let layout = write_layout(&dir.path().join("layout"), &[(&image, "app")]);
    layout
        .write_blob(
            &ObjectDigest::parse(&config_descriptor.digest).unwrap(),
            &config,
        )
        .unwrap();
    let manifest_digest = ObjectDigest::of_bytes(&manifest_bytes);
    layout
        .write_blob(&manifest_digest, &manifest_bytes)
        .unwrap();
    let mut index = layout.index().unwrap();
    index.manifests = vec![Descriptor {
        media_type: crate::oci::MEDIA_OCI_MANIFEST.to_owned(),
        digest: manifest_digest.to_string(),
        size: manifest_bytes.len() as u64,
        annotations: [(ANNOTATION_REF_NAME.to_owned(), "app".to_owned())].into(),
        platform: None,
    }];
    layout.write_index(&index).unwrap();
    let error = apply(&layout, "app").unwrap_err();
    assert!(error.to_string().contains("uncompressed stream"), "{error}");
}

#[test]
fn blobs_are_read_only_at_their_digest_and_size() {
    let dir = tempfile::tempdir().unwrap();
    let image = simple();
    let layout = write_layout(&dir.path().join("layout"), &[(&image, "app")]);
    let mut wrong = image.config.clone();
    wrong.size += 1;
    assert!(layout.read_blob(&wrong, 1 << 20).is_err());
    assert!(
        layout.read_blob(&image.config, 4).is_err(),
        "past the limit"
    );
    assert!(layout.read_blob(&image.config, 1 << 20).is_ok());
    // A blob written under another digest is refused.
    assert!(
        layout
            .write_blob(&ObjectDigest::of_bytes(b"x"), b"y")
            .is_err()
    );
}

#[test]
fn layouts_are_made_new_and_opened_by_their_marker() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout");
    OciLayout::create(&path).unwrap();
    assert!(
        OciLayout::create(&path).is_err(),
        "never over an existing one"
    );
    assert!(OciLayout::open(&path).is_ok());
    std::fs::write(
        path.join("oci-layout"),
        br#"{"imageLayoutVersion":"2.0.0"}"#,
    )
    .unwrap();
    assert!(OciLayout::open(&path).is_err());
    assert!(OciLayout::open(dir.path()).is_err());
}
