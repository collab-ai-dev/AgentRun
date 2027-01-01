//! A service brought to a state: asked once it can take the control, and waited for, boundedly.
//!
//! A close can follow an open at once, while the terminal service still starts. A service in the
//! middle of a change takes no control, so it is waited for and not refused.

use std::time::Duration;

use crate::error::{Error, refused};
use crate::system::Clock;

/// How long a service may take to reach a state.
const TRANSITION_WAIT: Duration = Duration::from_secs(30);

/// How often a service's state is read.
const POLL: Duration = Duration::from_millis(100);

/// What a service does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceState {
    /// It does not run.
    Stopped,
    /// It runs.
    Running,
    /// It is on its way to another state, and takes no control.
    Pending,
}

/// One service of the system.
pub trait ServiceControl {
    /// Its state now.
    fn state(&self) -> Result<ServiceState, Error>;

    /// Asks it to start. One that started meanwhile is no error.
    fn start(&self) -> Result<(), Error>;

    /// Asks it to stop. One that stopped meanwhile, or takes no control yet, is no error.
    fn stop(&self) -> Result<(), Error>;
}

/// Brings the service `name` to `wanted`.
pub fn reach(
    name: &str,
    service: &dyn ServiceControl,
    wanted: ServiceState,
    clock: &dyn Clock,
) -> Result<(), Error> {
    let asked = clock.elapsed();
    loop {
        match service.state()? {
            state if state == wanted => return Ok(()),
            ServiceState::Stopped => service.start()?,
            ServiceState::Running => service.stop()?,
            ServiceState::Pending => {}
        }
        if clock.elapsed().saturating_sub(asked) >= TRANSITION_WAIT {
            return Err(refused(format!(
                "the service {name} is not {} after {} s",
                match wanted {
                    ServiceState::Running => "running",
                    ServiceState::Stopped | ServiceState::Pending => "stopped",
                },
                TRANSITION_WAIT.as_secs()
            )));
        }
        clock.pause(POLL);
    }
}

#[cfg(test)]
#[path = "services.test.rs"]
mod tests;
