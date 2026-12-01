//! `agentrun-sentry-oci`: an OCI runtime with runc's command line that runs each container in a
//! sentry of its own.
//!
//! - [`cli`]: the command line, its word rules, help and version;
//! - [`spec`]: what the runtime reads of `config.json`, checked in order into a [`SpecView`], with
//!   [`mounts`], [`idmap`], [`resources`] and the [`seccomp`] compiler;
//! - [`state`]: the state directory, its record [`ContainerState`], its lock and the status;
//! - [`place`]: places resolved through the links of the container's root;
//! - [`host`]: what the runtime asks of the guest kernel, behind [`Host`]; [`SystemHost`] is the
//!   real one, and the Linux-only steps answer a typed refusal elsewhere;
//! - [`run`]: one invocation, every command against a [`Host`];
//! - [`index`]: the guest index the agent reads; [`metrics_text`]: the `metrics` text.

#![deny(unsafe_code)]

mod cgroup;
mod channel;
pub mod cli;
mod console;
mod create;
#[cfg(target_os = "linux")]
mod enter;
mod error;
mod exec;
pub mod host;
pub mod id;
pub mod idmap;
pub mod index;
mod keeper;
pub mod launch;
mod log;
pub mod metrics_text;
pub mod mounts;
pub mod names;
pub mod place;
pub mod resources;
mod runtime;
pub mod seccomp;
pub mod spec;
pub mod state;
mod sys;
pub mod syscalls;
pub mod system;
#[cfg(target_os = "linux")]
mod userns;
#[cfg(target_os = "linux")]
mod view;

pub use error::{Error, errno_text, system_text};
pub use host::{Host, Paths, SystemHost};
pub use index::GuestIndex;
pub use runtime::{Io, Runtime, run};
pub use spec::SpecView;
pub use state::ContainerState;
