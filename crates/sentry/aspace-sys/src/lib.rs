//! The raw interface of the address space switcher, the guest kernel patch the sentry runs on.
//!
//! Everything here is a definition both sides must match byte for byte, and each layout is
//! asserted at compile time, so a host that builds the crate has checked every size, offset and
//! alignment:
//!
//! - [`request`]: the interface revision, the ioctl encoding and every request number, the two
//!   system calls of a thread's page (the enter and the request call) and their answers;
//! - [`abi`]: the structure of every request ([`RegisterFile`] among them), its flags and bounds;
//! - [`page`]: the thread's two shared pages ([`SharedPage`], [`CallSlot`]), the pass rule of a
//!   carried call and the carried and answered call numbers;
//! - [`exit`]: exit reasons ([`ExitReason`]) and the fault code;
//! - [`copies`]: the argument-copy descriptor of each call number and the answer marks;
//! - [`numbers`]: the pages of numbers ([`NumberSlot`]) and the waiter table;
//! - [`errno`]: the guest kernel's errno values ([`Errno`]), the same on every host;
//! - Linux only: [`device`], the calls themselves.

#![deny(unsafe_code)]

pub mod abi;
pub mod copies;
#[cfg(target_os = "linux")]
pub mod device;
pub mod errno;
pub mod exit;
pub mod numbers;
pub mod page;
pub mod request;

pub use abi::{RegisterFile, ThreadState};
pub use errno::Errno;
pub use exit::{ExitReason, FaultCode};
pub use numbers::NumberSlot;
pub use page::{CallSlot, SharedPage};
