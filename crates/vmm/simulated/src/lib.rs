//! The simulated backend: the driver interface with no KVM, no isolation and no guest workload,
//! for development and the control path's tests.
//!
//! Unlike an API mock, each VM owns a real Unix socket compatible with hybrid vsock and speaks
//! the guest wire's handshake (a restore's seed included), so the layers above run their real
//! paths against it. A capture writes small placeholder files; a restore rebuilds state rather
//! than mapping an image. Its capabilities: no memory backends, rounds of written pages (a
//! scripted count of pages, files of the guest's length and no bytes) and root cuts of a local
//! chain as the real backends take them, vCPU and memory resize accepted and recorded, a shed of
//! a running guest's free pages accepted and recorded, a jail's TAP queues accepted
//! structurally, in process.
//! Its performance is never authoritative.
//!
//! Every call follows the dispositions and state rules of the real backends, and [`Fault`]s make
//! each failure of their tables happen on demand. The VMs live in a [`SimHost`] that outlives the
//! backend, so a restart of the node is a new [`SimBackend`] over the same host, which discovers
//! and adopts them.

#![forbid(unsafe_code)]

mod backend;
mod checkpoint;
mod fault;
mod guest;
mod host;
mod rounds;

pub use backend::{SIM_OWNER_MANIFEST_VERSION, SimBackend, SimConfig, SimVm};
pub use checkpoint::{CHECKPOINT_FILE, MEMORY_FILE, STATE_FILE, SimCheckpoint};
pub use fault::Fault;
pub use guest::{
    AGENT_PORT, AgentBehavior, FORWARD_PORT, GuestWorkload, SIMULATED_AGENT, SimulatedGuest,
};
pub use host::{Breakpoint, Edge, SIM_DISK_BYTES, SimEvent, SimHost, VmState};
pub use rounds::{JOURNAL_DIR, ROUND_MEMORY_FILE, ROUND_SET_FILE};
