use agentrun_domain::BootShape;

use super::*;
use crate::test_support::{linux_spec, networked_spec, resizable_spec};

const DIR: &str = "/srv/agentrun/vms/fc-0000000000000001-1";

fn refuses(spec: VmSpec, needle: &str) {
    let error = VmDescription::new(spec).unwrap_err();
    assert!(error.to_string().contains(needle), "{error}");
}

#[test]
fn a_linux_overlay_guest_is_valid_and_round_trips() {
    let description = VmDescription::new(networked_spec(DIR).unwrap()).unwrap();
    let json = serde_json::to_string(&description).unwrap();
    let back: VmDescription = serde_json::from_str(&json).unwrap();
    assert_eq!(back, description);
    assert!(back.networked());
    assert_eq!(back.memory_bytes(), 2048 << 20);
}

#[test]
fn an_unknown_field_is_refused() {
    let description = VmDescription::new(linux_spec(DIR).unwrap()).unwrap();
    let mut value = serde_json::to_value(&description).unwrap();
    value["surprise"] = serde_json::json!(1);
    assert!(serde_json::from_value::<VmDescription>(value).is_err());
}

#[test]
fn deserializing_checks_the_fields_together() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.overlay = None;
    let value = serde_json::to_value(&spec).unwrap();
    let error = serde_json::from_value::<VmDescription>(value).unwrap_err();
    assert!(error.to_string().contains("overlay"), "{error}");
}

#[test]
fn the_size_must_fit_the_boot_shape() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.size = Size::new(3, 2048).unwrap();
    refuses(spec, "size");
    let resizable = VmDescription::new(resizable_spec(DIR).unwrap()).unwrap();
    let grown = resizable
        .with_size(Size::new(4, 2048 + 256).unwrap())
        .unwrap();
    assert_eq!(grown.spec().size, Size::new(4, 2304).unwrap());
    assert!(resizable.with_size(Size::new(5, 2048).unwrap()).is_err());
    assert!(
        resizable
            .with_size(Size::new(2, 2048 + 100).unwrap())
            .is_err()
    );
}

#[test]
fn a_runtime_boots_its_own_way() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.runtime.boot = GuestBoot::Uefi;
    refuses(spec, "boots the other way");
    let mut spec = linux_spec(DIR).unwrap();
    spec.runtime.os = GuestOs::Windows;
    refuses(spec, "boots the other way");
}

#[test]
fn a_windows_guest_boots_a_whole_disk_with_no_overlay() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.runtime = GuestRuntime {
        os: GuestOs::Windows,
        architecture: GuestArch::X86_64,
        boot: GuestBoot::Uefi,
    };
    spec.root = Root::Block {
        layout: RootLayout::WholeDisk,
        backing: RootBacking::LocalChain {
            writer: HostPath::new(format!("{DIR}/disk.cow")).unwrap(),
            size_bytes: 64 << 30,
        },
        block_size: BlockSize::B512,
    };
    refuses(spec.clone(), "a whole disk has no overlay");
    spec.overlay = None;
    VmDescription::new(spec.clone()).unwrap();
    spec.sentry = true;
    refuses(spec, "sentry");
}

#[test]
fn an_overlay_root_is_a_writable_4096_byte_upper() {
    let mut spec = linux_spec(DIR).unwrap();
    if let Root::Block { block_size, .. } = &mut spec.root {
        *block_size = BlockSize::B512;
    }
    refuses(spec, "4096-byte blocks");
    let mut spec = linux_spec(DIR).unwrap();
    spec.root = Root::Block {
        layout: RootLayout::OverlayUpper,
        backing: RootBacking::Image {
            image: ImageFile {
                path: HostPath::new("/srv/base.img").unwrap(),
                digest: ObjectDigest::from_bytes([9; 32]),
                size_bytes: 1 << 30,
            },
        },
        block_size: BlockSize::B4096,
    };
    refuses(spec, "writable");
}

#[test]
fn sizes_are_whole_blocks_and_the_tools_drive_whole_2_mib() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.tools.image.size_bytes = (64 << 20) + 4096;
    refuses(spec, "2097152-byte");
    let mut spec = linux_spec(DIR).unwrap();
    spec.overlay.as_mut().unwrap().images[0].size_bytes = 100;
    refuses(spec, "4096-byte");
    let mut spec = linux_spec(DIR).unwrap();
    spec.data_disks.push(DataDisk {
        path: HostPath::new("/srv/data.img").unwrap(),
        size_bytes: 0,
        read_only: false,
        scratch: true,
        keeps_versions: false,
        block_size: BlockSize::B4096,
    });
    refuses(spec, "empty");
}

#[test]
fn an_overlay_stack_holds_one_to_five_images_and_valid_direct_subtrees() {
    let mut spec = linux_spec(DIR).unwrap();
    let image = spec.overlay.as_ref().unwrap().images[0].clone();
    let overlay = spec.overlay.as_mut().unwrap();
    overlay.images = (0..6)
        .map(|i| ImageFile {
            path: HostPath::new(format!("/srv/l{i}")).unwrap(),
            ..image.clone()
        })
        .collect();
    refuses(spec.clone(), "1 to 5 images");
    spec.overlay.as_mut().unwrap().images.truncate(5);
    VmDescription::new(spec.clone()).unwrap();
    spec.overlay.as_mut().unwrap().images.clear();
    refuses(spec, "1 to 5 images");

    let mut spec = linux_spec(DIR).unwrap();
    spec.overlay.as_mut().unwrap().direct = vec!["/workspace".into(), "/home".into()];
    refuses(spec.clone(), "direct subtrees");
    let overlay = spec.overlay.as_mut().unwrap();
    let device = crate::HostPath::new("/run/vm/image-5.device").unwrap();
    overlay.served.insert(overlay.images.len(), device);
    refuses(spec.clone(), "which the stack does not have");
    let overlay = spec.overlay.as_mut().unwrap();
    overlay.served.clear();
    overlay.direct = vec!["/home".into(), "/workspace".into()];
    VmDescription::new(spec).unwrap();
}

