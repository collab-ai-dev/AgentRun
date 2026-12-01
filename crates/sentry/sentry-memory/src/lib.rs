//! The rules that end a process before the guest kernel's OOM killer does, shared by the sentry's
//! memory watch and the Linux agent's memory guard so both decide alike:
//!
//! - one look at a memory cgroup ([`MemoryLook`]) and the memory reclaim cannot drop
//!   ([`HeldMemory`]);
//! - the judgment from one look to the next ([`Judge`]): the [`Wall`], the churn of file pages,
//!   and the [`Gap`] between two ends;
//! - the choice of a process ([`Choice`]);
//! - the soft limit below a hard limit ([`MemorySoftLimit`]).
//!
//! These rules make no system call and allocate nothing. Beside them, [`read_ahead`] charges a
//! program's loadable segments to the caller's cgroup, which a launcher does for the sentry's
//! binary before it enters the workload's cgroup; it is the one part that makes calls.

#![forbid(unsafe_code)]

mod choice;
mod error;
mod judge;
mod limit;
mod look;
mod segments;

pub use choice::{Candidate, Choice, ChoiceRule};
pub use error::Error;
pub use judge::{Cause, Gap, Judge, JudgeLimit, Verdict};
pub use limit::{MemorySoftLimit, Wall, margin, parse_limit};
pub use look::{HeldMemory, MemoryLook};
pub use segments::{HEAD_BYTES, LoadSegments, ReadAheadPlan, read_ahead, read_ahead_plan};

/// The size of a page the rules count in.
pub const PAGE_BYTES: u64 = 4096;
