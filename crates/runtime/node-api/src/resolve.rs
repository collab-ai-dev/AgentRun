//! What turns a start's registered template or published checkpoint into what the engine
//! fetches: the template's VM and disk, or the checkpoint's closure files and chained disks.
//! Resolving reads the artifact's manifest from where it is published, which is the composing
//! binary's to provide.

use agentrun_error::BoxError;
use agentrun_internal_api::models as internal;
use agentrun_node::{RemoteCheckpoint, RemoteDisk, TemplatePull};

/// Resolves the artifacts a start names that the node may not hold.
pub trait ArtifactResolver: Send + Sync + std::fmt::Debug {
    /// The checkpoint an authorized descriptor names, as the engine fetches it: its closure's
    /// files and the disks the publication stores as chains.
    fn checkpoint(
        &self,
        descriptor: &internal::AuthorizedArtifactDescriptor,
    ) -> Result<(RemoteCheckpoint, Vec<RemoteDisk>), BoxError>;

    /// The registered template `registered` names, booted under `reference`: where it is
    /// published, its VM and its writable disk's base.
    fn template(
        &self,
        registered: &internal::RegisteredTemplateRef,
        reference: &str,
    ) -> Result<TemplatePull, BoxError>;
}
