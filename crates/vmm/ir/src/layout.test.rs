use super::*;
use crate::spec::{
    DataDisk, GuestArch, GuestBoot, GuestOs, GuestRuntime, ImageFile, Root, RootBacking,
    RootLayout, VmDescription,
};
use crate::test_support::{linux_spec, networked_spec, resizable_spec};
use agentrun_identity::ObjectDigest;

const DIR: &str = "/srv/vms/fc-0000000000000001-1";

fn data_disk(name: &str, read_only: bool) -> DataDisk {
    DataDisk {
        path: HostPath::new(format!("/srv/{name}")).unwrap(),
        size_bytes: 1 << 20,
        read_only,
        scratch: false,
        keeps_versions: false,
        block_size: BlockSize::B4096,
    }
}

#[test]
fn a_kernel_boot_attaches_tools_then_the_template_disk_then_the_lowers_then_data() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.data_disks = vec![data_disk("a", false), data_disk("b", true)];
    let layout = VmDescription::new(spec).unwrap().layout();
    let roles: Vec<_> = layout.drives().iter().map(|d| d.role).collect();
    assert_eq!(
        roles,
        vec![
            DriveRole::Tools,
            DriveRole::TemplateDisk,
            DriveRole::OverlayImage { position: 0 },
            DriveRole::OverlayImage { position: 1 },
            DriveRole::DataDisk { position: 0 },
            DriveRole::DataDisk { position: 1 },
        ]
    );
    let names: Vec<_> = layout.drives().iter().map(DriveSlot::guest_name).collect();
    assert_eq!(names, ["vda", "vdb", "vdc", "vdd", "vde", "vdf"]);
    let tools = layout.drive(DriveRole::Tools).unwrap();
    assert!(tools.read_only && !tools.rate_limited());
    assert_eq!(tools.drive_id(), "d0");
    let upper = layout.drive(DriveRole::TemplateDisk).unwrap();
    assert!(!upper.read_only && upper.rate_limited());
    assert!(layout.drives()[5].read_only);
    assert!(layout.pmem().is_empty());
    // Six drives, the vsock device and the balloon.
    assert_eq!(layout.virtio_devices(), 8);
    assert_eq!(
        layout.lower_args(),
        ["agentrun_lower=/dev/vdc", "agentrun_lower_devices=/dev/vdd"]
    );
}

#[test]
fn pmem_lowers_take_pmem0_on_and_dax() {
    let mut spec = networked_spec(DIR).unwrap();
    let overlay = spec.overlay.as_mut().unwrap();
    overlay.transport = OverlayTransport::Pmem;
    overlay.direct = vec!["/home".into(), "/workspace".into()];
    let layout = VmDescription::new(spec).unwrap().layout();
    assert_eq!(layout.drives().len(), 2);
    assert_eq!(layout.pmem().len(), 2);
    assert_eq!(layout.pmem()[1].guest_path(), "/dev/pmem1");
    assert_eq!(
        layout.lower_args(),
        [
            "agentrun_lower=/dev/pmem0",
            "agentrun_lower_devices=/dev/pmem1",
            "agentrun_lower_dax=1",
            "agentrun_direct=/home:/workspace",
        ]
    );
    // Two drives, two pmem devices, a NIC, vsock and the balloon.
    assert_eq!(layout.virtio_devices(), 7);
}

#[test]
fn a_pmem_root_follows_the_pmem_lowers_and_leaves_no_template_disk() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.overlay.as_mut().unwrap().transport = OverlayTransport::Pmem;
    spec.root = Root::Pmem {
        image: ImageFile {
            path: HostPath::new("/srv/root.img").unwrap(),
            digest: ObjectDigest::from_bytes([5; 32]),
            size_bytes: 1 << 30,
        },
    };
    let layout = VmDescription::new(spec).unwrap().layout();
    assert_eq!(layout.drives().len(), 1);
    assert!(layout.drive(DriveRole::TemplateDisk).is_none());
    let roles: Vec<_> = layout.pmem().iter().map(|p| p.role).collect();
    assert_eq!(
        roles,
        [
            PmemRole::OverlayImage { position: 0 },
            PmemRole::OverlayImage { position: 1 },
            PmemRole::Root
        ]
    );
}

