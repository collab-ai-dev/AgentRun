//! The Windows service the agent runs as: its name and account, and what an installation does.
//! The service runs as LocalSystem from the agent disk, starts automatically, and has no failure
//! actions: a crash is not restarted. Reinstallation updates a stopped service and refuses a
//! running one.

use snafu::ensure;

use crate::error::{Error, ServiceRunningSnafu};

/// The service's name.
pub const SERVICE_NAME: &str = "AgentRunGuestAgent";

/// The service's display name.
pub const DISPLAY_NAME: &str = "AgentRun guest agent";

/// The account the service runs as.
pub const SERVICE_ACCOUNT: &str = "LocalSystem";

/// Where the agent disk's volume is mounted, by its GUID, with no drive letter.
pub const AGENT_FOLDER: &str = r"C:\Program Files\AgentRun\agent";

/// The agent's file on the agent disk.
pub const AGENT_FILE: &str = "agentrun-agent-windows.exe";

/// The service's command line: the agent on the agent disk, quoted for the space in its path.
pub fn binary_path() -> String {
    format!("\"{AGENT_FOLDER}\\{AGENT_FILE}\" --service")
}

/// The state of an installed service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceState {
    Stopped,
    StartPending,
    StopPending,
    Running,
    ContinuePending,
    PausePending,
    Paused,
}

impl ServiceState {
    /// The state's name.
    pub fn name(self) -> &'static str {
        match self {
            ServiceState::Stopped => "stopped",
            ServiceState::StartPending => "starting",
            ServiceState::StopPending => "stopping",
            ServiceState::Running => "running",
            ServiceState::ContinuePending => "continuing",
            ServiceState::PausePending => "pausing",
            ServiceState::Paused => "paused",
        }
    }
}

/// What an installation does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallStep {
    /// No service yet: create it.
    Create,
    /// A stopped service: update its configuration.
    Update,
}

/// The step that installs the service over what is installed now.
pub fn install_step(installed: Option<ServiceState>) -> Result<InstallStep, Error> {
    match installed {
        None => Ok(InstallStep::Create),
        Some(state) => {
            ensure!(
                state == ServiceState::Stopped,
                ServiceRunningSnafu {
                    name: SERVICE_NAME,
                    state: state.name(),
                }
            );
            Ok(InstallStep::Update)
        }
    }
}

#[cfg(test)]
#[path = "service.test.rs"]
mod tests;
