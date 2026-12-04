//! The system-call dispatch: one table of 512 arms, indexed by call number.
//!
//! **The extension point of every subsystem.** Each subsystem module has a
//! `pub(crate) fn register(table: &mut CallTable)`, which [`CallTable::build`] calls once when the
//! kernel is made; it installs its handlers with [`CallTable::handle`] and its fixed errors with
//! [`CallTable::refuse`]. A number no subsystem registers reaches the default arm: `ENOSYS`,
//! counted by number and logged once. Two registrations of one number are recorded in
//! [`CallTable::duplicates`], which a unit test keeps empty.
//!
//! A [`Handler`] reads its arguments from the thread's context ([`ThreadContext::arg`]) and answers
//! the value or the errno that lands in `rax`. A handler that writes `rax` itself (a signal
//! return) sets the context's "`rax` is final"; a restart code (512 to 516) it answers is kept for
//! signal delivery.

pub mod nr;
mod table;

pub(crate) use table::dispatch;
pub use table::{Arm, CallTable, TABLE_SIZE};

use crate::context::ThreadContext;
use crate::platform::SysResult;

/// A call's handler.
pub type Handler = fn(&mut ThreadContext) -> SysResult<u64>;
