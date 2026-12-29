//! The engine's calls to the cell for its disk versions. For those that are to be durable: what
//! the control store has recorded of one, and which of a version's objects are at the origin
//! already. For all of them: what changed, so that a tenant finds them in one list.
//!
//! Only a typed answer says anything about a version. A transport error, a body that does not
//! decode and every refusal are no answer, a `403` too: it may be of the node's certificate,
//! and a version is not given up for that. The engine asks again.

use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_error::BoxError;
use agentrun_identity::{CopyId, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_node::versions::{
    CommitAnswer, ListChange, RosterPage, VersionAuthority, VersionCommit, VersionIndex,
};
use agentrun_node_api::cell::{
    version_commit, version_commit_answer, version_lists_asked, version_report, version_roster,
};
use agentrun_remote::copies::{CellCopies, CopyRegistry};
use tokio::runtime::Handle;

use crate::cell::CellClient;
use crate::error::DaemonError;

const COMMIT: &str = "/internal/v1/disk-versions:commit";
const REPORT: &str = "/internal/v1/disk-versions:report";
const ROSTER: &str = "/internal/v1/disk-versions:roster";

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

/// Posts `request` to `path` and reads its typed answer; anything else is no answer.
fn ask<T: serde::Serialize, A: serde::de::DeserializeOwned>(
    runtime: &Handle,
    client: &CellClient,
    path: &str,
    request: &T,
) -> Result<A, BoxError> {
    let (status, body) = runtime.block_on(client.post(path, request))?;
    if !status.is_success() {
        let body = String::from_utf8_lossy(&body);
        return Err(unanswered(format!("{path} answered {status}: {body}")));
    }
    serde_json::from_slice(&body).map_err(unanswered)
}

/// The calls of a managed node for the lists that a tenant reads of its versions. They need no
/// origin: most versions are on their node alone.
#[derive(Debug)]
pub struct CellIndex {
    client: CellClient,
    runtime: Handle,
}

impl CellIndex {
    /// The calls through `client` on `runtime`.
    pub fn new(client: CellClient, runtime: Handle) -> Self {
        CellIndex { client, runtime }
    }

    fn asked<T: serde::Serialize>(
        &self,
        path: &str,
        request: &T,
    ) -> Result<Vec<SandboxId>, BoxError> {
        let answer: internal::DiskVersionReportAnswer =
            ask(&self.runtime, &self.client, path, request)?;
        version_lists_asked(&answer)
            .ok_or_else(|| unanswered("it asks for the versions of what is no sandbox"))
    }
}

impl VersionIndex for CellIndex {
    fn available(&self) -> bool {
        true
    }

    fn ready(&self) -> bool {
        // A client that no registration is told of has none to wait for.
        (self.client.registration()).is_none_or(|registration| registration.is_registered())
    }

    fn report(&self, changes: &[(SandboxId, ListChange)]) -> Result<Vec<SandboxId>, BoxError> {
        self.asked(REPORT, &version_report(changes).map_err(BoxError::new)?)
    }

    fn roster(&self, page: &RosterPage) -> Result<Vec<SandboxId>, BoxError> {
        self.asked(ROSTER, &version_roster(page))
    }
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
        let answer: internal::DiskVersionCommitAnswer =
            ask(&self.runtime, &self.client, COMMIT, &request)?;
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
