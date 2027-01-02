//! The dispatch table and the registration of every subsystem.

use std::fmt;

use super::Handler;
use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::{exec, fs, futex, io, ipc, mm, net, proc, pseudo, ptrace, signals, time};

/// Call numbers below this have an arm; every other number reaches the default arm.
pub const TABLE_SIZE: usize = 512;

/// What one call number does.
#[derive(Clone, Copy, Debug)]
pub enum Arm {
    /// No arm: `ENOSYS`, counted and logged once.
    Default,
    /// A handler.
    Handler(Handler),
    /// A fixed error, not counted.
    Fixed(Errno),
}

/// The arms of every call number.
pub struct CallTable {
    arms: Box<[Arm; TABLE_SIZE]>,
    duplicates: Vec<u32>,
}

impl CallTable {
    /// A table whose every number reaches the default arm.
    pub fn empty() -> CallTable {
        CallTable {
            arms: Box::new([Arm::Default; TABLE_SIZE]),
            duplicates: Vec::new(),
        }
    }

    /// The kernel's table: every subsystem registers its arms.
    pub fn build() -> CallTable {
        let mut t = CallTable::empty();
        mm::register(&mut t);
        proc::register(&mut t);
        exec::register(&mut t);
        fs::register(&mut t);
        signals::register(&mut t);
        time::register(&mut t);
        futex::register(&mut t);
        ptrace::register(&mut t);
        io::register(&mut t);
        pseudo::register(&mut t);
        net::register(&mut t);
        ipc::register(&mut t);
        t
    }

    fn set(&mut self, nr: u32, arm: Arm) {
        let Some(slot) = self.arms.get_mut(nr as usize) else {
            self.duplicates.push(nr);
            return;
        };
        if !matches!(slot, Arm::Default) {
            self.duplicates.push(nr);
        }
        *slot = arm;
    }

    /// Installs the handler of call `nr`. A number at or past [`TABLE_SIZE`], or one that has an
    /// arm already, is recorded as a duplicate.
    pub fn handle(&mut self, nr: u32, handler: Handler) {
        self.set(nr, Arm::Handler(handler));
    }

    /// Makes call `nr` answer a fixed error, before any argument check and with no count.
    pub fn refuse(&mut self, nr: u32, errno: Errno) {
        self.set(nr, Arm::Fixed(errno));
    }

    /// Numbers registered twice, or past the table.
    pub fn duplicates(&self) -> &[u32] {
        &self.duplicates
    }

    /// The arm of call `nr`; every number from [`TABLE_SIZE`] up, x32 numbers among them, has
    /// the default arm.
    #[inline]
    pub fn arm(&self, nr: u64) -> Arm {
        usize::try_from(nr)
            .ok()
            .and_then(|i| self.arms.get(i))
            .copied()
            .unwrap_or(Arm::Default)
    }

    /// The numbers that have an arm.
    pub fn armed(&self) -> impl Iterator<Item = u32> + '_ {
        self.arms
            .iter()
            .enumerate()
            .filter(|(_, a)| !matches!(a, Arm::Default))
            .map(|(i, _)| i as u32)
    }
}

impl Default for CallTable {
    fn default() -> CallTable {
        CallTable::build()
    }
}

impl fmt::Debug for CallTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallTable")
            .field("armed", &self.armed().count())
            .field("duplicates", &self.duplicates)
            .finish()
    }
}

/// Serves call `nr` in `ctx` through the kernel's table. The arm is copied out first, so the
/// call borrows nothing of the kernel and clones no reference.
#[inline]
pub(crate) fn dispatch(ctx: &mut ThreadContext, nr: u64) -> SysResult<u64> {
    let arm = ctx.kernel.calls().arm(nr);
    match arm {
        Arm::Handler(h) => h(ctx),
        Arm::Fixed(errno) => Err(errno),
        Arm::Default => {
            #[cfg(any(test, feature = "watchdog-probe"))]
            if let Some(answer) = crate::probe::serve(ctx, nr) {
                return answer;
            }
            Err(ctx.no_handler(nr))
        }
    }
}

#[cfg(test)]
#[path = "table.test.rs"]
mod tests;
