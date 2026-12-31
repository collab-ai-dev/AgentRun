//! The orphan collector of PID 1: a process whose parent ended is the agent's child, and the
//! agent reaps it. The kernel gives an orphan to the agent's original thread, and a child of the
//! agent's own belongs to the birth thread that forked it; so the collector runs on the original
//! thread and waits for that thread's children alone. It takes no lock, and an own child that
//! ended and still waits for its output to drain hides no orphan.
//!
//! Android's init is such an orphan: its launcher ended once it had started it. Its end is the end
//! of Android in the guest, so the collector says it and clears its record.

#[cfg(target_os = "linux")]
pub use linux::collect_orphans;

#[cfg(target_os = "linux")]
mod linux {
    use tokio::signal::unix::{SignalKind, signal};

    /// Reaps every child of the calling thread that ended, however it ended. `android` is the PID
    /// of Android's init, until that one is reaped.
    #[allow(unsafe_code)]
    fn reap_ended(android: &mut Option<u32>) {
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
            let pid = unsafe { info.si_pid() };
            if reaped != 0 || pid == 0 {
                return;
            }
            if android.is_some_and(|android| i64::from(android) == i64::from(pid)) {
                *android = None;
                // SAFETY: the same record, whose status is set for a child that ended.
                let status = unsafe { info.si_status() };
                crate::android::ended(&crate::android::ended_text(info.si_code, status));
            }
        }
    }

    /// Reaps the orphans there are, and then those of each `SIGCHLD`; `android` is the PID of
    /// Android's init in a guest that runs one. The future must be polled on the process's original
    /// thread: awaited by what the runtime blocks on, never spawned.
    pub async fn collect_orphans(mut android: Option<u32>) {
        let Ok(mut ended) = signal(SignalKind::child()) else {
            crate::log::line("cannot watch SIGCHLD: orphans are not reaped");
            return;
        };
        loop {
            reap_ended(&mut android);
            if ended.recv().await.is_none() {
                return;
            }
        }
    }
}
