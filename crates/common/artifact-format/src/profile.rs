//! Each guest runtime's launch profile: what the VMM gives a guest of the runtime beside its
//! shape. A runtime no profile is implemented for is refused at its launch.

use crate::error::{Result, invalid};
use crate::roles::{Boot, Os, Runtime};

/// The framebuffer of a desktop guest: 8 MiB, the most a 1920×1080 screen of 32-bit pixels
/// needs, rounded to a power of two.
pub const DESKTOP_FRAMEBUFFER_BYTES: u64 = 8 << 20;

/// The physical address bits a macOS guest sees: the most its firmware tables map.
pub const MACOS_ADDRESS_BITS: u8 = 39;

/// What the VMM gives a guest of one runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LaunchProfile {
    /// The profile's name.
    pub name: &'static str,
    /// Whether the node launches guests of it.
    pub implemented: bool,
    /// Hyper-V enlightenments.
    pub hyperv: bool,
    /// Whether the guest runs only at its runtime's own shape.
    pub fixed_shape: bool,
    /// The physical address bits the guest sees, where the profile names them.
    pub address_bits: Option<u8>,
    /// The desktop's devices: a framebuffer of [`LaunchProfile::framebuffer_bytes`], a tablet
    /// and a keyboard.
    pub desktop: bool,
    /// The framebuffer's size; 0 without a desktop.
    pub framebuffer_bytes: u64,
    /// Whether the host's KVM must scale the guest's TSC.
    pub tsc_scaling: bool,
}

/// A Linux guest booting the node's kernel.
pub const LINUX: LaunchProfile = LaunchProfile {
    name: "linux",
    implemented: true,
    hyperv: false,
    fixed_shape: false,
    address_bits: None,
    desktop: false,
    framebuffer_bytes: 0,
    tsc_scaling: false,
};

/// An Android guest booting the node's kernel.
pub const ANDROID: LaunchProfile = LaunchProfile {
    name: "android",
    ..LINUX
};

/// A Windows guest booting UEFI firmware.
pub const WINDOWS: LaunchProfile = LaunchProfile {
    name: "windows",
    implemented: true,
    hyperv: true,
    fixed_shape: false,
    address_bits: None,
    desktop: true,
    framebuffer_bytes: DESKTOP_FRAMEBUFFER_BYTES,
    tsc_scaling: false,
};

/// A macOS guest booting UEFI firmware at its runtime's one shape.
pub const MACOS: LaunchProfile = LaunchProfile {
    name: "macos",
    implemented: true,
    hyperv: false,
    fixed_shape: true,
    address_bits: Some(MACOS_ADDRESS_BITS),
    desktop: true,
    framebuffer_bytes: DESKTOP_FRAMEBUFFER_BYTES,
    tsc_scaling: true,
};

/// A runtime the node launches no guest of.
pub const UNIMPLEMENTED: LaunchProfile = LaunchProfile {
    name: "unimplemented",
    implemented: false,
    ..LINUX
};

impl Runtime {
    /// The runtime's launch profile: Linux and Android boot the node's kernel, Windows and
    /// macOS boot UEFI firmware, macOS at a shape its runtime names; anything else is
    /// [`UNIMPLEMENTED`].
    pub fn launch(&self) -> LaunchProfile {
        match (self.platform.os, &self.boot) {
            (Os::Linux, Boot::LinuxKernel) => LINUX,
            (Os::Android, Boot::LinuxKernel) => ANDROID,
            (Os::Windows, Boot::Uefi { vm_shape: None, .. }) => WINDOWS,
            (
                Os::Macos,
                Boot::Uefi {
                    vm_shape: Some(_), ..
                },
            ) => MACOS,
            _ => UNIMPLEMENTED,
        }
    }

    /// [`Runtime::launch`], refusing a runtime whose profile is not implemented.
    pub fn check_launch(&self) -> Result<LaunchProfile> {
        let profile = self.launch();
        if !profile.implemented {
            return invalid(
                "a runtime",
                format!(
                    "no launch profile for {} booting {}",
                    self.platform.os.as_str(),
                    match self.boot {
                        Boot::LinuxKernel => "a Linux kernel",
                        Boot::Uefi { .. } => "UEFI firmware",
                    }
                ),
            );
        }
        Ok(profile)
    }
}

#[cfg(test)]
#[path = "profile.test.rs"]
mod tests;
