//! Host capabilities: each feature a process uses of its host, its kernel, a driver or a binary,
//! decided once at the start of the process that uses it, logged and exported alike.
//!
//! - Each [`HostCapability`] is declared once ([`HostCapability::spec`]) as **required** (one
//!   code path; a host without it is refused at the process's start, with what the probe found),
//!   **optional** (a second code path, chosen `auto`, `on` or `off` by a [`Setting`]) or
//!   **automatic** (the process adapts with no setting): its [`CapabilityKind`].
//! - A feature is judged by a **probe of the running kernel**, never by its release number. The
//!   probes are Linux functions ([`HostProber`]); off Linux every probe answers "absent: not
//!   Linux". A feature whose proof needs the crate that uses it (a VMM booted, a namespace built)
//!   takes that proof as an input, after the kernel precondition this crate checks.
//! - [`decide`] turns a setting and a probe into a [`CapabilityDecision`]: pure, so every rule is
//!   tested on every host.
//! - [`HostCapabilities::decide`] decides a process's capabilities once at its start, logs one
//!   line per feature, and exports each in [`CAPABILITY_ENABLED`]
//!   (`agentrun_capability_enabled{process, capability, choice}`).
//! - [`DoctorReport`] runs every probe and reports one line per feature with its choice, as text
//!   or JSON, with the warnings no check judges.
//!
//! The crate does not own any feature's use.

#![deny(unsafe_code)]

mod capability;
mod decision;
mod doctor;
mod error;
mod family;
mod host;
mod probe;

pub use capability::{CapabilityKind, FeatureSpec, HostCapability, ProbeSource, Process};
pub use decision::{CapabilityDecision, Choice, ProbeOutcome, Setting, decide};
pub use doctor::{DoctorReport, DoctorRow, GuestLine, GuestState, HostLines};
pub use error::Error;
pub use family::{CAPABILITY_ENABLED, CapabilityFamily};
pub use host::{HostCapabilities, meltdown_line};
pub use probe::{Access, HostProber, PathAccess, ProbeContext, Prober, VmmAccount};
