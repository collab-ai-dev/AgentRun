//! What the core uses of one application address space.

use std::fmt;
use std::sync::Arc;

use super::numbers::Numbers;
use super::types::{Answer, Exit, FrameFpu, Regs, SysResult};

/// The core's part of [`Space`](super::Space). Each fast-path member has a default that says
/// "cannot", so a space with no page behaves correctly, only slower.
pub trait SpaceCore: Send + Sync + fmt::Debug {
    /// Runs the calling thread in the space until it exits. An error is a refused enter.
    fn enter(&self, regs: &mut Regs) -> SysResult<Exit>;

    /// Makes host thread `tid` return from its enter: `EAGAIN` while the thread is not inside,
    /// `ESRCH` for a thread that ended.
    fn kick(&self, tid: i32) -> SysResult<()>;

    /// Turns the calling thread's published answers on or off. False while the thread has
    /// nothing to turn yet: the caller asks again.
    fn answers(&self, _on: bool) -> bool {
        true
    }

    /// Publishes how the switcher answers call `nr` with no exit; `None` takes it back.
    fn publish(&self, _nr: u64, _answer: Option<Answer>) -> bool {
        false
    }

    /// The space's pages of numbers, made at the first ask and kept; `None` where the space has
    /// none (a failed mapping stays failed for the space's life).
    fn numbers(&self) -> Option<Arc<dyn Numbers>> {
        None
    }

    /// The calls of the calling thread that the switcher answered with no exit so far.
    fn answered(&self) -> u64 {
        0
    }

    /// The answer of the call the last enter ran, once.
    fn call_done(&self) -> Option<SysResult<u64>> {
        None
    }

    /// Takes back a call no enter ran.
    fn cancel_call(&self) {}

    /// Arms call `nr` with `args` for the next enter: the switcher runs it with the sentry's
    /// descriptors, the application taking its result when it passes (an errno equal to `pass`,
    /// every errno for `u32::MAX`, a count of at least `least`). False: the space carries no call,
    /// and the handler serves it.
    fn arm_call(&self, _nr: u32, _args: [u64; 6], _pass: u32, _least: u64) -> bool {
        false
    }

    /// Writes now what waited for the enter.
    fn flush_writes(&self) -> SysResult<()> {
        Ok(())
    }

    /// Forgets the argument copies.
    fn drop_copied(&self) {}

    /// Leaves the FPU part of a signal frame for the next enter; false: the caller makes it with
    /// the host's FPU calls.
    fn defer_fpu(&self, _op: FrameFpu) -> bool {
        false
    }

    /// Takes back the FPU part of a frame that no enter made.
    fn take_fpu(&self) -> Option<FrameFpu> {
        None
    }

    /// Reads all of `buf` at `addr`, or fails.
    fn read(&self, addr: u64, buf: &mut [u8]) -> SysResult<()>;

    /// Writes all of `buf` at `addr`, or fails.
    fn write(&self, addr: u64, buf: &[u8]) -> SysResult<()>;

    /// The bytes the switcher copied at the exit, when it copied them; false: read the memory.
    fn copied_bytes(&self, _addr: u64, _buf: &mut [u8]) -> bool {
        false
    }

    /// The string the switcher copied at the exit, when it copied it whole.
    fn copied_string(&self, _addr: u64, _out: &mut Vec<u8>) -> bool {
        false
    }

    /// A write that lands at the thread's next enter; false: the caller writes now.
    fn defer_write(&self, _addr: u64, _bytes: &[u8]) -> bool {
        false
    }

    /// Resident and swapped pages.
    fn stat(&self) -> SysResult<(u64, u64)>;

    /// The resident pages by kind, the swapped pages and the page tables' bytes. Default: the
    /// resident pages as anonymous ones, from [`SpaceCore::stat`].
    fn counts(&self) -> SysResult<SpaceCounts> {
        let (resident, swapped) = self.stat()?;
        Ok(SpaceCounts {
            resident,
            swapped,
            anon: resident,
            ..SpaceCounts::default()
        })
    }

    /// The key of the space's private futexes; no two live spaces share one.
    fn id(&self) -> usize;
}

/// The switcher's counts of one address space, in pages but the page tables'.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpaceCounts {
    pub resident: u64,
    pub swapped: u64,
    pub anon: u64,
    pub file: u64,
    pub shmem: u64,
    pub page_table_bytes: u64,
}
