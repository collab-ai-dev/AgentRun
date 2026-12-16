//! The Firecracker driver: the driver interface over the Firecracker API, with the changes
//! AgentRun carries on Firecracker.
//!
//! - [`api`]: every request as data ([`api::ApiCall`]) and the client that sends it as HTTP/1.1
//!   over the VMM's Unix socket, with the descriptors a request lends as `SCM_RIGHTS`.
//! - [`plan`]: the VM description translated into the requests of a boot and of a restore,
//!   [`limits`] its ceilings as rate limiters, [`memory_layout`] the guest's regions in its file.
//! - [`FirecrackerDriver`]: every driver operation, each failure with its disposition; captures,
//!   rounds and resizes run inside the VM's own lock.
//! - [`rounds`], [`written`], [`layers`]: dirty page rounds and their journal, the written pages
//!   and the ranges a guest gave back, the memory layers a restore lends. The data runs a load
//!   names are the driver crate's cache, given this crate's finder of a file's extents.
//! - [`manifest`]: a checkpoint's `manifest.json`.
//! - [`process`]: the host side the driver asks of ([`process::VmmHost`]); [`host`] is the node's,
//!   with the stock of pre-spawned processes, and [`spawn`] the spawn plan and its executor
//!   (`clone3` into the cgroup leaf, Landlock, `close_range`, the VMM account), which runs only on
//!   Linux.
//! - [`slow_steps`]: the watch of slow restore steps.
//! - [`hinting`]: the free page hinting run that sheds a booted guest's free pages.
//! - [`proofs`], [`rounds_proof`]: the start-up proofs a node asks of its binary: the data runs of
//!   a load, the discard of an `Async` drive, the direct I/O of a host block device and the read
//!   advice of a load, which need no guest; the memory device, memory hotplug, pmem device, rounds
//!   and pagemap proofs, which boot a small guest. [`start_proofs`] runs, as the node decides its
//!   capabilities, each one that needs no node host, as its setting asks, and keeps what held.

#![deny(unsafe_code)]

pub mod api;
pub mod burst;
mod capture;
pub mod config;
mod driver;
mod error;
pub mod hinting;
pub mod host;
pub mod layers;
pub mod limits;
pub mod manifest;
pub mod memory_layout;
pub mod plan;
pub mod process;
pub mod proofs;
pub mod rounds;
pub mod rounds_proof;
pub mod slow_steps;
pub mod spawn;
pub mod start_proofs;
pub mod vcpu_proof;
mod vm;
pub mod written;

pub use capture::{MEMORY_WRITER, image_bytes};
pub use driver::{FirecrackerDriver, OWNER_MANIFEST_VERSION, helper_body, make_device_node};
pub use error::FirecrackerError;
pub use vm::{FirecrackerVm, HeldCapture, Phase, SealedDrive};
