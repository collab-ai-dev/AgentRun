//! The control channel between a launcher (the guest agent, the OCI runtime, the dump tool) and
//! the sentry: a Unix stream socket carrying fixed binary frames.
//!
//! - [`frame`]: the frame (`u32` length of the rest, `u32` request ID, `u8` kind, payload), its
//!   bound, the split of a buffer into frames and the streaming [`FrameBuffer`];
//! - [`wire`]: the primitives (little-endian integers, booleans, bytes, strings, byte lists,
//!   options) with the bounds every decoder keeps;
//! - [`Request`], [`Reply`] and [`Event`], each with its kinds and payloads; [`Incoming`] tells
//!   a reply from an event;
//! - Unix only: [`ControlClient`], which says hello, sends requests with their descriptors and
//!   waits for each reply, and splits into a [`ControlSender`] and a [`ControlReader`] for a
//!   launcher that reads its connection on a thread of its own;
//! - [`SentryIndex`]: the index of running sentries the OCI runtime keeps, as a reader lists it;
//! - the dump tool ([`dump`]) and what it reads with: an ELF reader ([`elf`]), an `.eh_frame`
//!   unwinder ([`unwind`]), the stack scan for return addresses ([`scan`]) and a demangler of
//!   Rust symbol names ([`demangle`]). The sentry's panic record walks its own stack with them.
//!
//! Every decoder refuses a malformed frame with a typed [`Error`] and never panics.

#![forbid(unsafe_code)]

#[cfg(unix)]
mod client;
pub mod demangle;
pub mod dump;
pub mod elf;
mod error;
mod event;
pub mod frame;
mod incoming;
pub mod index;
mod reply;
mod request;
pub mod scan;
#[cfg(test)]
mod testelf;
pub mod unwind;
pub mod wire;

#[cfg(unix)]
pub use client::{ControlClient, ControlReader, ControlSender, MAX_DESCRIPTORS, Received};
pub use error::Error;
pub use event::{Event, ExitStatus, MemoryCause};
pub use frame::{FRAME_BOUND, Frame, FrameBuffer, VERSION, encode_frame};
pub use incoming::Incoming;
pub use index::{INDEX_DIR, IndexEntry, SentryIndex};
pub use reply::{
    HealthItem, HealthReport, MetricKind, MetricSample, ProcessEntry, Reply, ThreadInfo,
    ThreadsReport,
};
pub use request::{
    CapabilitySets, Request, Rlimit, SeccompFilter, Spawn, TerminalSize, is_plain_name,
};

/// The Linux errno a reply carries for a malformed request (`EINVAL`).
pub const EINVAL: i32 = 22;
/// The Linux errno that replaces a reply above the frame bound (`EMSGSIZE`).
pub const EMSGSIZE: i32 = 90;
