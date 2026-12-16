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
    assert_eq!(
        runtime(Os::Linux, false, None).check_launch().unwrap(),
        LINUX
    );
    assert_eq!(
        runtime(Os::Android, false, None).check_launch().unwrap(),
        ANDROID
    );
    let windows = runtime(Os::Windows, true, None).check_launch().unwrap();
    assert_eq!(windows, WINDOWS);
    assert!(windows.hyperv && windows.desktop && !windows.fixed_shape);
    let macos = runtime(Os::Macos, true, Some(SHAPE))
        .check_launch()
        .unwrap();
    assert_eq!(macos, MACOS);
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
        assert_eq!(unimplemented.launch(), UNIMPLEMENTED);
        let error = unimplemented.check_launch().unwrap_err();
        assert!(error.to_string().contains("no launch profile"), "{error}");
    }
}
