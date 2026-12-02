//! The raw `userfaultfd` interface: the only unsafe code of the pager.
//!
//! - [`abi`]: the ioctls, structures (`UffdioApi`, `UffdioRegister`, `UffdioCopy`,
//!   `UffdioZeropage`, ...), feature flags and messages ([`UffdMsg`], decoded to [`UffdEvent`])
//!   as the kernel's user API header defines them, and an install's outcome ([`Install`]); the
//!   layout tests run on every platform.
//! - Linux only: [`Userfaultfd`], a descriptor's handshake, registration, installs, wakes and
//!   event reads; and the passing of a descriptor between processes ([`receive`] with its
//!   descriptors, [`peer_credentials`], [`take_descriptor`] by `pidfd_getfd`,
//!   [`find_userfaultfd`]).
//! - Unix: [`SharedFlag`], the first byte of a file mapped shared, for a mark that survives a
//!   kill; [`register_readable_fd`], an owned descriptor registered with the runtime's reactor.

#![deny(unsafe_code)]

pub mod abi;
#[cfg(target_os = "linux")]
mod passing;
#[cfg(unix)]
mod ready;
#[cfg(unix)]
mod shared;
#[cfg(target_os = "linux")]
mod uffd;

pub use abi::{
    Install, UFFD_USER_MODE_ONLY, UffdEvent, UffdMsg, UffdioApi, UffdioCopy, UffdioRange,
    UffdioRegister, UffdioZeropage,
};
#[cfg(target_os = "linux")]
pub use passing::{
    MAX_PASSED_DESCRIPTORS, PeerCredentials, Received, USERFAULTFD_LINK, find_userfaultfd,
    peer_credentials, receive, take_descriptor,
};
#[cfg(unix)]
pub use ready::register_readable_fd;
#[cfg(unix)]
pub use shared::SharedFlag;
#[cfg(target_os = "linux")]
pub use uffd::{SharedUserfaultfd, Userfaultfd, register_readable};
