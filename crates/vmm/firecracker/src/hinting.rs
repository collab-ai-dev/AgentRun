//! Free page hinting: the one run of the balloon's hinting that sheds a booted guest's free
//! pages once its own reclaim ran.
//!
//! A run is `PATCH /balloon/hinting/start` with `acknowledge_on_stop`, then `GET
//! /balloon/hinting/status` every [`HINTING_POLL`] until `host_cmd` reads [`HINT_DONE`]: the
//! guest reported its free pages and stopped, and the VMM acknowledged the stop, so the guest
//! takes its hinted pages back. Past the deadline the driver sends `PATCH /balloon/hinting/stop`,
//! which ends the run as done whatever the guest reported, and the shed answers `not_applied`:
//! the guest holds what it held, only fewer pages were dropped. A stop the VMM does not answer
//! leaves the guest's hinted pages in doubt: `indeterminate`.

use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_vmm_driver::DriverError;

use crate::api::model::{HintingStart, HintingStatus};
use crate::api::{ApiCall, ApiClient};
use crate::driver::backend;
use crate::error::FirecrackerError;

/// How often a run's status is read.
pub const HINTING_POLL: Duration = Duration::from_millis(5);

/// The `host_cmd` of a run the VMM acknowledged as done.
pub const HINT_DONE: u32 = 1;

/// The driver's operation name.
const OPERATION: &str = "shed";

/// The three requests of a run, as the driver sends them to one VMM.
pub(crate) trait HintingCalls {
    /// Starts a run whose stop the VMM acknowledges itself.
    fn start(&self) -> Result<(), FirecrackerError>;
    /// The run's status.
    fn status(&self) -> Result<HintingStatus, FirecrackerError>;
    /// Ends the run as done.
    fn stop(&self) -> Result<(), FirecrackerError>;
}

/// A VMM's hinting requests over its API socket, each within `bound`.
pub(crate) struct ApiHinting {
    pub(crate) api: ApiClient,
    pub(crate) bound: Duration,
}

impl HintingCalls for ApiHinting {
    fn start(&self) -> Result<(), FirecrackerError> {
        let call = ApiCall::StartHinting(HintingStart {
            acknowledge_on_stop: true,
        });
        self.api.call(&call, &[], self.bound).map(drop)
    }

    fn status(&self) -> Result<HintingStatus, FirecrackerError> {
        self.api.get(&ApiCall::GetHintingStatus, self.bound)
    }

    fn stop(&self) -> Result<(), FirecrackerError> {
        self.api
            .call(&ApiCall::StopHinting, &[], self.bound)
            .map(drop)
    }
}

/// The disposition of a request that failed: refused where the VMM answered it.
fn disposition_of(error: &FirecrackerError) -> Disposition {
    if error.answered() {
        Disposition::NotApplied
    } else {
        Disposition::Indeterminate
    }
}

/// Runs one hinting run until the VMM reads it done, polling every `poll`, or until `deadline`,
/// when it is stopped.
pub(crate) fn run(
    calls: &dyn HintingCalls,
    deadline: Instant,
    poll: Duration,
) -> Result<(), DriverError> {
    calls
        .start()
        .map_err(|error| backend(OPERATION, disposition_of(&error), error))?;
    loop {
        match calls.status() {
            Ok(status) if status.host_cmd == HINT_DONE => return Ok(()),
            Ok(_) => {}
            Err(error) => {
                tracing::debug!(%error, "a hinting run's status was not read; it is stopped");
                return stop(calls, "its status was not read");
            }
        }
        let now = Instant::now();
        if now >= deadline {
            return stop(calls, "it passed its bound");
        }
        std::thread::sleep(poll.min(deadline.saturating_duration_since(now)));
    }
}

/// Stops a run that did not end by itself; the shed answers why it was stopped.
fn stop(calls: &dyn HintingCalls, why: &str) -> Result<(), DriverError> {
    match calls.stop() {
        Ok(()) => Err(DriverError::failed(
            OPERATION,
            Disposition::NotApplied,
            format!("the hinting run was stopped: {why}"),
        )),
        Err(error) => Err(backend(OPERATION, disposition_of(&error), error)),
    }
}

#[cfg(test)]
#[path = "hinting.test.rs"]
mod tests;
