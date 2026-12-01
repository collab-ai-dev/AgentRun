// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorizedArtifactDescriptor {
    #[serde(rename = "kind")]
    pub kind: models::AuthorizedArtifactKind,
    #[serde(rename = "sealed", skip_serializing_if = "Option::is_none")]
    pub sealed: Option<models::SealedArtifactDescriptor>,
    #[serde(rename = "committed", skip_serializing_if = "Option::is_none")]
    pub committed: Option<models::CommittedArtifactDescriptor>,
    #[serde(rename = "ready", skip_serializing_if = "Option::is_none")]
    pub ready: Option<models::ReadyArtifactDescriptor>,
    #[serde(rename = "held", skip_serializing_if = "Option::is_none")]
    pub held: Option<models::HeldArtifactDescriptor>,
}

impl AuthorizedArtifactDescriptor {
    pub fn new(kind: models::AuthorizedArtifactKind) -> AuthorizedArtifactDescriptor {
        AuthorizedArtifactDescriptor {
            kind,
            sealed: None,
            committed: None,
            ready: None,
            held: None,
        }
    }
}
