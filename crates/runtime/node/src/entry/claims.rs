//! The claims on checkpoint directories: what the sweep of unclaimed directories keeps. The list
//! is whole or it is no list, since a directory whose claim was not read looks unclaimed.

use agentrun_node_store::StoredClaim;
use serde::Deserialize;

use crate::entry::publish::JobPhase;

/// The part of an artifact's or a publication job's body that claims.
#[derive(Deserialize)]
struct ClaimBody {
    directory: String,
}

/// The phases of the publication jobs that claim nothing more.
pub fn ended_phases() -> Vec<&'static str> {
    JobPhase::ALL
        .into_iter()
        .filter(|phase| phase.is_ended())
        .map(JobPhase::as_str)
        .collect()
}

/// The directory `claim` names, or why its row does not say.
pub fn claimed_directory(claim: &StoredClaim) -> Result<String, String> {
    serde_json::from_slice::<ClaimBody>(&claim.body)
        .map(|body| body.directory)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "claims.test.rs"]
mod tests;
