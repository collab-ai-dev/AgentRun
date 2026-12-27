// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// NetworkBindingPhase : Where a run's network stands. `pending`: the run goes on with no network, for the reason `failure` gives, and the node tries to open it again. `preparing`: an update is staged and its worker prepared; the binding that stood is in force. `transferring`: the kernel enforces the update and the worker is told. `applied`: the worker serves the recorded binding. `closing`: an update failed after its commit and the node cuts the network. `closed`: it is cut, until another update or a resume.
/// Where a run's network stands. `pending`: the run goes on with no network, for the reason `failure` gives, and the node tries to open it again. `preparing`: an update is staged and its worker prepared; the binding that stood is in force. `transferring`: the kernel enforces the update and the worker is told. `applied`: the worker serves the recorded binding. `closing`: an update failed after its commit and the node cuts the network. `closed`: it is cut, until another update or a resume.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum NetworkBindingPhase {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "preparing")]
    Preparing,
    #[serde(rename = "transferring")]
    Transferring,
    #[serde(rename = "applied")]
    Applied,
    #[serde(rename = "closing")]
    Closing,
    #[serde(rename = "closed")]
    Closed,
}

impl std::fmt::Display for NetworkBindingPhase {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Pending => write!(f, "pending"),
            Self::Preparing => write!(f, "preparing"),
            Self::Transferring => write!(f, "transferring"),
            Self::Applied => write!(f, "applied"),
            Self::Closing => write!(f, "closing"),
            Self::Closed => write!(f, "closed"),
        }
    }
}

impl Default for NetworkBindingPhase {
    fn default() -> NetworkBindingPhase {
        Self::Pending
    }
}
