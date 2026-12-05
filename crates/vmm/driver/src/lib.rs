//! The VMM driver interface and what every backend shares.
//!
//! - [`Driver`] and [`Vm`]: the operations every backend implements, each with an external side
//!   effect taking its journal entry's operation ID; every failure ([`DriverError`]) carries its
//!   side-effect disposition.
//! - [`validate`]: a VM checked against the backend's capability matrix and the host's proofs
//!   ([`proofs`] reads them from the node's decided capabilities).
//! - [`endpoint`]: borrowed endpoints, the only form in which a backend receives a host resource.
//! - [`pool`]: the process pool's partitions, watermarks and refill.
//! - [`jail`]: the account, ruleset, descriptors, run directory, cgroup leaf, priority and
//!   seccomp changes that confine one VMM.
//! - [`cpu_template`]: template content, containment, digest and qualification.
//! - [`discovery`]: owner manifests, the classification of run directories, adoption checks.
//! - [`read_ahead`]: the gated read-ahead of a flat memory image's first reads.
//! - [`round_owned`]: the pages a running handoff's round copied, beside its file.
//! - [`timeouts`], [`vmm_log`], [`spawn`]: request bounds, the VMM log, the spawn wait.

#![forbid(unsafe_code)]

pub mod cpu_template;
pub mod discovery;
mod driver;
pub mod endpoint;
mod error;
mod exit;
pub mod jail;
pub mod pool;
pub mod proofs;
pub mod read_ahead;
pub mod round_owned;
pub mod spawn;
pub mod timeouts;
pub mod validate;
pub mod vmm_log;

pub use agentrun_error::Disposition;
pub use driver::{
    BalloonRequest, ByteRun, Capture, CaptureForm, CaptureRequest, CapturedDisk, CapturedFile,
    Checkpointed, CreateRequest, DiskFate, Driver, Ended, HandleBack, JailClaim, MemoryForm,
    MemoryImageLayout, MemorySource, MetricSample, ProbeLine, ProbeReport, ResizeRequest, Resized,
    RestoreRequest, RootCut, Round, RoundRequest, SnapshotDescription, StartRequest, Vm, VmShape,
    VmUsage,
};
pub use endpoint::{
    BorrowedEndpoint, EndpointKind, EndpointOwner, FileIdentity, NetworkAttachment,
};
pub use error::{DriverError, Result};
pub use exit::{ExitSignal, ExitStatus, ExitWatch};
