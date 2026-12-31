//! `agentrun-agent-windows`: the agent service of a Windows guest. It keeps its own server of the
//! guest wire, over the VirtIO Winsock provider, apart from the Unix agents' core.
//!
//! - [`Agent`]: the server: the handshake, the bootstrap and the resume, executions under job
//!   objects with their output kept by offset, transfers under credit, stats and probes; and
//!   [`forward`], the port-forward line protocol. It runs over any [`Platform`] and any
//!   [`Transport`], so every exchange is tested away from Windows.
//! - [`profile`]: what the Windows profile admits, and the refusal of everything else.
//! - [`binding`]: the bootstrap and resume state machine over the VM generation counter.
//! - [`command_line`], [`paths`], [`network`], [`sockaddr`], [`send`], [`listen`],
//!   [`service`]: the Windows rules the platform follows, each pure and tested.
//! - [`disk`]: the agent disk's layout (GPT, FAT32, fixed GUIDs) and its attestation.
//! - `win32` (Windows only): the platform over Win32: processes and job objects, the clock, IP
//!   Helper, the generation counter, the vsock provider, and the service.

#![deny(unsafe_code)]

pub mod binding;
pub mod bounds;
pub mod command_line;
pub mod desktop;
pub mod disk;
mod error;
pub mod files;
pub mod forward;
mod frames;
pub mod listen;
pub mod network;
mod outbox;
pub mod paths;
pub mod platform;
mod process;
pub mod profile;
pub mod refusal;
mod remember;
pub mod send;
mod server;
pub mod service;
mod slots;
pub mod sockaddr;
pub mod system;
mod transfer;
pub mod transport;
#[cfg(windows)]
pub mod win32;

pub use bounds::Bounds;
pub use error::Error;
pub use platform::Platform;
pub use profile::Port;
pub use server::{Agent, ConnectionSlot, ForwardSlot};
pub use transport::Transport;

/// The service's binary name.
pub const AGENT_NAME: &str = "agentrun-agent-windows";

/// The wire version line the binary's bytes carry; a build reads it from the bytes, so it works
/// for an agent of another architecture.
pub const WIRE_VERSION_LINE: &str = "agentrun-agent-wire-version=1.8;";

/// The agent's build, for `HelloAck`.
pub fn build() -> String {
    format!("{AGENT_NAME} {}", env!("CARGO_PKG_VERSION"))
}

/// Runs the service under the service control manager until it is stopped.
#[cfg(windows)]
pub fn run_service() -> Result<(), Error> {
    win32::service::run()
}

/// Runs the service: this system is no Windows guest.
#[cfg(not(windows))]
pub fn run_service() -> Result<(), Error> {
    error::UnsupportedSnafu {
        action: "run the Windows agent service",
    }
    .fail()
}

/// Runs the agent in the foreground, as the native agent tests do.
#[cfg(windows)]
pub fn run_foreground() -> Result<(), Error> {
    win32::service::run_foreground()
}

/// Runs the agent in the foreground: this system is no Windows guest.
#[cfg(not(windows))]
pub fn run_foreground() -> Result<(), Error> {
    error::UnsupportedSnafu {
        action: "run the Windows agent",
    }
    .fail()
}

/// Installs the service, or updates a stopped one.
#[cfg(windows)]
pub fn install_service() -> Result<(), Error> {
    win32::service::install()
}

/// Installs the service: this system is no Windows guest.
#[cfg(not(windows))]
pub fn install_service() -> Result<(), Error> {
    error::UnsupportedSnafu {
        action: "install the Windows agent service",
    }
    .fail()
}

/// Writes the agent disk holding `agent` and `helper` to `out`, and its attestation beside it.
pub fn write_agent_disk(
    out: &std::path::Path,
    agent: &std::path::Path,
    helper: &std::path::Path,
) -> Result<(), Error> {
    let agent = std::fs::read(agent).map_err(error::system("read the agent"))?;
    let helper = std::fs::read(helper).map_err(error::system("read the desktop helper"))?;
    let image = disk::build(&[
        disk::DiskFile {
            name: service::AGENT_FILE,
            bytes: &agent,
        },
        disk::DiskFile {
            name: "agentrun-desktop-windows.exe",
            bytes: &helper,
        },
    ])?;
    let attestation = disk::attestation(&image, &agent, &helper);
    std::fs::write(out, &image).map_err(error::system("write the agent disk"))?;
    let mut manifest = out.as_os_str().to_owned();
    manifest.push(".attestation");
    std::fs::write(manifest, attestation).map_err(error::system("write the attestation"))
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
