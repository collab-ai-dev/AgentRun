//! The engine's calls to the cell for the disk versions that are to be durable: what the control
//! store has recorded of one, and which of a version's objects are at the origin already.
//!
//! Only a typed answer says anything about a version. A transport error, a body that does not
//! decode and every refusal are no answer, a `403` too: it may be of the node's certificate,
//! and a version is not given up for that. The engine asks again.

use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_error::BoxError;
use agentrun_identity::CopyId;
use agentrun_internal_api::models as internal;
use agentrun_node::versions::{CommitAnswer, VersionAuthority, VersionCommit};
use agentrun_node_api::cell::{version_commit, version_commit_answer};
use agentrun_remote::copies::{CellCopies, CopyRegistry};
use tokio::runtime::Handle;

use crate::cell::CellClient;
use crate::error::DaemonError;

const COMMIT: &str = "/internal/v1/disk-versions:commit";

/// The calls of a managed node that has a durable origin.
#[derive(Debug)]
pub struct CellVersions {
    client: CellClient,
    copies: CellCopies,
    origin: String,
    runtime: Handle,
}

/// The calls of a node with a cell behind `client` and the durable origin `origin`; none where
/// it lacks either, and every version stays on the node then.
pub fn cell_versions(
    client: Option<&CellClient>,
    origin: Option<&str>,
) -> Option<Arc<dyn VersionAuthority>> {
    let (client, origin) = (client?, origin?);
    let runtime = Handle::current();
    Some(Arc::new(CellVersions::new(client.clone(), origin, runtime)))
}

fn unanswered(reason: impl std::fmt::Display) -> BoxError {
    BoxError::new(DaemonError::refused(format!(
        "the cell said nothing of the disk version: {reason}"
    )))
}

impl CellVersions {
    /// The calls through `client` on `runtime`, for objects at `origin`.
    pub fn new(client: CellClient, origin: &str, runtime: Handle) -> Self {
        CellVersions {
            copies: CellCopies::over(Arc::new(client.clone())),
            client,
            origin: origin.to_owned(),
            runtime,
        }
    }
}

impl VersionAuthority for CellVersions {
    fn available(&self) -> bool {
        true
    }

    fn commit(&self, commit: &VersionCommit<'_>) -> Result<CommitAnswer, BoxError> {
        let request = version_commit(commit, &self.origin).map_err(BoxError::new)?;
        let posted = self.client.post(COMMIT, &request);
        let (status, body) = self.runtime.block_on(posted)?;
        if !status.is_success() {
            let body = String::from_utf8_lossy(&body);
            return Err(unanswered(format!("{COMMIT} answered {status}: {body}")));
        }
        let answer: internal::DiskVersionCommitAnswer =
            serde_json::from_slice(&body).map_err(unanswered)?;
        version_commit_answer(&answer)
            .ok_or_else(|| unanswered(format!("its answer {} is not whole", answer.outcome)))
    }

    fn present(&self, names: &[ObjectName]) -> Result<Vec<Option<CopyId>>, BoxError> {
        (self.runtime).block_on(self.copies.present(&self.origin, names))
    }
}

#[cfg(test)]
#[path = "version_calls.test.rs"]
mod tests;
