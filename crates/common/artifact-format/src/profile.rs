//! Each guest runtime's profile: what the VMM gives a guest of it beside its shape, how the node
//! binds its agent, what that agent does and what a sandbox of it cannot be asked. It is the one
//! mapping from a guest system to behavior: a caller asks the profile and names no system. A
//! runtime no profile is implemented for is refused at its launch.

use crate::error::{Result, invalid};
use crate::roles::{Boot, Os, Runtime};

/// The framebuffer of a desktop guest: 8 MiB, the most a 1920×1080 screen of 32-bit pixels
/// needs, rounded to a power of two.
pub const DESKTOP_FRAMEBUFFER_BYTES: u64 = 8 << 20;

/// The physical address bits a macOS guest sees: the most its firmware tables map.
pub const MACOS_ADDRESS_BITS: u8 = 39;

/// How the node binds a guest's agent to its run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bootstrap {
    /// The agent is the guest's init: its command line gives it the network, and a restored one
    /// takes its new run from the restore seed of its first hello.
    LinuxInit,
    /// As [`Bootstrap::LinuxInit`], and Android's own init runs under it: the guest is ready once
    /// Android is.
    AndroidInit,
    /// A service of Windows, bound on the management port before its first hello.
    WindowsService,
    /// A daemon of macOS, bound as [`Bootstrap::WindowsService`].
    MacosDaemon,
}

impl Bootstrap {
    /// Whether the agent is a service of a system that booted itself: the node binds it on the
    /// management port, at each boot and after each restore, and its hello carries no seed.
    pub const fn is_service(self) -> bool {
        matches!(self, Bootstrap::WindowsService | Bootstrap::MacosDaemon)
    }
}

/// What a sandbox may be asked that some guest cannot do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GuestOperation {
    /// A capture of the disks alone, and what stands on one: a pause without the memory, a
    /// publication as a template.
    DiskSnapshot,
    /// Stock booted before a create asks for it.
    WarmStart,
    /// Another vCPU count or memory size than the start's.
    Resize,
    /// An application that the template starts.
    TemplateStart,
    /// Mounts, data disks and toolkits.
    Mount,
    /// Replicas of a running sandbox.
    Replica,
    /// An archive, and a move to another node.
    Archive,
    /// A return to an earlier checkpoint in place.
    Rollback,
    /// The environment that every command of the guest inherits.
    Environment,
    /// Hooks around a capture and a restore.
    Hooks,
}

impl GuestOperation {
    /// Every operation.
    pub const ALL: [GuestOperation; 10] = [
        GuestOperation::DiskSnapshot,
        GuestOperation::WarmStart,
        GuestOperation::Resize,
        GuestOperation::TemplateStart,
        GuestOperation::Mount,
        GuestOperation::Replica,
        GuestOperation::Archive,
        GuestOperation::Rollback,
        GuestOperation::Environment,
        GuestOperation::Hooks,
    ];

    /// How a refusal names the operation.
    pub const fn as_str(self) -> &'static str {
        match self {
            GuestOperation::DiskSnapshot => "disk snapshots",
            GuestOperation::WarmStart => "warm starts",
            GuestOperation::Resize => "resource resize",
            GuestOperation::TemplateStart => "template startup",
            GuestOperation::Mount => "mounts",
            GuestOperation::Replica => "replicas",
            GuestOperation::Archive => "archive and handoff",
            GuestOperation::Rollback => "rollback",
            GuestOperation::Environment => "a sandbox environment",
            GuestOperation::Hooks => "hooks",
        }
    }
}

/// What a guest of one runtime is given, and what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GuestProfile {
    /// The profile's name.
    pub name: &'static str,
    /// Whether the node launches guests of it.
    pub implemented: bool,
    /// How the node binds the guest's agent.
    pub bootstrap: Bootstrap,
    /// Hyper-V enlightenments.
    pub hyperv: bool,
    /// Whether the guest runs only at its runtime's own shape.
    pub fixed_shape: bool,
    /// The physical address bits the guest sees, where the profile names them.
    pub address_bits: Option<u8>,
    /// The desktop's devices: a framebuffer of [`GuestProfile::framebuffer_bytes`], a tablet
    /// and a mouse. A guest that serves its desktop over its network has none.
    pub desktop: bool,
    /// The framebuffer's size; 0 without a desktop.
    pub framebuffer_bytes: u64,
    /// Whether the host's KVM must scale the guest's TSC.
    pub tsc_scaling: bool,
    /// Whether a restored guest's clock goes on from its saved value, instead of jumping by the
    /// time that its checkpoint lay stored. Its agent sets the wall clock.
    pub clock_continues: bool,
    /// Whether the guest sees the processor's performance counters.
    pub performance_counters: bool,
    /// Whether the guest's agent gives memory back, trims its disks and prepares a capture. The
    /// node asks nothing of the kind of a guest whose agent does not.
    pub reclaim: bool,
    /// Whether the node's settle commands run in the guest before a startup capture.
    pub settle_commands: bool,
    /// What a sandbox of the guest cannot be asked.
    pub refuses: &'static [GuestOperation],
}

/// A Linux guest booting the node's kernel.
pub const LINUX: GuestProfile = GuestProfile {
    name: "linux",
    implemented: true,
    bootstrap: Bootstrap::LinuxInit,
    hyperv: false,
    fixed_shape: false,
    address_bits: None,
    desktop: false,
    framebuffer_bytes: 0,
    tsc_scaling: false,
    clock_continues: true,
    performance_counters: true,
    reclaim: true,
    settle_commands: true,
    refuses: &[],
};

