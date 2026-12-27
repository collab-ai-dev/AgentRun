//! `agentrund claims`: the rows of the node's store whose claim on a checkpoint directory does not
//! read. One such row keeps the node from removing any unclaimed checkpoint; the operator looks at
//! it here and deletes it. It runs beside the node, which sees the deletion at its next sweep.

use std::path::Path;

use agentrun_error::BoxError;
use agentrun_node::claims::{claimed_directory, ended_phases};
use agentrun_node_store::{ClaimsFile, StoreError, StoredClaim};

use crate::error::{DaemonError, Result};

/// The most of a row's body that is shown.
const SHOWN_BYTES: usize = 1_024;

/// A claim that does not read, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadableClaim {
    /// The row.
    pub claim: StoredClaim,
    /// Why its body names no directory.
    pub reason: String,
}

impl UnreadableClaim {
    /// The row's name on the command line: its table and its key.
    pub fn name(&self) -> String {
        format!("{}/{}", self.claim.table.as_str(), self.claim.key)
    }
}

impl std::fmt::Display for UnreadableClaim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let body = &self.claim.body;
        let shown = &body[..body.len().min(SHOWN_BYTES)];
        write!(
            f,
            "{} ({}): {}\n  {} bytes: {}",
            self.name(),
            self.claim.state,
            self.reason,
            body.len(),
            shown.escape_ascii()
        )
    }
}

fn refused(error: StoreError) -> DaemonError {
    DaemonError::component("read the claims of the node's store", BoxError::new(error))
}

fn open(system_dir: &Path) -> Result<ClaimsFile> {
    ClaimsFile::open(system_dir).map_err(refused)
}

fn read(file: &ClaimsFile) -> Result<Vec<UnreadableClaim>> {
    let claims = file.read(&ended_phases()).map_err(refused)?;
    Ok(claims
        .into_iter()
        .filter_map(|claim| {
            let reason = claimed_directory(&claim).err()?;
            Some(UnreadableClaim { claim, reason })
        })
        .collect())
}

/// The claims of the store in `system_dir` that do not read.
pub fn unreadable(system_dir: &Path) -> Result<Vec<UnreadableClaim>> {
    read(&open(system_dir)?)
}

/// Deletes the row `name` (`<table>/<key>`) of the store in `system_dir`. A row that reads is
/// refused: its checkpoint is claimed.
pub fn delete(system_dir: &Path, name: &str) -> Result<UnreadableClaim> {
    let file = open(system_dir)?;
    let found = read(&file)?
        .into_iter()
        .find(|claim| claim.name() == name)
        .ok_or_else(|| {
            DaemonError::refused(format!("{name} is no row whose claim does not read"))
        })?;
    if !file.delete(&found.claim).map_err(refused)? {
        return Err(DaemonError::refused(format!(
            "{name} changed while it was looked at: look at it again"
        )));
    }
    Ok(found)
}

#[cfg(test)]
#[path = "claims.test.rs"]
mod tests;
