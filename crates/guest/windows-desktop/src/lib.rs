//! `agentrun-desktop-windows`: the one-shot desktop helper of a Windows guest, started through
//! authenticated agent exec. It reads one bounded request on standard input, opens, inspects,
//! closes or revokes the desktop the request names, writes one descriptor on standard output and
//! exits; it keeps nothing between requests but the desktop's ownership record.
//!
//! - [`setup`]: the desktop's states and what each request does to them (`DesktopSetup`).
//! - [`record`] and [`store`]: the ownership record (a password's digest, never the password)
//!   and the exclusive lock that serializes helpers.
//! - [`system`]: the system calls a setup makes; `win32` (Windows only) makes them: the local
//!   account, the RDP listener with TLS and network-level authentication, the certificate
//!   Windows makes for it, the sessions and the image's marker.
//! - [`services`]: a service brought to a state, with its bounded wait.
//! - [`helper`]: the request on standard input, the answer on standard output, the exit.
//!
//! The screen and the pointer are the node's, from the VM's devices; no desktop service runs in
//! the guest.

#![deny(unsafe_code)]

mod error;
pub mod helper;
pub mod record;
pub mod services;
pub mod setup;
pub mod store;
pub mod system;
#[cfg(windows)]
pub mod win32;

pub use error::Error;

/// The system the helper runs on.
#[cfg(windows)]
pub fn native_system() -> impl system::DesktopSystem {
    win32::WindowsDesktop::default()
}

/// The system the helper runs on: away from Windows, every call is refused.
#[cfg(not(windows))]
pub fn native_system() -> impl system::DesktopSystem {
    system::Unsupported::default()
}
