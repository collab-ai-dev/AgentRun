//! The state objects every subsystem shares: the table, processes, threads, credentials, limits,
//! PID namespaces, pending sets and the old-space slot. Each object is shared by reference count;
//! a subsystem keeps its own fields in its part of each object (`process.fs`, `thread.signals`,
//! `state.proc`, ...), defined in its own module.

pub mod cred;
pub mod nsnum;
pub mod oldspace;
pub mod pending;
pub mod pidns;
pub mod process;
pub mod rlimit;
pub mod table;
pub mod thread;
pub mod userns;

pub use cred::{CapSets, Credentials, ThreadCreds};
pub use oldspace::OldSpace;
pub use pending::Pending;
pub use pidns::PidNamespace;
pub use process::{ExitStatus, Process, ProcessInit, ProcessState};
pub use rlimit::{Rlimit, Rlimits};
pub use table::Table;
pub use thread::{Thread, ThreadInit};
