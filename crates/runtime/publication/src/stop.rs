//! The stop of a running step: a flag the step reads between pieces of its work.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{Result, StoppedSnafu};

/// Asks a running step to stop at its next piece of work. Clones share the flag.
#[derive(Clone, Debug, Default)]
pub struct Stop {
    flag: Arc<AtomicBool>,
}

impl Stop {
    /// A flag not raised.
    pub fn new() -> Self {
        Stop::default()
    }

    /// Raises the flag.
    pub fn stop(&self) {
        self.flag.store(true, Ordering::Release);
    }

    /// Whether the flag is raised.
    pub fn is_stopped(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }

    /// Fails with `Stopped` where the flag is raised.
    pub fn check(&self) -> Result<()> {
        if self.is_stopped() {
            return StoppedSnafu.fail();
        }
        Ok(())
    }
}