#[test]
fn a_drive_is_never_attached_twice() {
    let mut spec = linux_spec(DIR).unwrap();
    let lower = spec.overlay.as_ref().unwrap().images[0].path.clone();
    spec.data_disks.push(DataDisk {
        path: lower,
        size_bytes: 1 << 20,
        read_only: true,
        scratch: false,
        keeps_versions: false,
        block_size: BlockSize::B4096,
    });
    refuses(spec, "attached twice");
}

#[test]
fn two_scratch_disks_of_one_shape_name_one_base_before_their_writers() {
    let mut spec = linux_spec(DIR).unwrap();
    let scratch = |path: &HostPath| DataDisk {
        path: path.clone(),
        size_bytes: 1 << 20,
        read_only: false,
        scratch: true,
        keeps_versions: false,
        block_size: BlockSize::B4096,
    };
    let base = HostPath::new("/srv/scratch-bases/ext4-1g.img").unwrap();
    spec.data_disks.push(scratch(&base));
    spec.data_disks.push(scratch(&base));
    VmDescription::new(spec.clone()).unwrap();
    // A scratch disk on what another kind of drive names is still refused.
    let lower = spec.overlay.as_ref().unwrap().images[0].path.clone();
    spec.data_disks.push(scratch(&lower));
    refuses(spec, "attached twice");
}

#[test]
fn a_vm_has_at_most_one_nic_of_1_to_31_queue_pairs() {
    let mut spec = networked_spec(DIR).unwrap();
    spec.nics.push(spec.nics[0].clone());
    refuses(spec, "at most one NIC");
    let mut spec = networked_spec(DIR).unwrap();
    spec.nics[0].queue_pairs = 0;
    refuses(spec.clone(), "queue pairs");
    spec.nics[0].queue_pairs = 32;
    refuses(spec.clone(), "queue pairs");
    spec.nics[0].queue_pairs = 31;
    VmDescription::new(spec).unwrap();
}

#[test]
fn filesystem_devices_need_a_linux_guest_unique_tags_and_sane_queues() {
    let fs = FsAttachment {
        tag: "workspace".into(),
        socket: HostPath::new("/run/agentrun/fs.sock").unwrap(),
        num_queues: 1,
        queue_size: 1024,
    };
    let mut spec = linux_spec(DIR).unwrap();
    spec.filesystems = vec![fs.clone()];
    VmDescription::new(spec.clone()).unwrap();
    spec.filesystems.push(fs.clone());
    refuses(spec.clone(), "used twice");
    spec.filesystems = vec![FsAttachment {
        tag: "a b".into(),
        ..fs.clone()
    }];
    refuses(spec.clone(), "visible ASCII");
    spec.filesystems = vec![FsAttachment {
        tag: "x".repeat(37),
        ..fs.clone()
    }];
    refuses(spec.clone(), "visible ASCII");
    spec.filesystems = vec![FsAttachment {
        queue_size: 1000,
        ..fs.clone()
    }];
    refuses(spec.clone(), "power of two");
    spec.filesystems = vec![FsAttachment {
        num_queues: 0,
        ..fs.clone()
    }];
    refuses(spec, "one queue");
    let mut android = linux_spec(DIR).unwrap();
    android.runtime.os = GuestOs::Android;
    android.filesystems = vec![fs];
    refuses(android.clone(), "only a Linux guest");
    android.filesystems = Vec::new();
    android.runtime.architecture = GuestArch::Aarch64;
    refuses(android.clone(), "no android guest boots on aarch64");
    android.runtime.os = GuestOs::Linux;
    VmDescription::new(android).unwrap();
}

#[test]
fn a_mac_address_is_unicast_lower_case_text() {
    let mac = MacAddress::parse("02:00:5e:10:00:ff").unwrap();
    assert_eq!(mac.to_string(), "02:00:5e:10:00:ff");
    assert_eq!(mac.octets(), [2, 0, 0x5e, 0x10, 0, 0xff]);
    for bad in [
        "01:00:5e:10:00:ff",
        "00:00:00:00:00:00",
        "02:00:5E:10:00:FF",
        "02:00:5e:10:00",
        "02-00-5e-10-00-ff",
        "2:00:5e:10:00:ff",
    ] {
        assert!(MacAddress::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_block_size_is_512_or_4096() {
    assert_eq!(serde_json::to_string(&BlockSize::B512).unwrap(), "512");
    assert_eq!(
        serde_json::from_str::<BlockSize>("4096").unwrap(),
        BlockSize::B4096
    );
    assert!(serde_json::from_str::<BlockSize>("1024").is_err());
}

#[test]
fn a_pmem_root_needs_a_kernel_boot() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.root = Root::Pmem {
        image: ImageFile {
            path: HostPath::new("/srv/root.img").unwrap(),
            digest: ObjectDigest::from_bytes([4; 32]),
            size_bytes: 1 << 30,
        },
    };
    let description = VmDescription::new(spec).unwrap();
    assert_eq!(description.spec().root.layout(), RootLayout::OverlayUpper);
}

#[test]
fn movable_memory_follows_the_boot_shape() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.boot = BootShape::new(2, 2048, false, Some(2048 + 128), false).unwrap();
    let description = VmDescription::new(spec).unwrap();
    assert!(
        description
            .with_size(Size::new(2, 2048 + 128).unwrap())
            .is_ok()
    );
}
