//! The global allocator of every workspace binary: jemalloc on Linux, the system allocator
//! elsewhere.
//!
//! The crate holds the process's one `#[global_allocator]` static. A binary installs it by naming
//! the crate in its entry file:
//!
//! ```ignore
//! use agentrun_allocator as _;
//! ```
//!
//! Naming the crate makes the compiler load it, and a loaded crate's `#[global_allocator]` becomes
//! the allocator of the whole program; a second global allocator anywhere in the link fails the
//! build. Only binaries name this crate; a library never does, so a library's tests and any
//! binary that does not opt in keep the default allocator.
//!
//! On Linux, jemalloc is built with unprefixed symbols, so it is also the process's `malloc`:
//! the bundled SQLite and every other C library share its heap. Its settings (a bounded arena
//! count and the thread cache size) are baked in at build time; `MALLOC_CONF` still overrides
//! them at run time.

#![forbid(unsafe_code)]

/// The allocator this build installs.
#[cfg(target_os = "linux")]
pub const NAME: &str = "jemalloc";

/// The allocator this build installs.
#[cfg(not(target_os = "linux"))]
pub const NAME: &str = "system";

#[cfg(target_os = "linux")]
#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[cfg(not(target_os = "linux"))]
#[global_allocator]
static GLOBAL: std::alloc::System = std::alloc::System;

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
