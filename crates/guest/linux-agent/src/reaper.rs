//! The orphan collector of PID 1: a process whose parent ended is the agent's child, and the
//! agent reaps it. The kernel gives an orphan to the agent's original thread, and a child of the
//! agent's own belongs to the birth thread that forked it; so the collector runs on the original
//! thread and waits for that thread's children alone. It takes no lock, and an own child that
//! ended and still waits for its output to drain hides no orphan.

#[cfg(target_os = "linux")]
pub use linux::collect_orphans;

#[cfg(target_os = "linux")]
mod linux {
    use tokio::signal::unix::{SignalKind, signal};

    /// Reaps every child of the calling thread that ended, however it ended.
    #[allow(unsafe_code)]
    fn reap_ended() {
        loop {
            // SAFETY: `siginfo_t` is plain data and all zeros is a valid value of it.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: `info` is valid for the write waitid makes.
            let reaped = unsafe {
                libc::waitid(
                    libc::P_ALL,
                    0,
                    &raw mut info,
                    libc::WEXITED | libc::WNOHANG | libc::__WNOTHREAD,
                )
            };
            // SAFETY: waitid filled a SIGCHLD record, whose PID field is set (0 when no child
            // has ended).
            if reaped != 0 || unsafe { info.si_pid() } == 0 {
                return;
            }
        }
    }

    /// Reaps the orphans there are, and then those of each `SIGCHLD`. The future must be polled on
    /// the process's original thread: awaited by what the runtime blocks on, never spawned.
    pub async fn collect_orphans() {
        let Ok(mut ended) = signal(SignalKind::child()) else {
            crate::log::line("cannot watch SIGCHLD: orphans are not reaped");
            return;
        };
        loop {
            reap_ended();
            if ended.recv().await.is_none() {
                return;
            }
        }
    }
}
