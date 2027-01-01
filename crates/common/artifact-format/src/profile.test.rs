#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::ObjectDigest;

use super::*;
use crate::roles::{Architecture, Firmware, Platform, SectorGeometry, VmShape};

fn runtime(os: Os, uefi: bool, vm_shape: Option<VmShape>) -> Runtime {
    Runtime {
        platform: Platform {
            os,
            architecture: Architecture::X86_64,
        },
        boot: if uefi {
            Boot::Uefi {
                firmware: Firmware {
                    sha256: ObjectDigest::from_bytes([1; 32]),
                    size_bytes: 2 << 20,
                },
                disk: SectorGeometry {
                    logical_sector_bytes: 512,
                    physical_sector_bytes: 512,
                },
                vm_shape,
            }
        } else {
            Boot::LinuxKernel
        },
    }
}

const SHAPE: VmShape = VmShape {
    vcpus: 4,
    memory_mib: 8_192,
};

#[test]
fn each_runtime_launches_with_its_profile() {
    let linux = runtime(Os::Linux, false, None).check_launch().unwrap();
    assert_eq!(*linux, LINUX);
    let android = runtime(Os::Android, false, None).check_launch().unwrap();
    assert_eq!(*android, ANDROID);
    let windows = runtime(Os::Windows, true, None).check_launch().unwrap();
    assert_eq!(*windows, WINDOWS);
    // Its desktop is served over its network: the VMM makes no screen for it.
    assert!(windows.hyperv && !windows.desktop && !windows.fixed_shape);
    let macos = runtime(Os::Macos, true, Some(SHAPE))
        .check_launch()
        .unwrap();
    assert_eq!(*macos, MACOS);
    assert!(macos.fixed_shape && macos.tsc_scaling);
    assert_eq!(macos.address_bits, Some(39));
    assert_eq!(macos.framebuffer_bytes, DESKTOP_FRAMEBUFFER_BYTES);
    assert_eq!(LINUX.framebuffer_bytes, 0);
}

#[test]
fn a_runtime_with_no_profile_is_refused_at_its_launch() {
    for unimplemented in [
        runtime(Os::Linux, true, None),
        runtime(Os::Windows, false, None),
        runtime(Os::Windows, true, Some(SHAPE)),
        runtime(Os::Macos, true, None),
        runtime(Os::Macos, false, None),
    ] {
        assert_eq!(*unimplemented.profile(), UNIMPLEMENTED);
        let error = unimplemented.check_launch().unwrap_err();
        assert!(error.to_string().contains("no launch profile"), "{error}");
    }
}

#[test]
fn only_a_service_is_bound_on_the_management_port() {
    assert!(!LINUX.bootstrap.is_service() && !ANDROID.bootstrap.is_service());
    assert!(WINDOWS.bootstrap.is_service() && MACOS.bootstrap.is_service());
    // Neither of their agents has a step of a capture.
    let reclaims = [LINUX, ANDROID, WINDOWS, MACOS].map(|profile| profile.reclaim);
    assert_eq!(reclaims, [true, true, false, false]);
    // The node's settle commands are a Linux guest's; macOS has the default one too.
    // A clock that jumped ends a macOS guest; what a Windows one does with its own is not known.
    let continues = [LINUX, ANDROID, WINDOWS, MACOS].map(|profile| profile.clock_continues);
    assert_eq!(continues, [true, true, false, true]);
    let settles = [WINDOWS, MACOS].map(|profile| profile.settle_commands);
    assert_eq!(settles, [false, true]);
}

