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

/// A macOS guest's runtime, over a disk of 512-byte sectors.
fn uefi() -> Runtime {
    Runtime {
        platform: Platform {
            os: Os::Macos,
            architecture: Architecture::X86_64,
        },
        boot: Boot::Uefi {
            firmware: Firmware {
                sha256: ObjectDigest::of_bytes(b"fw"),
                size_bytes: 4 << 20,
            },
            disk: SectorGeometry {
                logical_sector_bytes: 512,
                physical_sector_bytes: 512,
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
                architecture: Architecture::X86_64,
            },
            boot: Boot::LinuxKernel,
        }),
    });
    round_trip_role(&RootRole::OverlayMetadata {
        layers: vec![digest(b"a"), digest(b"b")],
    });
}

/// [`uefi`] with its boot changed.
fn changed(os: Os, change: impl FnOnce(&mut SectorGeometry, &mut Option<VmShape>)) -> Runtime {
    let mut runtime = uefi();
    runtime.platform.os = os;
    if let Boot::Uefi { disk, vm_shape, .. } = &mut runtime.boot {
        change(disk, vm_shape);
    }
    runtime
}

#[test]
fn only_linux_runs_on_aarch64() {
    let on = |os: Os, boot: Boot| {
        let platform = Platform {
            os,
            architecture: Architecture::Aarch64,
        };
        Runtime { platform, boot }.validate()
    };
    on(Os::Linux, Boot::LinuxKernel).unwrap();
    for (os, boot) in [
        (Os::Android, Boot::LinuxKernel),
        (Os::Macos, uefi().boot),
        (Os::Windows, uefi().boot),
    ] {
        let error = on(os, boot).unwrap_err().to_string();
        assert!(error.contains(" on aarch64, for which"), "{error}");
    }
}

#[test]
fn a_firmware_guest_s_runtime_names_its_sectors_and_macos_alone_a_shape() {
    uefi().validate().unwrap();
    changed(Os::Windows, |_, shape| *shape = None)
        .validate()
        .unwrap();
    let both = |logical, physical| {
        changed(Os::Macos, |disk, _| {
            *disk = SectorGeometry {
                logical_sector_bytes: logical,
                physical_sector_bytes: physical,
            };
        })
        .validate()
    };
    both(4_096, 4_096).unwrap();
    for (logical, physical) in [
        (512, 4_096),
        (4_096, 512),
        (1_024, 1_024),
        (8_192, 8_192),
        (0, 0),
    ] {
        let error = both(logical, physical).unwrap_err().to_string();
        assert!(error.contains("not both 512 or both 4,096"), "{error}");
    }
    let shapeless = changed(Os::Macos, |_, shape| *shape = None);
    let error = shapeless.validate().unwrap_err().to_string();
    assert!(error.contains("no VM shape"), "{error}");
    let shaped = changed(Os::Windows, |_, _| {});
    let error = shaped.validate().unwrap_err().to_string();
    assert!(error.contains("macOS alone names"), "{error}");
    let empty = changed(Os::Macos, |_, shape| {
        *shape = Some(VmShape {
            vcpus: 0,
            memory_mib: 4_096,
        });
    });
    assert!(empty.validate().is_err());
}

#[test]
fn a_whole_disk_has_the_sectors_its_runtime_presents() {
    let role = |runtime| RootRole::WholeDisk { runtime };
    let image = |bytes| FilesystemProfile::WholeDisk {
        logical_sector_bytes: bytes,
        physical_sector_bytes: bytes,
    };
    role(uefi()).check_filesystem(&image(512)).unwrap();
    let error = role(uefi())
        .check_filesystem(&image(4_096))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("4096 logical") && error.contains("presents 512"),
        "{error}"
    );
    let large = changed(Os::Macos, |disk, _| {
        *disk = SectorGeometry {
            logical_sector_bytes: 4_096,
            physical_sector_bytes: 4_096,
        };
    });
    role(large).check_filesystem(&image(4_096)).unwrap();
    assert!(role(large).check_filesystem(&image(512)).is_err());
    // The node's own kernel boots no whole disk.
    let kernel = Runtime::linux(Architecture::X86_64);
    assert!(role(kernel).check_filesystem(&image(512)).is_err());
}

#[test]
fn a_whole_disk_has_sectors_that_a_disk_can_have() {
    let sectors = |logical_sector_bytes, physical_sector_bytes| {
        FilesystemProfile::WholeDisk {
            logical_sector_bytes,
            physical_sector_bytes,
        }
        .validate()
    };
    for (logical, physical) in [(512, 512), (512, 4_096), (4_096, 4_096), (65_536, 65_536)] {
        sectors(logical, physical).unwrap();
    }
    for (logical, physical) in [
        (0, 0),
        (256, 512),
        (1_000, 4_096),
        (4_096, 512),
        (512, 131_072),
    ] {
        assert!(sectors(logical, physical).is_err(), "{logical}/{physical}");
    }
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

#[test]
fn an_erofs_image_is_one_a_guest_maps_as_it_is_stored() {
    let of = |block_size, incompat_features| {
        FilesystemProfile::Erofs {
            block_size,
            inline_data: false,
            incompat_features,
            extra_devices: 0,
        }
        .validate()
    };
    // Its writers note the padding whether they compress or not.
    for features in [0, 0x1, 0x4, 0xc, 0xd] {
        of(4096, features).unwrap();
    }
    for features in [0x2, 0x10, 0x20, 0x40, 0x80, 0xf] {
        assert!(of(4096, features).is_err(), "{features:#x}");
    }
    for block in [512, 1024, 16_384, 65_536] {
        assert!(of(block, 0).is_err(), "{block}");
    }
    // A guest makes what it wants on its own disk.
    for block_size in [1024, 4096, 65_536] {
        FilesystemProfile::Ext4 {
            block_size,
            incompat_features: 0,
            ro_compat_features: 0,
        }
        .validate()
        .unwrap();
    }
}

#[test]
fn an_overlay_boots_a_kernel_and_its_metadata_is_an_image_of_its_own() {
    let upper = |metadata: &[u8], runtime| {
        RootRole::OverlayUpper {
            layers: vec![digest(b"a"), digest(b"b")],
            metadata: Some(digest(metadata)),
            direct: Vec::new(),
            runtime,
        }
        .validate()
    };
    upper(b"m", None).unwrap();
    let error = upper(b"b", None).unwrap_err().to_string();
    assert!(error.contains("one of its layers"), "{error}");
    let error = upper(b"m", Some(uefi())).unwrap_err().to_string();
    assert!(error.contains("boots firmware"), "{error}");

    let mut empty = uefi();
    if let Boot::Uefi { firmware, .. } = &mut empty.boot {
        firmware.size_bytes = 0;
    }
    let error = empty.validate().unwrap_err().to_string();
    assert!(error.contains("an empty firmware"), "{error}");
}
