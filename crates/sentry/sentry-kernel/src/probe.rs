//! The watchdog probe of a test guest: three calls far past the table, each of which breaks the
//! sentry in one way that its watchdog, its fault handler or its panic hook must tell of. Only a
//! build with the `watchdog-probe` feature serves them; any other refuses the numbers as it
//! refuses every number without an arm.

use std::hint::black_box;

use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::platform::SysResult;
use crate::proc::in_place::pause;

/// Keeps its thread in the sentry for the seconds of its first argument, marking no wait.
pub const STAY: u64 = 0x5e_0001;
/// Ends its thread's stack in the sentry's own code.
pub const OVERFLOW: u64 = 0x5e_0002;
/// Panics in the sentry's own code.
pub const PANIC: u64 = 0x5e_0003;

/// The longest stay, in seconds.
const STAY_MAX: u64 = 600;
/// How long the thread of a stay sleeps at a time.
const NAP_NS: u64 = 100_000_000;

/// Serves call `nr` where it is one of the three.
pub(crate) fn serve(ctx: &mut ThreadContext, nr: u64) -> Option<SysResult<u64>> {
    match nr {
        STAY => {
            stay(&ctx.kernel, ctx.arg(0).min(STAY_MAX) * 1_000_000_000);
            Some(Ok(0))
        }
        OVERFLOW => Some(Ok(overflow(1))),
        PANIC => panic!("watchdog probe: a panic of the sentry's own code"),
        _ => None,
    }
}

/// Sleeps for `ns`, one nap after the other.
fn stay(kernel: &Kernel, ns: u64) {
    let until = kernel.now_ns().saturating_add(ns);
    loop {
        let left = until.saturating_sub(kernel.now_ns());
        if left == 0 {
            return;
        }
        pause(kernel, left.min(NAP_NS));
    }
}

/// Calls itself until the stack ends; the frame of each call is read after the next one
/// returned, so that none of them can be left out.
#[inline(never)]
fn overflow(depth: u64) -> u64 {
    let frame = black_box([depth; 64]);
    if depth == 0 {
        return 0;
    }
    overflow(depth.wrapping_add(1)).wrapping_add(black_box(&frame)[0])
}

#[cfg(test)]
#[path = "probe.test.rs"]
mod tests;
