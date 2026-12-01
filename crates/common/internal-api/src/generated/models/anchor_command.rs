// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AnchorCommand {
    ResumeAnchorCommand(models::ResumeAnchorCommand),
    RevertAnchorCommand(models::RevertAnchorCommand),
    ConfirmAnchorCommand(models::ConfirmAnchorCommand),
    DeleteAnchorCommand(models::DeleteAnchorCommand),
}

impl Default for AnchorCommand {
    fn default() -> Self {
        Self::ResumeAnchorCommand(Default::default())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Command {
    #[serde(rename = "delete")]
    Delete,
}

impl Default for Command {
    fn default() -> Command {
        Self::Delete
    }
}
