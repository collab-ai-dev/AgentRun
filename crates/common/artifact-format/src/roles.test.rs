use agentrun_identity::{ContentDigest, ObjectDigest};

use super::{
    Architecture, Boot, FilesystemProfile, Firmware, Os, Platform, RootRole, Runtime,
    SectorGeometry, VmShape, check_direct,
};
use crate::json::{Reader, Writer};

fn digest(seed: &[u8]) -> ContentDigest {
    ContentDigest::of_bytes(seed)
}

fn round_trip_role(role: &RootRole) {
    let mut w = Writer::new();
    role.write(&mut w);
    let bytes = w.into_bytes();
    let mut r = Reader::new(&bytes).unwrap();
    assert_eq!(&RootRole::read(&mut r).unwrap(), role);
    r.finish().unwrap();
}

fn uefi() -> Runtime {
    Runtime {
        platform: Platform {
            os: Os::Windows,
            architecture: Architecture::X86_64,
        },
        boot: Boot::Uefi {
            firmware: Firmware {
                sha256: ObjectDigest::of_bytes(b"fw"),
                size_bytes: 4 << 20,
            },
            disk: SectorGeometry {
                logical_sector_bytes: 512,
                physical_sector_bytes: 4096,
            },
            vm_shape: Some(VmShape {
                vcpus: 2,
                memory_mib: 4096,
            }),
        },
    }
}

#[test]
fn every_role_round_trips() {
    round_trip_role(&RootRole::Disk);
    round_trip_role(&RootRole::OverlayLower);
    round_trip_role(&RootRole::WholeDisk { runtime: uefi() });
    round_trip_role(&RootRole::OverlayUpper {
        layers: vec![digest(b"a"), digest(b"b")],
        metadata: Some(digest(b"m")),
        direct: vec!["/home".into(), "/var/lib/data".into()],
        runtime: Some(Runtime {
            platform: Platform {
                os: Os::Android,
                architecture: Architecture::Aarch64,
            },
            boot: Boot::LinuxKernel,
        }),
    });
    round_trip_role(&RootRole::OverlayMetadata {
        layers: vec![digest(b"a"), digest(b"b")],
    });
}

#[test]
fn an_overlay_upper_names_metadata_exactly_over_two_layers() {
    let one_with_metadata = RootRole::OverlayUpper {
        layers: vec![digest(b"a")],
        metadata: Some(digest(b"m")),
        direct: Vec::new(),
        runtime: None,
    };
    assert!(one_with_metadata.validate().is_err());
    let two_without = RootRole::OverlayUpper {
        layers: vec![digest(b"a"), digest(b"b")],
        metadata: None,
        direct: Vec::new(),
        runtime: None,
    };
    assert!(two_without.validate().is_err());
    let repeated = RootRole::OverlayMetadata {
        layers: vec![digest(b"a"), digest(b"a")],
    };
    assert!(repeated.validate().is_err());
}

#[test]
fn direct_subtrees_are_ascending_disjoint_and_not_reserved() {
    check_direct(&["/a".into(), "/a-b".into(), "/b/c".into()]).unwrap();
    for bad in [
        vec!["/b".to_owned(), "/a".to_owned()],
        vec!["/a".to_owned(), "/a/b".to_owned()],
        vec!["/tmp/x".to_owned()],
        vec!["/proc".to_owned()],
        vec!["relative".to_owned()],
        vec!["/a/../b".to_owned()],
        vec!["/a/".to_owned()],
        vec!["/a b".to_owned()],
    ] {
        assert!(check_direct(&bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_role_needs_its_filesystem() {
    let ext4 = FilesystemProfile::Ext4 {
        block_size: 4096,
        incompat_features: 0,
        ro_compat_features: 0,
    };
    let lower = FilesystemProfile::Erofs {
        block_size: 4096,
        inline_data: false,
        incompat_features: 0,
        extra_devices: 0,
    };
    RootRole::Disk.check_filesystem(&ext4).unwrap();
    RootRole::OverlayLower.check_filesystem(&lower).unwrap();
    assert!(RootRole::OverlayLower.check_filesystem(&ext4).is_err());
    assert!(RootRole::Disk.check_filesystem(&lower).is_err());
    let inline = FilesystemProfile::Erofs {
        block_size: 4096,
        inline_data: true,
        incompat_features: 0,
        extra_devices: 0,
    };
    assert!(RootRole::OverlayLower.check_filesystem(&inline).is_err());
    let metadata = RootRole::OverlayMetadata {
        layers: vec![digest(b"a"), digest(b"b")],
    };
    let two_devices = FilesystemProfile::Erofs {
        block_size: 4096,
        inline_data: false,
        incompat_features: 0,
        extra_devices: 2,
    };
    metadata.check_filesystem(&two_devices).unwrap();
}
