use std::path::Path;

use agentrun_artifact_format::{Architecture, Boot, DiskChainDocument, Os, RootRole};
use agentrun_identity::TenantId;
use agentrun_image_builder::ObjectCompression;

use super::{OverlayEncode, Owner, encode_disk, encode_overlay, inspect, parse_runtime};
use crate::testimage::{fake_upper, template};

fn owner() -> Owner {
    Owner {
        tenant: TenantId::parse("t0a1b2c3").unwrap(),
        published: false,
    }
}

fn document(out: &Path, name: &str) -> DiskChainDocument {
    let bytes = std::fs::read(out.join(name)).unwrap();
    DiskChainDocument::decode(&bytes)
        .unwrap()
        .document()
        .clone()
}

#[test]
fn an_overlay_root_of_one_layer_encodes_bottom_up() {
    let dir = tempfile::tempdir().unwrap();
    let built = template(dir.path(), false);
    let upper = fake_upper(&dir.path().join("upper.ext4"));
    let out = dir.path().join("origin");
    let report = encode_overlay(&OverlayEncode {
        layers: vec![built.join("lower.erofs")],
        metadata: None,
        upper,
        direct: vec!["/workspace".into(), "/home/user".into()],
        runtime: None,
        out: out.clone(),
        owner: owner(),
        compression: ObjectCompression::Lz4 { block_kib: 16 },
    })
    .unwrap();
    let roles: Vec<&str> = report.images.iter().map(|i| i.role.as_str()).collect();
    assert_eq!(roles, ["overlay_lower", "overlay_upper"]);
    assert_eq!(report.manifest_digest, report.images[1].manifest_digest);

    // Every manifest is stored under its digest and states what it binds.
    for image in &report.images {
        let inspected = inspect(&out.join(&image.manifest_digest)).unwrap();
        assert_eq!(inspected.manifest_digest, image.manifest_digest);
        assert_eq!(inspected.kind, "rootfs");
        assert_eq!(inspected.tenant_id, "t0a1b2c3");
        let names: Vec<&str> = inspected.blobs.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["chain", "layers/0"]);
        assert_eq!(inspected.blobs[1].digest, image.layer);
        assert!(out.join(&image.layer).is_file());
        assert!(out.join(&image.document).is_file());
    }
    let lower = document(&out, &report.images[0].document);
    assert_eq!(lower.root, RootRole::OverlayLower);
    let upper = document(&out, &report.images[1].document);
    let RootRole::OverlayUpper {
        layers,
        metadata,
        direct,
        runtime,
    } = upper.root
    else {
        panic!("not an upper: {:?}", upper.root);
    };
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].to_string(), report.images[0].manifest_digest);
    assert!(metadata.is_none());
    assert_eq!(direct, ["/home/user", "/workspace"], "sorted");
    assert!(runtime.is_none());
}

#[test]
fn an_overlay_root_over_a_base_names_its_image_of_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let built = template(dir.path(), true);
    let upper = fake_upper(&dir.path().join("upper.ext4"));
    let out = dir.path().join("origin");
    let request = OverlayEncode {
        layers: vec![built.join("lower.erofs"), built.join("layer-2.erofs")],
        metadata: Some(built.join("metadata.erofs")),
        upper,
        direct: Vec::new(),
        runtime: Some(parse_runtime(
            r#"{"platform":{"os":"android","architecture":"x86_64"},"boot":{"kind":"linux_kernel"}}"#,
        )
        .unwrap()),
        out: out.clone(),
        owner: owner(),
        compression: ObjectCompression::None,
    };
    let report = encode_overlay(&request).unwrap();
    let roles: Vec<&str> = report.images.iter().map(|i| i.role.as_str()).collect();
    assert_eq!(
        roles,
        [
            "overlay_lower",
            "overlay_lower",
            "overlay_metadata",
            "overlay_upper"
        ]
    );
    let metadata = document(&out, &report.images[2].document);
    let RootRole::OverlayMetadata { layers } = &metadata.root else {
        panic!("{:?}", metadata.root);
    };
    assert_eq!(layers.len(), 2);
    let upper = document(&out, &report.images[3].document);
    let RootRole::OverlayUpper {
        metadata: named,
        runtime,
        ..
    } = &upper.root
    else {
        panic!("{:?}", upper.root);
    };
    assert_eq!(
        named.map(|d| d.to_string()).as_deref(),
        Some(report.images[2].manifest_digest.as_str())
    );
    assert_eq!(runtime.unwrap().platform.os, Os::Android);

    // Layers out of order fail the check of the image of metadata.
    let mut swapped = request.clone();
    swapped.layers.reverse();
    swapped.out = dir.path().join("other");
    assert!(encode_overlay(&swapped).is_err());
}

