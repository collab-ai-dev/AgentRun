// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredRunsSettled {
    /// How many sandboxes of the page ended.
    #[serde(rename = "ended")]
    pub ended: u64,
    /// How many of the page wait for the restore of their replica, or for the end of a restore on this incarnation.
    #[serde(rename = "waiting")]
    pub waiting: u64,
    /// The `after` of the page that follows; null where this page is the last.
    #[serde(rename = "next", deserialize_with = "Option::deserialize")]
    pub next: Option<String>,
    /// No anchor is active at the incarnation any more, and it is not read again.
    #[serde(rename = "settled")]
    pub settled: bool,
}

impl RetiredRunsSettled {
    pub fn new(
        ended: u64,
        waiting: u64,
        next: Option<String>,
        settled: bool,
    ) -> RetiredRunsSettled {
        RetiredRunsSettled {
            ended,
            waiting,
            next,
            settled,
        }
    }
}
