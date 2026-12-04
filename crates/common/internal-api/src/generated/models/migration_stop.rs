// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationStop {
    #[serde(rename = "source_ms", deserialize_with = "Option::deserialize")]
    pub source_ms: Option<u64>,
    #[serde(rename = "after_commit_ms", deserialize_with = "Option::deserialize")]
    pub after_commit_ms: Option<u64>,
}

impl MigrationStop {
    pub fn new(source_ms: Option<u64>, after_commit_ms: Option<u64>) -> MigrationStop {
        MigrationStop {
            source_ms,
            after_commit_ms,
        }
    }
}
