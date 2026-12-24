//! The API servers' directory, as the worker reads it: which run of a sandbox callers are led to.
//! It is a hint, and nothing here writes it.

use std::sync::Arc;

use agentrun_cp_derived::{DerivedBackend, DerivedConfig, HintState};
use agentrun_internal_api::models::ActiveAnchor;

/// Reads the directory of the cell.
pub struct DirectoryReader<B> {
    backend: Arc<B>,
    config: DerivedConfig,
}

impl<B> std::fmt::Debug for DirectoryReader<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirectoryReader").finish_non_exhaustive()
    }
}

impl<B: DerivedBackend> DirectoryReader<B> {
    /// A reader over the backend that the API servers write.
    pub fn new(backend: Arc<B>, config: DerivedConfig) -> Self {
        DirectoryReader { backend, config }
    }

    /// Whether callers were led to the run that the pending restore of `anchor` makes: the
    /// directory names it, as one that serves. It may have done work since that only its node knows
    /// of. A directory that cannot be read names nothing.
    pub async fn was_handed_out(&self, anchor: &ActiveAnchor) -> bool {
        let key = self.config.sandbox_key(&anchor.sandbox_id);
        let Ok(Some(entry)) = self.backend.read(&key, &anchor.sandbox_id).await else {
            return false;
        };
        let owner = &entry.version.owner;
        owner.node_id == anchor.owner.node_id
            && owner.instance == anchor.owner.instance_uid.to_string()
            && anchor.tenancy.parse() == Ok(entry.version.tenancy)
            && entry.state != HintState::Restoring
    }
}
