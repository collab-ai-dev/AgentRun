//! The VMM driver interface and what every backend shares.
//!
//! - [`Driver`] and [`Vm`]: the operations every backend implements, each with an external side
//!   effect taking its journal entry's operation ID; every failure ([`DriverError`]) carries its
//!   side-effect disposition.
//! - [`boot_line`]: the words a cold boot's kernel command line takes from the node after the
//!   device layout's: reclaim, page reporting and the kernel features the node turns off.
//! - [`validate`]: a VM checked against the backend's capability matrix and the host's proofs
//!   ([`proofs`] reads them from the node's decided capabilities).
//! - [`endpoint`]: borrowed endpoints, the only form in which a backend receives a host resource.
//! - [`pool`]: the process pool's partitions, watermarks and refill; [`stock`] the threads that
//!   keep it filled; [`pool_metrics`] its families.
//! - [`exits`]: the one thread that sees every VMM's exit; [`unfinished`] what a spawn that fails
//!   gives back.
//! - [`advice`]: the VMMs of a burst that are told to read normally again once it is over.
//! - [`steps`]: the timed steps of a start inside a driver; [`slow_steps`] the watch of those of a
//!   restore that run late.
//! - [`data_runs`]: the cache of a base file's data runs, which a restore names to its VMM.
//! - [`jail`]: the account, ruleset, descriptors, run directory, cgroup leaf, priority and
//!   seccomp changes that confine one VMM.
//! - [`cpu_template`]: template content, containment, digest and qualification.
//! - [`discovery`]: owner manifests, the classification of run directories, adoption checks.
//! - [`read_ahead`]: the gated read-ahead of a flat memory image's first reads.
//! - [`timeouts`], [`vmm_log`], [`spawn`]: request bounds, the VMM log, the spawn wait.

#![deny(unsafe_code)]

pub mod advice;
pub mod boot_line;
pub mod cpu_template;
pub mod data_runs;
pub mod device_burst;
pub mod discovery;
mod driver;
pub mod endpoint;
mod error;
mod exit;
pub mod exits;
pub mod jail;
pub mod mappings;
pub mod pool;
pub mod pool_metrics;
pub mod proofs;
pub mod read_ahead;
pub mod slot_source;
pub mod slow_steps;
pub mod spawn;
pub mod steps;
pub mod stock;
pub mod stop;
pub mod timeouts;
pub mod unfinished;
pub mod validate;
pub mod vmm_log;
mod write_back;

pub use agentrun_error::Disposition;
pub use boot_line::{BootLine, GuestFamily, GuestNetwork, KernelFeatures};
pub use driver::{
    BalloonRequest, ByteRun, Capture, CaptureForm, CaptureRequest, CapturedDisk, CapturedFile,
    CreateRequest, CutBase, DiskCut, DiskCutRequest, DiskFate, Driver, Ended, GivenBack,
    GuestDiscards, GuestPager, HandleBack, JailClaim, MemoryForm, MemoryImageLayout, MemorySource,
    PagedVmm, ProbeLine, ProbeReport, ResizeRequest, Resized, RestoreRequest, RootCut, Round,
    RoundRequest, ShadowPages, ShedRequest, SnapshotDescription, StartRequest, StockDepth,
    UsageRead, Vm, VmIo, VmShape, VmUsage,
};
pub use endpoint::{
    BorrowedEndpoint, EndpointKind, EndpointOwner, FileIdentity, NetworkAttachment,
};
pub use error::{DriverError, Result};
pub use exit::{ExitSignal, ExitStatus, ExitWatch};
pub use mappings::PageReporting;
pub use slot_source::{PooledSlot, SlotSource, TakenSlot};
pub use steps::{StartStep, StartSteps, StepLaps};
pub use stop::{RESUME_TRIES, resume_after_stop};
pub use write_back::write_back;