#[test]
fn a_run_opens_a_served_image_through_its_device_and_the_next_run_does_not() {
    for transport in [OverlayTransport::Block, OverlayTransport::Pmem] {
        let mut spec = linux_spec(DIR).unwrap();
        let overlay = spec.overlay.as_mut().unwrap();
        overlay.transport = transport;
        let file = overlay.images[1].path.clone();
        let device = HostPath::new("/run/vm/image-1.device").unwrap();
        overlay.served.insert(1, device.clone());
        let vm = VmDescription::new(spec).unwrap();
        // Its owner's manifest keeps it, by which a node that starts again finds the device.
        let kept = serde_json::to_string(&vm).unwrap();
        assert_eq!(serde_json::from_str::<VmDescription>(&kept).unwrap(), vm);
        let opened = |vm: &VmDescription| {
            let layout = vm.layout();
            match transport {
                OverlayTransport::Block => layout
                    .drive(DriveRole::OverlayImage { position: 1 })
                    .map(|drive| drive.path.clone()),
                OverlayTransport::Pmem => layout
                    .pmem()
                    .iter()
                    .find(|slot| slot.role == PmemRole::OverlayImage { position: 1 })
                    .map(|slot| slot.path.clone()),
            }
        };
        assert_eq!(opened(&vm), Some(device));
        assert_eq!(opened(&vm.for_next_run()), Some(file));
    }
}

#[test]
fn a_firmware_guest_boots_its_whole_disk_then_takes_the_agent_disk() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.runtime = GuestRuntime {
        os: GuestOs::Macos,
        architecture: GuestArch::X86_64,
        boot: GuestBoot::Uefi,
    };
    spec.root = Root::Block {
        layout: RootLayout::WholeDisk,
        backing: RootBacking::LocalChain {
            writer: HostPath::new("/srv/disk.cow").unwrap(),
            size_bytes: 1 << 30,
        },
        block_size: BlockSize::B512,
    };
    spec.overlay = None;
    spec.data_disks = vec![data_disk("a", false)];
    let layout = VmDescription::new(spec.clone()).unwrap().layout();
    let roles: Vec<_> = layout.drives().iter().map(|d| d.role).collect();
    assert_eq!(
        roles,
        [
            DriveRole::TemplateDisk,
            DriveRole::Tools,
            DriveRole::DataDisk { position: 0 }
        ]
    );
    assert_eq!(layout.drives()[0].block_size, BlockSize::B512);
    assert_eq!(layout.drives()[1].block_size, BlockSize::B512);
    assert!(layout.lower_args().is_empty());

    // The agent disk keeps its own sectors beside a root of larger ones.
    let Root::Block { block_size, .. } = &mut spec.root else {
        unreachable!()
    };
    *block_size = BlockSize::B4096;
    let layout = VmDescription::new(spec).unwrap().layout();
    assert_eq!(layout.drives()[0].block_size, BlockSize::B4096);
    assert_eq!(layout.drives()[1].block_size, BlockSize::B512);
}

#[test]
fn a_growing_memory_adds_its_virtio_mem_device() {
    let layout = VmDescription::new(resizable_spec(DIR).unwrap())
        .unwrap()
        .layout();
    assert_eq!(layout.virtio_devices(), 4 + 2 + 1);
}

#[test]
fn disk_names_follow_the_kernel() {
    assert_eq!(disk_name("vd", 0), "vda");
    assert_eq!(disk_name("vd", 25), "vdz");
    assert_eq!(disk_name("vd", 26), "vdaa");
    assert_eq!(disk_name("vd", 27), "vdab");
    assert_eq!(disk_name("vd", 701), "vdzz");
    assert_eq!(disk_name("vd", 702), "vdaaa");
}
