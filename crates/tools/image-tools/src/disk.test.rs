#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_artifact_format::{Architecture, DiskChainDocument, Os};
use agentrun_identity::{ContentDigest, TenantId};
use agentrun_origin::{FilesystemConfig, OriginConfig};

use super::*;
use crate::publish::{PublishRequest, publish};
use crate::testimage::whole_disk;

fn windows(sector: u32) -> String {
    format!(
        r#"{{"platform":{{"os":"windows","architecture":"x86_64"}},"boot":{{"kind":"uefi",
            "firmware":{{"sha256":"{}","size_bytes":4194304}},"firmware_state":"volatile",
            "disk":{{"logical_sector_bytes":{sector},"physical_sector_bytes":{sector}}}}}}}"#,
        "ab".repeat(32)
    )
}

fn request(dir: &std::path::Path, image: PathBuf, runtime: Runtime) -> DiskEncode {
    DiskEncode {
        image,
        runtime,
        out: dir.join("encoded"),
        owner: Owner {
            tenant: TenantId::parse("t0a1b2c3").unwrap(),
            published: false,
        },
        compression: ObjectCompression::Lz4 { block_kib: 16 },
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whole_disk_is_a_template_whose_registration_names_its_runtime() {
    let dir = tempfile::tempdir().unwrap();
    for sector in [512, 4_096] {
        let image = whole_disk(&dir.path().join("disk.raw"), sector.into());
        let runtime = parse_disk_runtime(&windows(sector)).unwrap();
        let encode = request(dir.path(), image, runtime);
        let report = encode_whole_disk(&encode).unwrap();
        assert_eq!(report.images.len(), 1);
        assert_eq!(report.images[0].virtual_size, 4 << 20);
        let registration = publish(&PublishRequest {
            dir: encode.out.clone(),
            origin: OriginConfig::Filesystem(FilesystemConfig {
                id: "local".to_owned(),
                root: dir.path().join("origin"),
            }),
            manifest: ContentDigest::parse(&report.manifest_digest).unwrap(),
            backend: None,
        })
        .await
        .unwrap();
        assert!(registration.lower_manifests.is_empty());
        let document = DiskChainDocument::decode(registration.chain.as_bytes()).unwrap();
        let document = document.document();
        assert_eq!(document.root, RootRole::WholeDisk { runtime });
        assert_eq!(
            document.filesystem,
            FilesystemProfile::WholeDisk {
                logical_sector_bytes: sector,
                physical_sector_bytes: sector,
            }
        );
    }
}

#[test]
fn a_disk_of_another_sector_size_is_refused_with_nothing_written() {
    let dir = tempfile::tempdir().unwrap();
    let image = whole_disk(&dir.path().join("disk.raw"), 512);
    let runtime = parse_disk_runtime(&windows(4_096)).unwrap();
    let encode = request(dir.path(), image.clone(), runtime);
    let error = format!("{:?}", encode_whole_disk(&encode).unwrap_err());
    assert!(error.contains("sectors have another size"), "{error}");
    assert!(!encode.out.exists());
    let linux = Runtime::linux(Architecture::X86_64);
    let error = encode_whole_disk(&request(dir.path(), image, linux)).unwrap_err();
    assert!(error.to_string().contains("an overlay root"), "{error}");
}

#[test]
fn a_runtime_names_a_guest_that_some_node_boots() {
    let runtime = parse_disk_runtime(&windows(512)).unwrap();
    assert_eq!(runtime.platform.os, Os::Windows);
    // macOS runs at the one shape its firmware tables were fitted for, and Windows at any.
    let shape = r#","vm_shape":{"vcpus":4,"memory_mib":8192}}}"#;
    let shaped = |text: &str| format!("{}{shape}", text.trim_end().strip_suffix("}}").unwrap());
    let macos = windows(512).replace("windows", "macos");
    assert!(parse_disk_runtime(&shaped(&macos)).is_ok());
    let bad = [
        macos.clone(),
        shaped(&windows(512)),
        windows(512).replace("windows", "linux"),
        windows(512).replace("x86_64", "riscv64"),
        windows(513),
        windows(512).replace("volatile", "kept"),
        windows(512).replace("abab", "zz"),
        windows(512).replace("\"kind\":\"uefi\"", "\"kind\":\"linux_kernel\""),
        windows(512).replace("\"size_bytes\"", "\"size\""),
        "not json".to_owned(),
    ];
    for text in bad {
        assert!(parse_disk_runtime(&text).is_err(), "{text}");
    }
}
