// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum RedisDegradeMode {
    #[serde(rename = "local_rate_limit")]
    LocalRateLimit,
    #[serde(rename = "fail_closed")]
    FailClosed,
}

impl std::fmt::Display for RedisDegradeMode {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::LocalRateLimit => write!(f, "local_rate_limit"),
            Self::FailClosed => write!(f, "fail_closed"),
        }
    }
}

impl Default for RedisDegradeMode {
    fn default() -> RedisDegradeMode {
        Self::LocalRateLimit
    }
}
