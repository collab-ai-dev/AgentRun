use agentrun_domain::BootShape;
use agentrun_error::Disposition;
use agentrun_vmm_ir::test_support::{linux_spec, resizable_spec};
use agentrun_vmm_ir::{
    DataDisk, FsAttachment, GuestArch, GuestBoot, GuestOs, GuestRuntime, HostPath, IoEngine,
    VmDescription, VmSpec,
};

use super::*;

const DIR: &str = "/srv/vms/x";

fn d(spec: VmSpec) -> VmDescription {
    VmDescription::new(spec).unwrap()
}

fn whole_disk(os: GuestOs, block_size: BlockSize) -> VmDescription {
    let mut spec = linux_spec(DIR).unwrap();
    spec.runtime = GuestRuntime {
        os,
        architecture: GuestArch::X86_64,
        boot: GuestBoot::Uefi,
    };
    spec.root = Root::Block {
        layout: RootLayout::WholeDisk,
        backing: RootBacking::LocalChain {
            writer: HostPath::new("/srv/disk.cow").unwrap(),
            size_bytes: 1 << 30,
        },
        block_size,
    };
    spec.overlay = None;
    d(spec)
}

#[test]
fn a_linux_overlay_guest_runs_on_every_backend() {
    let description = d(linux_spec(DIR).unwrap());
    for matrix in [
        CapabilityMatrix::firecracker(IoEngine::Async),
        CapabilityMatrix::cloud_hypervisor(),
        CapabilityMatrix::simulated(),
    ] {
        check_description(&description, &matrix, &HostProofs::default()).unwrap();
    }
}

#[test]
fn a_whole_disk_needs_its_backend_and_its_block_size() {
    let fc = CapabilityMatrix::firecracker(IoEngine::Sync);
    let ch = CapabilityMatrix::cloud_hypervisor();
    let sim = CapabilityMatrix::simulated();
    let windows = whole_disk(GuestOs::Windows, BlockSize::B512);
    let error = check_description(&windows, &fc, &HostProofs::ALL).unwrap_err();
    assert!(error.to_string().contains("windows"), "{error}");
    assert_eq!(error.disposition(), Disposition::NotApplied);
    for matrix in [&ch, &sim] {
        for disk in [BlockSize::B512, BlockSize::B4096] {
            check_description(
                &whole_disk(GuestOs::Windows, disk),
                matrix,
                &HostProofs::ALL,
            )
            .unwrap();
        }
    }
    // The agent disk of such a guest has 512-byte sectors, whatever its root has.
    let fixed = CapabilityMatrix {
        guest_block_sizes: GuestBlockSizes::Always4096,
        ..sim
    };
    for disk in [BlockSize::B512, BlockSize::B4096] {
        let error = check_description(&whole_disk(GuestOs::Macos, disk), &fixed, &HostProofs::ALL)
            .unwrap_err();
        assert!(error.to_string().contains("4096-byte"), "{error}");
    }
}

#[test]
fn a_resize_needs_its_proof_and_a_shrink_its_own() {
    let fc = CapabilityMatrix::firecracker(IoEngine::Sync);
    let resizable = d(resizable_spec(DIR).unwrap());
    let error = check_description(&resizable, &fc, &HostProofs::default()).unwrap_err();
    assert!(error.to_string().contains("vCPU resize"), "{error}");
    let vcpus_only = HostProofs {
        vcpu_cgroup: true,
        ..HostProofs::default()
    };
    assert!(
        check_description(&resizable, &fc, &vcpus_only)
            .unwrap_err()
            .to_string()
            .contains("memory grow")
    );
    check_description(&resizable, &fc, &HostProofs::ALL).unwrap();
    check_description(
        &resizable,
        &CapabilityMatrix::simulated(),
        &HostProofs::default(),
    )
    .unwrap();

    let mut spec = linux_spec(DIR).unwrap();
    spec.boot = BootShape::new(2, 2048, false, Some(4096), false).unwrap();
    let grows = d(spec);
    let proofs = HostProofs {
        memory_grow: true,
        ..HostProofs::default()
    };
    check_description(&grows, &fc, &proofs).unwrap();
    // A movable memory also needs the shrink's proof.
    let movable = d(resizable_spec(DIR).unwrap());
    let no_shrink = HostProofs {
        memory_shrink: false,
        ..HostProofs::ALL
    };
    assert!(
        check_description(&movable, &fc, &no_shrink)
            .unwrap_err()
            .to_string()
            .contains("memory shrink")
    );
}

