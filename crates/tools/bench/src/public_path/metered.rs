//! A runtime whose processor time is read alone.

use std::sync::{Arc, Barrier};
use std::time::Duration;

use tokio::runtime::Runtime;

/// Why a measurement did not run.
pub type Failure = Box<dyn std::error::Error + Send + Sync>;

/// A runtime whose processor time can be read.
pub struct Metered {
    /// The runtime.
    pub runtime: Runtime,
    workers: usize,
}

impl Metered {
    /// A runtime of `workers` threads.
    pub fn new(name: &str, workers: usize) -> std::io::Result<Self> {
        let workers = workers.max(1);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(workers)
            .thread_name(name)
            .enable_all()
            .build()?;
        Ok(Metered { runtime, workers })
    }

    /// The processor time its workers took so far. One task holds each worker until every worker
    /// has one, so each reads its own thread's clock.
    pub async fn cpu(&self) -> Result<Duration, Failure> {
        let all = Arc::new(Barrier::new(self.workers));
        let mut sum = Duration::ZERO;
        let reads: Vec<_> = (0..self.workers)
            .map(|_| {
                let all = Arc::clone(&all);
                self.runtime.spawn(async move {
                    all.wait();
                    rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime)
                })
            })
            .collect();
        for read in reads {
            let read = read.await?;
            sum += Duration::new(u64::try_from(read.tv_sec)?, u32::try_from(read.tv_nsec)?);
        }
        Ok(sum)
    }
}
