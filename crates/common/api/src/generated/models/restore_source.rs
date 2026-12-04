// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// RestoreSource : A start from a checkpoint.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreSource {
    #[serde(rename = "kind")]
    pub kind: Kind,
    #[serde(rename = "from")]
    pub from: models::RestoreFrom,
    /// A template version (`owner/name@N`), a template name (`owner/name`: the latest version, or for a startup restore the highest version with a ready startup checkpoint), or a bare name.
    #[serde(rename = "template")]
    pub template: String,
    #[serde(rename = "remote_memory", skip_serializing_if = "Option::is_none")]
    pub remote_memory: Option<Vec<models::RemoteMemoryBackend>>,
    #[serde(rename = "root", skip_serializing_if = "Option::is_none")]
    pub root: Option<Vec<models::RootfsRealization>>,
}

impl RestoreSource {
    /// A start from a checkpoint.
    pub fn new(kind: Kind, from: models::RestoreFrom, template: String) -> RestoreSource {
        RestoreSource {
            kind,
            from,
            template,
            remote_memory: None,
            root: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "restore")]
    Restore,
}

impl Default for Kind {
    fn default() -> Kind {
        Self::Restore
    }
}
