//! The Cloud Hypervisor driver: the driver interface over Cloud Hypervisor's REST API, with the
//! changes AgentRun carries on it.
//!
//! - [`api`]: the API client (HTTP/1.1 on the VMM's Unix socket, descriptors as `SCM_RIGHTS`),
//!   every body the driver sends and every answer it reads.
//! - [`translate`]: the VM description as `vm.create`'s configuration, the NICs `vm.add-net`
//!   adds, the kernel command line and the rate limiters.
//! - [`restore`]: the one `vm.restore` request ([`RestoreRequest`]), the staging of a
//!   checkpoint, and the memory file's data runs ([`MemoryRuns`]).
//! - [`capture`]: where a capture writes the guest's memory: upstream's file, an image over a
//!   zero baseline, or the writer of the next memory layer.
//! - [`rounds`]: memory rounds ([`MemoryRounds`]): the set file, the VM's journal of sets (which
//!   outlives each round's directory, and which an adoption reads), the saved ranges, the copy,
//!   and a file's data runs as a set.
//! - [`shed`]: the shed of a booted guest's free pages: a wait until the VMM's anonymous memory
//!   holds.
//! - [`manifest`]: the checkpoint's `sandbox-manifest.json`.
//! - [`tun_fds`]: the TAP queues a VMM holds, found among its descriptors linked to the TUN
//!   device and copied through its pidfd.
//! - [`features`]: a binary qualified by its feature list.
//! - [`cpu_profile`]: what the host's KVM offers a guest ([`cpu_profile::HostCpu`]), and each
//!   qualified CPU template rendered against it as a profile file a create or restore names.
//! - [`CloudHypervisorDriver`]: the driver interface, over a [`host::ChHost`] (the Linux host,
//!   or a test's).
//! - [`spawn`] and the Linux host: the VMM's command line, its jail, its spawn.
//! - [`advice`]: the memory read advice of a burst of restores, and the driver's metrics.
//! - [`resize_proof`]: the start-up proofs of a resize: the vCPU resize's facts, found with no
//!   VM, and the memory resize proof ([`MemoryAnswer`]), which boots one.
//! - [`pmem_proof`]: the pmem (DAX) start-up proof, which decides whether a template's overlay
//!   lowers are pmem devices mounted with DAX.

#![deny(unsafe_code)]

pub mod advice;
pub mod api;
pub mod capture;
pub mod config;
pub mod cpu_profile;
mod cut;
pub mod desktop;
mod driver;
mod error;
pub mod features;
pub mod host;
mod kvm_vm;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod manifest;
mod ops;
pub mod pmem_proof;
pub mod resize_proof;
pub mod restore;
pub mod rounds;
pub mod shed;
pub mod spawn;
pub mod translate;
pub mod tun_fds;
mod vm;

pub use api::model::ThreadsAhead;
pub use config::CloudHypervisorConfig;
pub use driver::{CloudHypervisorDriver, OWNER_MANIFEST_VERSION, STOCK_SHAPE};
pub use error::{ApiResult, ChError, backend_error};
pub use ops::{LocalCowUpdater, chain_drive, chain_index};
pub use resize_proof::MemoryAnswer;
pub use restore::{MemoryRuns, RestoreRequest};
pub use rounds::MemoryRounds;
pub use vm::{ChVm, VmPhase};
