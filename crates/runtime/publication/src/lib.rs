//! What a publication lays out, encodes and sends.

#![forbid(unsafe_code)]

#[cfg(test)]
extern crate self as agentrun_publication;

pub mod block_set;
pub mod canonical;
pub mod disk;
pub mod encode;
mod error;
mod fold;
pub mod journal;
pub mod memory;
mod metrics;
mod mount_reads;
mod phases;
mod record;
pub mod retry;
pub mod rounds;
pub mod runner;
pub mod selected;
pub mod send;
mod stop;
pub mod store;
pub mod target;
pub mod version;

pub use agentrun_artifact_format::Compression;
pub use error::{FailureClass, PublicationError, Result, SourceError};
pub use metrics::{ENCODE_METRICS, EncodeMetrics, METRICS, PublicationMetrics, PublicationPhase};
pub use record::{
    AnyCompressor, ArtifactRow, ChainBase, CopyRepair, CutDisk, DiskBase, DiskPlan, EncodeOrder,
    EncodedContent, FlatDisk, GrantedCopy, LayoutEntry, LocalDisk, MemoryImage, MemoryPlan,
    PublicationOutcome, PublicationStep, RegisteredBase, RoundOrder, SendOrder, SentCopy,
    StepClass, StepKind, StepRecord, StopOrder, ToolsDrive,
};
pub use stop::Stop;

#[cfg(test)]
#[path = "testkit.test.rs"]
mod testkit;