#[test]
fn an_overlay_root_is_named_whole_or_refused() {
    let dir = tempfile::tempdir().unwrap();
    let built = template(dir.path(), true);
    let upper = fake_upper(&dir.path().join("upper.ext4"));
    let base = OverlayEncode {
        layers: vec![built.join("lower.erofs"), built.join("layer-2.erofs")],
        metadata: None,
        upper,
        direct: Vec::new(),
        runtime: None,
        out: dir.path().join("origin"),
        owner: owner(),
        compression: ObjectCompression::Lz4 { block_kib: 16 },
    };
    assert!(
        encode_overlay(&base).is_err(),
        "two layers need an image of metadata"
    );
    let mut one = base.clone();
    one.layers.truncate(1);
    one.metadata = Some(built.join("metadata.erofs"));
    assert!(encode_overlay(&one).is_err(), "one layer takes none");
    let mut none = base.clone();
    none.layers.clear();
    assert!(encode_overlay(&none).is_err());
    let mut bad_direct = base.clone();
    bad_direct.metadata = Some(built.join("metadata.erofs"));
    bad_direct.direct = vec!["/proc/x".into()];
    assert!(encode_overlay(&bad_direct).is_err());
    let mut erofs_upper = base.clone();
    erofs_upper.metadata = Some(built.join("metadata.erofs"));
    erofs_upper.upper = built.join("lower.erofs");
    assert!(encode_overlay(&erofs_upper).is_err());
}

#[test]
fn a_plain_disk_encodes_as_one_layer() {
    let dir = tempfile::tempdir().unwrap();
    let disk = fake_upper(&dir.path().join("disk.ext4"));
    let out = dir.path().join("origin");
    let report = encode_disk(
        &disk,
        &out,
        owner(),
        ObjectCompression::Lz4 { block_kib: 16 },
    )
    .unwrap();
    assert_eq!(report.images.len(), 1);
    assert_eq!(report.images[0].role, "disk");
    assert_eq!(report.images[0].virtual_size, 32 << 20);
    let doc = document(&out, &report.images[0].document);
    assert_eq!(doc.root, RootRole::Disk);
    // The disk's bootstrap is small, so the document carries it.
    assert!(doc.bootstrap.iter().all(|b| b.bytes.is_some()));
    let built = template(dir.path(), false);
    assert!(
        encode_disk(
            &built.join("lower.erofs"),
            &out,
            owner(),
            ObjectCompression::None
        )
        .is_err()
    );
}

#[test]
fn a_manifest_that_is_not_its_one_encoding_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let disk = fake_upper(&dir.path().join("disk.ext4"));
    let out = dir.path().join("origin");
    let report = encode_disk(&disk, &out, owner(), ObjectCompression::None).unwrap();
    let bytes = std::fs::read(out.join(&report.manifest_digest)).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let pretty = dir.path().join("pretty.json");
    std::fs::write(&pretty, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    assert!(inspect(&pretty).is_err());
    assert!(inspect(&dir.path().join("missing")).is_err());
}

#[test]
fn runtimes_name_an_overlay_roots_system() {
    let runtime = parse_runtime(
        r#"{"platform":{"os":"linux","architecture":"aarch64"},"boot":{"kind":"linux_kernel"}}"#,
    )
    .unwrap();
    assert_eq!(runtime.platform.architecture, Architecture::Aarch64);
    assert_eq!(runtime.boot, Boot::LinuxKernel);
    for bad in [
        r#"{"platform":{"os":"windows","architecture":"x86_64"},"boot":{"kind":"linux_kernel"}}"#,
        r#"{"platform":{"os":"linux","architecture":"riscv64"},"boot":{"kind":"linux_kernel"}}"#,
        r#"{"platform":{"os":"android","architecture":"aarch64"},"boot":{"kind":"linux_kernel"}}"#,
        r#"{"platform":{"os":"linux","architecture":"x86_64"},"boot":{"kind":"uefi"}}"#,
        r#"{"platform":{"os":"linux","architecture":"x86_64"},"boot":{"kind":"linux_kernel"},"x":1}"#,
        "not json",
    ] {
        assert!(parse_runtime(bad).is_err(), "{bad}");
    }
}