#[test]
fn each_guest_refuses_what_it_cannot_do() {
    use GuestOperation::{
        Archive, DiskSnapshot, Environment, Hooks, Mount, Replica, Resize, Rollback, TemplateStart,
        WarmStart,
    };
    let refused = |profile: &GuestProfile| {
        GuestOperation::ALL
            .into_iter()
            .filter(|operation| !profile.admits(*operation))
            .collect::<Vec<_>>()
    };
    assert!(refused(&LINUX).is_empty());
    let kernel_boot_only = [
        DiskSnapshot,
        WarmStart,
        Resize,
        TemplateStart,
        Mount,
        Replica,
    ];
    let android = [&kernel_boot_only[..], &[Archive, Rollback, Environment]].concat();
    assert_eq!(refused(&ANDROID), android);
    // Windows runs on any node of its class, so it may move and be archived.
    let windows = [&kernel_boot_only[..], &[Rollback, Environment, Hooks]].concat();
    assert_eq!(refused(&WINDOWS), windows);
    assert_eq!(refused(&MACOS), GuestOperation::ALL);

    assert_eq!(
        MACOS.require(Archive).unwrap_err(),
        "the guest runtime does not support archive and handoff"
    );
    LINUX.require(Archive).unwrap();
}

#[test]
fn a_guest_of_one_shape_boots_at_no_other() {
    let macos = runtime(Os::Macos, true, Some(SHAPE));
    macos.admits_shape(4, 8_192).unwrap();
    for (vcpus, memory_mib) in [(2, 8_192), (4, 4_096)] {
        let refusal = macos.admits_shape(vcpus, memory_mib).unwrap_err();
        assert!(
            refusal.contains("only with 4 vCPUs and 8192 MiB"),
            "{refusal}"
        );
    }
    runtime(Os::Windows, true, None).admits_shape(1, 1).unwrap();
    runtime(Os::Linux, false, None).admits_shape(1, 1).unwrap();
}

#[test]
fn a_runtime_is_named_by_all_it_is() {
    // A node and an API server name one runtime alike, whichever build each is.
    let linux = Runtime::linux(Architecture::X86_64);
    assert_eq!(linux, runtime(Os::Linux, false, None));
    let names = [
        linux,
        Runtime::linux(Architecture::Aarch64),
        runtime(Os::Android, false, None),
        runtime(Os::Windows, true, None),
        runtime(Os::Macos, true, Some(SHAPE)),
    ]
    .map(|runtime| runtime.capability());
    assert_eq!(
        names,
        [
            "guest-runtime/92a271159484aee99011d1c1ace1b581fa63e91c36c793953240ff6f7ef8a11c",
            "guest-runtime/3b80baca143494e0857691c48148dc6a146c47916a7045f0e81cddfcf5697fbd",
            "guest-runtime/6a8dcf1d2fd8a93f2d8ca9603b733be37e5b9aeace4f8d1ad209677e4ce452b4",
            "guest-runtime/1d532351eb6c59fedea4ff4f735347de88288fe57fa835ad34559f58b0b3d571",
            "guest-runtime/a428a9a42211d8a302fef3a36065d32bc5354b099e9cbd02c942eccd46970a63",
        ]
    );
    let mut other = runtime(Os::Windows, true, None);
    let Boot::Uefi { disk, .. } = &mut other.boot else {
        unreachable!()
    };
    disk.logical_sector_bytes = 4_096;
    disk.physical_sector_bytes = 4_096;
    assert_ne!(other.capability(), names[3]);
}

/// A guest's saved state holds the services of its very firmware: another one does not restore it.
#[test]
fn a_saved_state_is_marked_with_all_its_runtime_is() {
    assert_eq!(runtime(Os::Linux, false, None).state_mark(), None);
    let windows = runtime(Os::Windows, true, None);
    assert_eq!(
        windows.state_mark().unwrap(),
        "windows-1d532351eb6c59fedea4ff4f735347de"
    );
    let android = runtime(Os::Android, false, None).state_mark().unwrap();
    assert_eq!(android, "android-6a8dcf1d2fd8a93f2d8ca9603b733be3");
    let mut other = windows;
    let Boot::Uefi { disk, .. } = &mut other.boot else {
        unreachable!()
    };
    disk.physical_sector_bytes = 4_096;
    assert_ne!(other.state_mark(), windows.state_mark());
}
