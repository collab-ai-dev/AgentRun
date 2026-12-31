use agentrun_guest_wire::operations::RootfsTransport;
use agentrun_guest_wire::{LowerExpectation, ReadyExpectation, RootExpectation, VolumeExpectation};
use agentrun_identity::ObjectDigest;
use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_ir::{
    Backend, BlockSize, GuestArch, GuestBoot, GuestOs, GuestRuntime, HostPath, ImageFile,
    OverlayTransport, Root, RootBacking, RootLayout, VmDescription,
};

use super::ready_expectation;

const DIR: &str = "/srv/vms/fc-0000000000000001-1";

fn root_of(description: &VmDescription, backend: Backend) -> RootExpectation {
    ready_expectation(description, backend).root.unwrap()
}

#[test]
fn a_kernel_guest_expects_its_overlay_root_on_the_drives_its_layout_gives() {
    // The tools drive is vda, the root vdb, the lower stack vdc and vdd.
    let description = VmDescription::new(linux_spec(DIR).unwrap()).unwrap();
    for backend in [Backend::Firecracker, Backend::CloudHypervisor] {
        let expected = ready_expectation(&description, backend);
        assert_eq!(
            expected,
            ReadyExpectation {
                root: Some(RootExpectation {
                    transport: RootfsTransport::Block,
                    device: Some("vdb".into()),
                    volume: None,
                    writable: Some(true),
                    dax: false,
                    lower: LowerExpectation::Present {
                        device: "vdc".into(),
                        devices: vec!["vdd".into()],
                        dax: false,
                    },
                }),
                generation_device: true,
                restored: None,
            },
            "{backend:?}"
        );
    }
}

#[test]
fn persistent_memory_images_are_expected_mapped_directly() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.overlay.as_mut().unwrap().transport = OverlayTransport::Pmem;
    spec.root = Root::Pmem {
        image: ImageFile {
            path: HostPath::new("/srv/root.img").unwrap(),
            digest: ObjectDigest::from_bytes([5; 32]),
            size_bytes: 1 << 30,
        },
    };
    let description = VmDescription::new(spec).unwrap();
    let root = root_of(&description, Backend::CloudHypervisor);
    // The pmem lowers come first, the root after them; the wire has no word for a pmem root.
    assert_eq!(root.transport, RootfsTransport::Unknown);
    assert_eq!(root.device.as_deref(), Some("pmem2"));
    assert_eq!(
        root.lower,
        LowerExpectation::Present {
            device: "pmem0".into(),
            devices: vec!["pmem1".into()],
            dax: true,
        }
    );
}

#[test]
fn a_sentry_guest_is_not_held_to_the_overlay_it_runs_beneath_its_own_root() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.sentry = true;
    let description = VmDescription::new(spec).unwrap();
    let root = root_of(&description, Backend::Firecracker);
    assert_eq!(root.writable, None);
    assert_eq!(root.lower, LowerExpectation::Unreported);
    assert_eq!(root.device.as_deref(), Some("vdb"));
}

#[test]
fn a_whole_disk_guest_names_its_own_volume_and_macos_has_no_generation_device() {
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
    spec.overlay = None;
    let windows = VmDescription::new(spec.clone()).unwrap();
    let expected = ready_expectation(&windows, Backend::CloudHypervisor);
    assert!(expected.generation_device);
    assert_eq!(
        expected.root.unwrap(),
        RootExpectation {
            transport: RootfsTransport::WholeDisk,
            device: Some("C:".into()),
            volume: Some(VolumeExpectation {
                filesystem: "NTFS",
                source_prefix: r"\\?\Volume{",
            }),
            writable: Some(true),
            dax: false,
            lower: LowerExpectation::Absent,
        }
    );
    spec.runtime.os = GuestOs::Macos;
    let macos = VmDescription::new(spec).unwrap();
    let expected = ready_expectation(&macos, Backend::CloudHypervisor);
    assert!(!expected.generation_device);
    let root = expected.root.unwrap();
    assert_eq!(root.device.as_deref(), Some("/System/Volumes/Data"));
    let volume = root.volume.unwrap();
    assert_eq!(
        (volume.filesystem, volume.source_prefix),
        ("apfs", "/dev/disk")
    );
}

#[test]
fn the_simulated_backend_boots_no_guest_kernel_and_is_held_to_nothing() {
    let description = VmDescription::new(linux_spec(DIR).unwrap()).unwrap();
    assert_eq!(
        ready_expectation(&description, Backend::Simulated),
        ReadyExpectation::default()
    );
}

#[tokio::test]
async fn a_cancel_and_an_exit_each_end_the_wait_of_a_call_at_once() {
    use std::time::Duration;

    use agentrun_vmm_driver::{ExitSignal, ExitStatus};

    use super::CancelFlag;
    let soon = |flag: CancelFlag| async move {
        tokio::time::timeout(Duration::from_secs(5), flag.ended())
            .await
            .is_ok()
    };
    let (vmm, watch) = ExitSignal::new();
    let attempt = CancelFlag::new();
    let call = attempt.or_exit(watch);
    let waiting = tokio::spawn(soon(call.clone()));
    tokio::task::yield_now().await;
    assert!(!waiting.is_finished());
    // The VMM's exit ends the call and not the attempt.
    vmm.fire(ExitStatus::Exited(0));
    assert!(waiting.await.unwrap());
    assert!(!attempt.is_cancelled());
    let waiting = tokio::spawn(soon(attempt.clone()));
    tokio::task::yield_now().await;
    attempt.cancel();
    assert!(waiting.await.unwrap());
    // One that is set already waits for nothing.
    assert!(soon(attempt).await);
}
