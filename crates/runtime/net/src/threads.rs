//! The threads that work in the hub: each job enters the hub, whatever its thread did before, and
//! none runs on a thread that does anything else. How a job enters is the pool's one seam: the
//! hub's namespace on Linux, anything in tests.

use std::sync::Arc;

use agentrun_kept_threads::{KeptThreads, Limits};
use snafu::ResultExt;

use crate::error::{ChannelSnafu, Result, SystemSnafu};
use crate::sys::{HUB_THREAD_IDLE, KEPT_HUB_THREADS, MAX_HUB_THREADS};

/// What brings a job's thread into the hub; a failure is the job's.
pub type Entry = Arc<dyn Fn() -> Result<()> + Send + Sync>;

/// The kept threads of the hub.
pub struct HubThreads {
    entry: Entry,
    threads: KeptThreads,
}

impl std::fmt::Debug for HubThreads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.threads.fmt(f)
    }
}

impl HubThreads {
    /// Threads that run `entry` before each job.
    pub fn with_entry(entry: Entry) -> Self {
        let limits = Limits {
            most: MAX_HUB_THREADS,
            kept: KEPT_HUB_THREADS,
            idle_after: HUB_THREAD_IDLE,
        };
        HubThreads {
            entry,
            threads: KeptThreads::new("hub", limits),
        }
    }

    /// Runs `job` in the hub and waits for its answer.
    pub fn run<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static) -> Result<T> {
        let (answer, answered) = std::sync::mpsc::sync_channel(1);
        let entry = Arc::clone(&self.entry);
        let entered = move || {
            let _ = answer.send(entry().map(|()| job()));
        };
        self.threads.push(entered).context(SystemSnafu {
            what: "starting a hub thread",
        })?;
        answered.recv().unwrap_or_else(|_| {
            ChannelSnafu {
                reason: "a hub thread ended before its answer",
            }
            .fail()
        })
    }
}

#[cfg(test)]
#[path = "threads.test.rs"]
mod tests;
