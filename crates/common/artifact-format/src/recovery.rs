//! The recovery binding: what makes a checkpoint one sandbox's recovery content.

use agentrun_identity::{ArtifactId, OperationId, SandboxId, Tenancy};

use crate::error::{Result, invalid};

/// The triple (sandbox, tenancy, pause operation) a recovery checkpoint's artifact ID is
/// derived from. Only a node-driven commit carries it; the store recomputes the ID from it and
/// refuses another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecoveryBinding {
    pub sandbox: SandboxId,
    pub tenancy: Tenancy,
    pub operation: OperationId,
}

impl RecoveryBinding {
    /// The artifact ID the binding derives.
    pub fn artifact_id(&self) -> ArtifactId {
        ArtifactId::archive(self.sandbox, self.tenancy.0, self.operation)
    }

    /// Refuses an artifact ID that is not the one the binding derives.
    pub fn check(&self, artifact_id: ArtifactId) -> Result<()> {
        if self.artifact_id() != artifact_id {
            return invalid(
                "a recovery binding",
                format!("derives {}, not {artifact_id}", self.artifact_id()),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "recovery.test.rs"]
mod tests;
