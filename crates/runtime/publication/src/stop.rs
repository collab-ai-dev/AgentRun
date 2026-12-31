//! The stop of a running step: a flag the step reads between pieces of its work, and a wait that
//! ends with it for work that is on its way.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::Notify;

use crate::error::{Result, StoppedSnafu};

/// Asks a running step to stop at its next piece of work. Clones share the flag.
#[derive(Clone, Debug, Default)]
pub struct Stop {
    raised: Arc<Raised>,
}

#[derive(Debug, Default)]
struct Raised {
    flag: AtomicBool,
    told: Notify,
}

impl Stop {
    /// A flag not raised.
    pub fn new() -> Self {
        Stop::default()
    }

    /// Raises the flag.
    pub fn stop(&self) {
        self.raised.flag.store(true, Ordering::Release);
        self.raised.told.notify_waiters();
    }

    /// Whether the flag is raised.
    pub fn is_stopped(&self) -> bool {
        self.raised.flag.load(Ordering::Acquire)
    }

    /// Ends once the flag is raised.
    pub async fn stopped(&self) {
        let mut told = std::pin::pin!(self.raised.told.notified());
        // Told from here on, so a flag raised after it was read is not missed.
        told.as_mut().enable();
        if !self.is_stopped() {
            told.await;
        }
    }

    /// Fails with `Stopped` where the flag is raised.
    pub fn check(&self) -> Result<()> {
        if self.is_stopped() {
            return StoppedSnafu.fail();
        }
        Ok(())
    }
}
