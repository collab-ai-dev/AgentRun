//! The hub, where a worker makes the sockets that its guests reach: the listeners of an admission,
//! and what answers a guest as from the server it named.
//!
//! A socket belongs to the namespace of the thread that makes it, and no thread of the runtime may
//! leave the host's. So each is made by a job on one of a few kept threads, which enters the hub
//! first. Nobody waits for a job but the task that asked for it.

use std::io;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::time::Duration;

use agentrun_kept_threads::{KeptThreads, Limits};
use tokio_util::task::TaskTracker;

use crate::sys;

/// The threads of a worker that make sockets in the hub. None stays when no socket is asked for:
/// an idle one holds the hub it was in last.
const THREADS: Limits = Limits {
    most: 4,
    kept: 0,
    idle_after: Duration::from_secs(10),
};

/// The threads that a worker's admissions share.
pub(crate) fn threads() -> Arc<KeptThreads> {
    Arc::new(KeptThreads::new("egress-hub", THREADS))
}

/// The hub as an admission came with it.
#[derive(Clone, Debug)]
pub(crate) struct Hub {
    namespace: Arc<OwnedFd>,
    threads: Arc<KeptThreads>,
}

impl Hub {
    pub(crate) fn new(namespace: OwnedFd, threads: Arc<KeptThreads>) -> Self {
        Hub {
            namespace: Arc::new(namespace),
            threads,
        }
    }

    /// Makes something in the hub for the admission whose tasks are `tasks`. The admission has
    /// not ended before the job has: what it made for nobody is closed by then.
    pub(crate) async fn make<T: Send + 'static>(
        &self,
        tasks: &TaskTracker,
        make: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        let (answer, answered) = tokio::sync::oneshot::channel();
        let namespace = Arc::clone(&self.namespace);
        let running = tasks.token();
        self.threads.push(move || {
            let made = sys::enter(&namespace).and_then(|()| make());
            drop(answer.send(made));
            drop(running);
        })?;
        answered
            .await
            .map_err(|_| io::Error::other("a hub thread ended before its answer"))?
    }
}

#[cfg(test)]
#[path = "hub.test.rs"]
mod tests;
