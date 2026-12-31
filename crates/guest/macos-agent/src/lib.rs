//! `agentrun-agent-macos`, the agent of a macOS guest: a launchd daemon run from the agent disk
//! once its volume is mounted, on the shared agent core.
//!
//! - [`platform`]: [`MacosGuest`], the platform the agent port serves (processes started with
//!   `posix_spawn`, files, the readiness evidence), and [`ManagementPort`], which serves only the
//!   service's binding.
//! - [`profile`]: [`ProfileAdmission`], what the macOS profile admits and the typed refusal of
//!   everything else: no PTY, no named POSIX user, no environment file, no Linux operation.
//! - [`service`]: the binding: `ServiceBootstrap` sets the clock and the network; `ServiceResume`
//!   mixes the node's randomness into the kernel's generator, sets the clock and applies a
//!   changed network. [`gate`] answers the agent port's handshake with an error until the service
//!   holds a binding.
//! - [`net`]: the guest network through `networksetup`, `arp`, `ndp` and `scutil`.
//! - [`vsock`], [`stream`], [`spawn`]: the transport, descriptors as async streams, processes and
//!   their ends (kqueue tells an exit without reaping it).
//! - [`launchd`]: the daemon's property list; [`rootfs`]: the root's evidence.

#![deny(unsafe_code)]

pub mod binding;
pub mod clock;
pub mod disk;
pub mod entropy;
pub mod error;
pub mod gate;
pub mod launchd;
pub mod log;
pub mod net;
pub mod platform;
pub mod priority;
pub mod profile;
pub mod rootfs;
pub mod service;
pub mod signature;
pub mod spawn;
pub mod start;
pub mod stream;
pub mod vsock;

pub use error::Error;
pub use platform::{MacosCore, MacosGuest, ManagementPort};
pub use profile::ProfileAdmission;
pub use service::{Service, ServiceSystem};

/// The wire version line the binary's bytes carry; an agent disk's build reads it from the
/// bytes, so it works for an agent of another architecture.
pub const WIRE_VERSION_LINE: &str = "agentrun-agent-wire-version=1.7;";

/// The agent's build, for `HelloAck`.
pub const BUILD: &str = concat!("agentrun-agent-macos ", env!("CARGO_PKG_VERSION"));

/// The agent's file name on the agent disk.
pub const AGENT_FILE: &str = "agentrun-agent-macos";
/// The desktop helper's file name on the agent disk.
pub const HELPER_FILE: &str = "agentrun-desktop-macos";

/// Writes the agent disk holding `agent` and `helper` to `out`, and its attestation beside it as
/// `<out>.manifest`. An agent that no certificate signed is refused: an image's privacy grants would
/// not hold for the agent after it.
pub fn write_agent_disk(
    out: &std::path::Path,
    agent: &std::path::Path,
    helper: &std::path::Path,
) -> Result<(), Error> {
    let agent = std::fs::read(agent).map_err(error::system("read the agent"))?;
    let helper = std::fs::read(helper).map_err(error::system("read the desktop helper"))?;
    let requirement =
        signature::requirement(&agent).or_else(|reason| error::DiskSnafu { reason }.fail())?;
    let image = disk::build(&[
        disk::DiskFile {
            name: AGENT_FILE,
            bytes: &agent,
        },
        disk::DiskFile {
            name: HELPER_FILE,
            bytes: &helper,
        },
    ])?;
    let attestation = disk::attestation(&image, &agent, &helper, &requirement);
    std::fs::write(out, &image).map_err(error::system("write the agent disk"))?;
    let mut manifest = out.as_os_str().to_owned();
    manifest.push(".manifest");
    std::fs::write(manifest, attestation).map_err(error::system("write the attestation"))
}

/// Runs the agent until launchd stops it.
#[cfg(target_os = "macos")]
pub fn agent() -> Result<(), Error> {
    start::run()
}

/// Runs the agent: this system is no macOS guest.
#[cfg(not(target_os = "macos"))]
pub fn agent() -> Result<(), Error> {
    error::UnsupportedSnafu {
        action: "run the macOS agent",
    }
    .fail()
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
