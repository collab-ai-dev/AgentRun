//! The sentry's core: every Linux semantic the sentry serves, over two platform interfaces, so it
//! is unit-tested on any host.
//!
//! The core reaches the guest kernel only through [`platform::Space`] (one application address
//! space) and [`platform::Host`] (the guest kernel). The binary implements both on Linux; the test
//! host of this crate's test build implements them in memory.
//!
//! **The core** (this crate's root modules):
//!
//! | Module | Holds |
//! |---|---|
//! | [`platform`] | The two interfaces, their shared types, real descriptors |
//! | [`kernel`] | The kernel object, its statistics and event listeners |
//! | [`task`] | The table, processes, threads, credentials, limits, PID namespaces, pending sets, the old-space slot |
//! | [`context`] | A tenant thread's context |
//! | [`run`] | The run loop, the guarded enter, the exit handler, the thread's end |
//! | [`serve`] | Serving a call: identity, trace, filter, dispatch, finish |
//! | [`sys`] | The dispatch table and its registration; the call numbers |
//! | [`wait`], [`kick`] | Waits, wakes, interrupts and kicks |
//! | [`spawn`] | A spawn, the program search, held gates |
//! | [`lock`], [`lockorder`] | The lock helper, sharing slots, the lock-order record |
//! | [`refusal`], [`account`] | Refusals and their counts; exits, I/O, call metrics, CPU time |
//! | [`log`] | The records the core writes |
//! | `callrecord`, `probe` | In test guests alone: a line for each call, and the calls that break the sentry |
//!
//! **The subsystems** each own one module and fill it without editing another's file. Each has
//! a `register(&mut CallTable)` the dispatch calls once, its part of each state object
//! (`KernelPart`, `ProcessPart`, `StatePart` under the process's state lock, `ThreadPart`,
//! `ContextPart`), its part of the platform interfaces where it needs the guest kernel, and the
//! hooks the core calls:
//!
//! | Step | Modules |
//! |---|---|
//! | S4 processes and memory | [`mm`], [`proc`], [`exec`] |
//! | S5 files and the view | [`fs`] |
//! | S6 signals, time, futexes | [`signals`], [`time`], [`futex`], [`ptrace`] |
//! | S7 I/O, pseudo files, network, IPC | [`io`], [`pseudo`], [`net`], [`ipc`] |

#![forbid(unsafe_code)]

pub mod account;
#[cfg(any(test, feature = "trace-calls", feature = "report-refusals"))]
mod callrecord;
pub mod change;
pub mod context;
pub mod exec;
pub mod fs;
pub mod futex;
pub mod io;
pub mod ipc;
pub mod kernel;
pub mod kick;
pub mod lock;
#[cfg(any(test, feature = "lock-order"))]
pub mod lockorder;
pub mod log;
pub mod map;
pub mod mm;
pub mod net;
pub mod platform;
#[cfg(any(test, feature = "watchdog-probe"))]
mod probe;
pub mod proc;
pub mod pseudo;
pub mod ptrace;
pub mod refusal;
pub mod run;
pub mod serve;
pub mod signals;
pub mod spawn;
pub mod sys;
pub mod task;
#[cfg(test)]
mod testhost;
pub mod time;
pub mod wait;

pub use context::ThreadContext;
pub use kernel::{Kernel, KernelConfig, KernelEvent, Listener};
pub use platform::{Errno, Exit, Host, Space, SysResult};
pub use spawn::SpawnRequest;
pub use sys::{CallTable, Handler};
