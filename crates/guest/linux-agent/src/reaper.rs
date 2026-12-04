//! The orphan collector of PID 1: a process whose parent ended is the agent's child, and the
//! agent reaps it. The agent's own children are left to their owners, which reap a leader only
//! once its output drained; while such a zombie comes first, the collector waits for its
//! owner's reap and looks again.

#[cfg(target_os = "linux")]
pub use linux::collect_orphans;

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::Arc;

    use rustix::process::{Pid, WaitOptions, waitpid};
    use tokio::signal::unix::{SignalKind, signal};
    use tokio::sync::Notify;

    use crate::spawn::Children;

    /// The first child that ended, without reaping it.
    #[allow(unsafe_code)]
    fn first_ended() -> Option<u32> {
        // SAFETY: `siginfo_t` is plain data and all zeros is a valid value of it.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: `info` is valid for the write waitid makes; WNOWAIT leaves the child.
        let looked = unsafe {
            libc::waitid(
                libc::P_ALL,
                0,
                &raw mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if looked != 0 {
            return None;
        }
        // SAFETY: waitid filled a SIGCHLD record, whose PID field is set (0 when no child
        // has ended).
        let pid = unsafe { info.si_pid() };
        u32::try_from(pid).ok().filter(|pid| *pid > 0)
    }

    /// Reaps orphans on each SIGCHLD and after each reap of an owner.
    pub async fn collect_orphans(children: Children, reaped: Arc<Notify>) {
        let Ok(mut ended) = signal(SignalKind::child()) else {
            crate::log::line("cannot watch SIGCHLD: orphans are not reaped");
            return;
        };
        loop {
            tokio::select! {
                _ = ended.recv() => {}
                () = reaped.notified() => {}
            }
            loop {
                let tracked = children.lock();
                let Some(pid) = first_ended() else {
                    break;
                };
                if tracked.contains(&pid) {
                    break;
                }
                if let Some(pid) = Pid::from_raw(pid as i32) {
                    let _ = waitpid(Some(pid), WaitOptions::NOHANG);
                }
            }
        }
    }
}
