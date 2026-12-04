// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationError {
    #[serde(rename = "code")]
    pub code: Code,
    #[serde(rename = "reason")]
    pub reason: models::MigrationReason,
    #[serde(rename = "message")]
    pub message: String,
    #[serde(rename = "retryable")]
    pub retryable: bool,
}

impl MigrationError {
    pub fn new(
        code: Code,
        reason: models::MigrationReason,
        message: String,
        retryable: bool,
    ) -> MigrationError {
        MigrationError {
            code,
            reason,
            message,
            retryable,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Code {
    #[serde(rename = "migration_failed")]
    MigrationFailed,
}

impl Default for Code {
    fn default() -> Code {
        Self::MigrationFailed
    }
}
