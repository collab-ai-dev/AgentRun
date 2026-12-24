// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EndedRunReport {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    /// The kill that ended the run; null where the node ended it on its own.
    #[serde(rename = "kill_operation_id", deserialize_with = "Option::deserialize")]
    pub kill_operation_id: Option<agentrun_identity::Uuid>,
    /// A commit of the run's archive, its handoff or a replica may have been sent although the run never moved.
    #[serde(rename = "commit_may_land")]
    pub commit_may_land: bool,
}

impl EndedRunReport {
    pub fn new(
        sandbox_id: String,
        tenancy: String,
        kill_operation_id: Option<agentrun_identity::Uuid>,
        commit_may_land: bool,
    ) -> EndedRunReport {
        EndedRunReport {
            sandbox_id,
            tenancy,
            kill_operation_id,
            commit_may_land,
        }
    }
}
