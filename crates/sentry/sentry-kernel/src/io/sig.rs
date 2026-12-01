//! The signals an I/O call or a terminal raises, through the signals subsystem's queues: a signal
//! to the calling thread (`SIGPIPE`, `SIGXFSZ`, `SIGTTIN`, `SIGTTOU`), and a signal to a process
//! group (a terminal's `SIGINT`, `SIGQUIT`, `SIGTSTP`, `SIGWINCH`, and the hang-up's `SIGHUP` and
//! `SIGCONT`). Each goes through the signals subsystem's send (job control, the drop of an
//! ignored signal, the queue, the interrupt), so delivery runs at the target's next return; and
//! the saved mask of a masked wait, which is the signals subsystem's too.

use std::sync::Arc;

use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::platform::{Errno, SysResult};
use crate::signals::{self, SigInfo};
use crate::task::Process;

/// `si_code` of a signal a user sent (the kernel's `send_sig` with no privilege).
pub const SI_USER: i32 = 0;
/// `si_code` of a signal the kernel sent.
pub const SI_KERNEL: i32 = 0x80;

/// Raises `signo` to the calling thread through the signals subsystem's send, as the kernel's
/// `send_sig(signo, current, 0)` does: `SI_USER` with the caller's process and real user.
pub fn raise_thread(ctx: &ThreadContext, signo: u32) {
    let info = SigInfo {
        signo,
        code: SI_USER,
        pid: ctx.process.pidns().local_id(ctx.process.id()).unwrap_or(0),
        uid: ctx.thread.creds.get().ruid,
        ..SigInfo::default()
    };
    let _ = signals::send_thread(&ctx.kernel, &ctx.process, &ctx.thread, info, false);
}

/// The live processes of group `pgid`, cloned under the table's lock.
pub fn group_members(kernel: &Kernel, pgid: i32) -> Vec<Arc<Process>> {
    let all: Vec<Arc<Process>> = kernel.table.lock().processes().cloned().collect();
    all.into_iter()
        .filter(|p| {
            let s = p.state.lock();
            s.pgid == pgid && s.zombie.is_none() && s.exiting.is_none()
        })
        .collect()
}

/// Sends `signo` to every live process of group `pgid` as the kernel does (`SI_KERNEL`); answers
/// whether a process got it.
pub fn raise_group(kernel: &Kernel, pgid: i32, signo: u32) -> bool {
    if pgid <= 0 {
        return false;
    }
    let members = group_members(kernel, pgid);
    for p in &members {
        raise_process(kernel, p, signo);
    }
    !members.is_empty()
}

/// Sends `signo` to a process through the signals subsystem's send: job control, the drop of
/// an ignored signal, the queue and the interrupt of one thread.
pub fn raise_process(kernel: &Kernel, process: &Arc<Process>, signo: u32) {
    let _ = signals::send_process(kernel, process, SigInfo::kernel(signo), false);
}

/// Saves the thread's mask and blocks `mask` less `SIGKILL` and `SIGSTOP` for a masked wait,
/// through the signals subsystem's saved mask.
pub fn swap_mask(ctx: &mut ThreadContext, mask: u64) {
    signals::set_saved_mask(ctx, mask);
}

/// The end of a masked wait: one that answers `EINTR` or `ERESTARTNOHAND` leaves the saved mask
/// for signal delivery to put back after a handler's frame records it; any other answer puts it
/// back now.
pub fn restore_mask(ctx: &mut ThreadContext, answer: &SysResult<u64>) {
    match answer {
        Err(e) if *e == Errno::EINTR || *e == Errno::ERESTARTNOHAND => {}
        _ => signals::restore_saved_mask(ctx),
    }
}
