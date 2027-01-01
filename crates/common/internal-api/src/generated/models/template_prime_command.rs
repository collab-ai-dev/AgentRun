// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// TemplatePrimeCommand : A command of a startup build. One that does not exit with 0 within its time fails the build.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplatePrimeCommand {
    #[serde(rename = "argv")]
    pub argv: Vec<String>,
    /// The most that the commands of one start name together is 600000.
    #[serde(rename = "timeout_ms")]
    pub timeout_ms: u32,
}

impl TemplatePrimeCommand {
    /// A command of a startup build. One that does not exit with 0 within its time fails the build.
    pub fn new(argv: Vec<String>, timeout_ms: u32) -> TemplatePrimeCommand {
        TemplatePrimeCommand { argv, timeout_ms }
    }
}
