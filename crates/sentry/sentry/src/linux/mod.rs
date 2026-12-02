//! Linux only: the platform (the Linux address space and host over the switcher), the start and
//! its confinement, the waiter, the broker and its helpers, the sentry's end of the maker's
//! channel, and the install of seccomp programs. Every module here makes calls of the guest
//! kernel; each unsafe block carries its reason.

pub mod broker;
pub mod channel;
pub mod confine;
pub mod cpu;
pub mod host;
pub mod host_io;
pub mod platform;
pub mod pool;
pub mod sched;
pub mod scratch;
pub mod seccomp;
pub mod space;
pub mod start;
pub mod sys;
pub mod waiter;