#[test]
fn pmem_filesystems_and_device_bases_follow_the_matrix() {
    let sim = CapabilityMatrix::simulated();
    let fc = CapabilityMatrix::firecracker(IoEngine::Sync);
    let ch = CapabilityMatrix::cloud_hypervisor();
    let mut spec = linux_spec(DIR).unwrap();
    spec.overlay.as_mut().unwrap().transport = OverlayTransport::Pmem;
    let pmem = d(spec);
    assert!(check_description(&pmem, &sim, &HostProofs::ALL).is_err());
    check_description(&pmem, &fc, &HostProofs::ALL).unwrap();

    let mut spec = linux_spec(DIR).unwrap();
    spec.filesystems = vec![FsAttachment {
        tag: "work".into(),
        socket: HostPath::new("/run/fs.sock").unwrap(),
        num_queues: 1,
        queue_size: 512,
    }];
    let fs = d(spec);
    assert!(check_description(&fs, &fc, &HostProofs::ALL).is_err());
    check_description(&fs, &ch, &HostProofs::ALL).unwrap();

    let mut spec = linux_spec(DIR).unwrap();
    spec.root = Root::Block {
        layout: RootLayout::OverlayUpper,
        backing: RootBacking::DeviceUnderWriter {
            device: HostPath::new("/srv/vms/x/root.dev").unwrap(),
            writer: HostPath::new("/srv/vms/x/root.cow").unwrap(),
            size_bytes: 1 << 30,
        },
        block_size: BlockSize::B4096,
    };
    let device_base = d(spec);
    let mut no_writer = sim.clone();
    no_writer.local_writer_over_device_base = false;
    check_description(&device_base, &sim, &HostProofs::ALL).unwrap();
    assert!(check_description(&device_base, &no_writer, &HostProofs::ALL).is_err());
}

#[test]
fn firecracker_attaches_at_most_31_virtio_devices() {
    let fc = CapabilityMatrix::firecracker(IoEngine::Sync);
    let mut spec = linux_spec(DIR).unwrap();
    // Tools, root, two lowers, vsock and balloon: 6; 25 data disks reach 31.
    spec.data_disks = (0..25)
        .map(|i| DataDisk {
            path: HostPath::new(format!("/srv/d{i}")).unwrap(),
            size_bytes: 1 << 20,
            read_only: false,
            scratch: false,
            keeps_versions: false,
            block_size: BlockSize::B4096,
        })
        .collect();
    check_description(&d(spec.clone()), &fc, &HostProofs::ALL).unwrap();
    spec.data_disks.push(DataDisk {
        path: HostPath::new("/srv/d25").unwrap(),
        size_bytes: 1 << 20,
        read_only: false,
        scratch: false,
        keeps_versions: false,
        block_size: BlockSize::B4096,
    });
    let error = check_description(&d(spec), &fc, &HostProofs::ALL).unwrap_err();
    assert!(error.to_string().contains("32 virtio devices"), "{error}");
}

#[test]
fn a_restore_takes_only_what_its_backend_maps() {
    let path = std::path::Path::new("/srv/memory");
    let image = MemorySource::LocalImage { path, lineage: &[] };
    let layers = MemorySource::Layers {
        base: path,
        layers: &[],
        runs: None,
    };
    let fc = CapabilityMatrix::firecracker(IoEngine::Sync);
    let sim = CapabilityMatrix::simulated();
    let ch = CapabilityMatrix::cloud_hypervisor();
    check_restore(&image, RestoreMode::Mmap, &fc, &HostProofs::default()).unwrap();
    check_restore(&layers, RestoreMode::Mmap, &fc, &HostProofs::default()).unwrap();
    assert!(check_restore(&image, RestoreMode::Copy, &fc, &HostProofs::default()).is_err());
    check_restore(&image, RestoreMode::OnDemand, &ch, &HostProofs::default()).unwrap();
    check_restore(&image, RestoreMode::Mmap, &sim, &HostProofs::default()).unwrap();
    // The simulated backend restores layered captures as Firecracker does.
    check_restore(&layers, RestoreMode::Mmap, &sim, &HostProofs::default()).unwrap();
    let no_private_map = CapabilityMatrix {
        restore_private_map: false,
        ..CapabilityMatrix::simulated()
    };
    assert!(
        check_restore(
            &layers,
            RestoreMode::Mmap,
            &no_private_map,
            &HostProofs::default()
        )
        .is_err()
    );
}

/// A backend that loads over a pager does so where the host was proved to have one, and the others
/// nowhere.
#[test]
fn a_restore_over_a_pager_needs_its_backend_and_the_host_s_proof() {
    #[derive(Debug)]
    struct Nobody;
    impl crate::GuestPager for Nobody {
        fn arrive(
            &self,
            _vmm: crate::PagedVmm,
            _deadline: std::time::Instant,
        ) -> Result<std::path::PathBuf, agentrun_error::BoxError> {
            Ok(std::path::PathBuf::new())
        }

        fn armed(&self, _deadline: std::time::Instant) -> Result<(), agentrun_error::BoxError> {
            Ok(())
        }
    }
    let paged = MemorySource::Pager {
        pager: &Nobody,
        base: std::path::Path::new("/srv/memory"),
    };
    let proved = HostProofs {
        pager: true,
        ..HostProofs::default()
    };
    let fc = CapabilityMatrix::firecracker(IoEngine::Sync);
    check_restore(&paged, RestoreMode::Mmap, &fc, &proved).unwrap();
    assert!(check_restore(&paged, RestoreMode::Mmap, &fc, &HostProofs::default()).is_err());
    let ch = CapabilityMatrix::cloud_hypervisor();
    assert!(check_restore(&paged, RestoreMode::OnDemand, &ch, &proved).is_err());
}