/// An Android guest booting the node's kernel. What it refuses no drill has shown to work: a disk
/// is not captured beside a mounted `/data` that Android was not asked to settle, and its memory
/// killer has seen no memory added.
pub const ANDROID: GuestProfile = GuestProfile {
    name: "android",
    bootstrap: Bootstrap::AndroidInit,
    refuses: &[
        GuestOperation::DiskSnapshot,
        GuestOperation::WarmStart,
        GuestOperation::Resize,
        GuestOperation::TemplateStart,
        GuestOperation::Mount,
        GuestOperation::Replica,
        GuestOperation::Archive,
        GuestOperation::Rollback,
        GuestOperation::Environment,
    ],
    ..LINUX
};

/// A Windows guest booting UEFI firmware. It serves its desktop over its network, and its agent
/// has no step of a capture. The node's settle commands are a Linux guest's: none runs there.
pub const WINDOWS: GuestProfile = GuestProfile {
    name: "windows",
    implemented: true,
    bootstrap: Bootstrap::WindowsService,
    hyperv: true,
    fixed_shape: false,
    address_bits: None,
    desktop: false,
    framebuffer_bytes: 0,
    tsc_scaling: false,
    clock_continues: false,
    performance_counters: true,
    reclaim: false,
    settle_commands: false,
    refuses: &[
        GuestOperation::DiskSnapshot,
        GuestOperation::WarmStart,
        GuestOperation::Resize,
        GuestOperation::TemplateStart,
        GuestOperation::Mount,
        GuestOperation::Replica,
        GuestOperation::Rollback,
        GuestOperation::Environment,
        GuestOperation::Hooks,
    ],
};

/// A macOS guest booting UEFI firmware at its runtime's one shape. It keeps time by its TSC
/// alone, so it stays on the node that runs it: placement knows no node's TSC rate.
///
/// - Its clock goes on after a restore: its kernel waits for its other processors with a deadline
///   some 32 s ahead, and panics where the clock jumped past one that was captured.
/// - It sees no performance counters: its kernel reads them at each entry, and each read leaves
///   the guest.
pub const MACOS: GuestProfile = GuestProfile {
    name: "macos",
    implemented: true,
    bootstrap: Bootstrap::MacosDaemon,
    hyperv: false,
    fixed_shape: true,
    address_bits: Some(MACOS_ADDRESS_BITS),
    desktop: true,
    framebuffer_bytes: DESKTOP_FRAMEBUFFER_BYTES,
    tsc_scaling: true,
    clock_continues: true,
    performance_counters: false,
    reclaim: false,
    settle_commands: true,
    refuses: &GuestOperation::ALL,
};

/// A runtime the node launches no guest of.
pub const UNIMPLEMENTED: GuestProfile = GuestProfile {
    name: "unimplemented",
    implemented: false,
    refuses: &GuestOperation::ALL,
    ..LINUX
};

/// The profile of the guests of `system`, as a node states it; none for a system that no profile
/// is implemented for.
pub fn of_system(system: &str) -> Option<&'static GuestProfile> {
    [&LINUX, &ANDROID, &WINDOWS, &MACOS]
        .into_iter()
        .find(|profile| profile.name == system)
}

impl GuestProfile {
    /// Whether a sandbox of the guest may be asked `operation`.
    pub fn admits(&self, operation: GuestOperation) -> bool {
        !self.refuses.contains(&operation)
    }

    /// Refuses `operation` where the guest cannot do it. The answer is the refusal's text.
    pub fn require(&self, operation: GuestOperation) -> std::result::Result<(), String> {
        if self.admits(operation) {
            return Ok(());
        }
        Err(format!(
            "the guest runtime does not support {}",
            operation.as_str()
        ))
    }
}

impl Runtime {
    /// The runtime's profile: Linux and Android boot the node's kernel, Windows and macOS boot
    /// UEFI firmware, macOS at a shape its runtime names; anything else is [`UNIMPLEMENTED`].
    pub fn profile(&self) -> &'static GuestProfile {
        match (self.platform.os, &self.boot) {
            (Os::Linux, Boot::LinuxKernel) => &LINUX,
            (Os::Android, Boot::LinuxKernel) => &ANDROID,
            (Os::Windows, Boot::Uefi { vm_shape: None, .. }) => &WINDOWS,
            (
                Os::Macos,
                Boot::Uefi {
                    vm_shape: Some(_), ..
                },
            ) => &MACOS,
            _ => &UNIMPLEMENTED,
        }
    }

    /// [`Runtime::profile`], refusing a runtime whose profile is not implemented.
    pub fn check_launch(&self) -> Result<&'static GuestProfile> {
        let profile = self.profile();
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

    /// Refuses a boot of `vcpus` and `memory_mib` where the runtime's firmware fits one shape
    /// and this is another. The answer is the refusal's text.
    pub fn admits_shape(&self, vcpus: u32, memory_mib: u64) -> std::result::Result<(), String> {
        let Boot::Uefi {
            vm_shape: Some(shape),
            ..
        } = &self.boot
        else {
            return Ok(());
        };
        if (shape.vcpus, shape.memory_mib) == (vcpus, memory_mib) {
            return Ok(());
        }
        Err(format!(
            "the guest boots only with {} vCPUs and {} MiB of memory, the shape its firmware \
             tables were fitted for, not {vcpus} and {memory_mib}",
            shape.vcpus, shape.memory_mib
        ))
    }
}

#[cfg(test)]
#[path = "profile.test.rs"]
mod tests;
