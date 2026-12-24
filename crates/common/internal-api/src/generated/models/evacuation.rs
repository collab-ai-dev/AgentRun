// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evacuation {
    #[serde(rename = "node_id")]
    pub node_id: String,
    #[serde(rename = "instance_uid")]
    pub instance_uid: agentrun_identity::Uuid,
    #[serde(rename = "state")]
    pub state: models::EvacuationState,
    #[serde(rename = "started_at")]
    pub started_at: i64,
    #[serde(rename = "deadline_at")]
    pub deadline_at: i64,
    #[serde(rename = "on_timeout", skip_serializing_if = "Option::is_none")]
    pub on_timeout: Option<models::HandoffOnTimeout>,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
    #[serde(rename = "started")]
    pub started: u64,
    #[serde(rename = "remaining", deserialize_with = "Option::deserialize")]
    pub remaining: Option<u64>,
    #[serde(rename = "observed_at", deserialize_with = "Option::deserialize")]
    pub observed_at: Option<i64>,
    #[serde(rename = "failures")]
    pub failures: Vec<models::EvacuationFailure>,
    #[serde(rename = "failures_dropped")]
    pub failures_dropped: u64,
    #[serde(
        rename = "admission_open_since",
        deserialize_with = "Option::deserialize"
    )]
    pub admission_open_since: Option<i64>,
}

impl Evacuation {
    pub fn new(
        node_id: String,
        instance_uid: agentrun_identity::Uuid,
        state: models::EvacuationState,
        started_at: i64,
        deadline_at: i64,
        updated_at: i64,
        started: u64,
        remaining: Option<u64>,
        observed_at: Option<i64>,
        failures: Vec<models::EvacuationFailure>,
        failures_dropped: u64,
        admission_open_since: Option<i64>,
    ) -> Evacuation {
        Evacuation {
            node_id,
            instance_uid,
            state,
            started_at,
            deadline_at,
            on_timeout: None,
            updated_at,
            started,
            remaining,
            observed_at,
            failures,
            failures_dropped,
            admission_open_since,
        }
    }
}
