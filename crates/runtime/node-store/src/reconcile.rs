//! The reconcile: a failure between a step's two commits leaves a record in the node database
//! that no row stands on. The reconcile drops it at every open and before every pass of history
//! retention.
//!
//! It reads the records first, then the sealing steps, then the rows: a record committed after
//! the records were read is not judged; a record of a step still between its commits is named
//! by its sealing step, registered before the record committed; a step that finished has its
//! row installed before its sealing step ends. Each drop is conditional on the record it judged,
//! so a newer record of the same sandbox is never dropped.

use agentrun_identity::{ArtifactId, SandboxId};

use crate::backend::node_sql;
use crate::error::Result;
use crate::metrics::WriterUse;
use crate::record::EncodeOwner;
use crate::store::NodeStore;

/// What a reconcile dropped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Archives of a checkpoint no row names.
    pub archives: usize,
    /// Pending encodes of a pause whose checkpoint no row names.
    pub memory_encodes: usize,
}

impl ReconcileReport {
    /// Whether nothing was dropped.
    pub fn is_empty(&self) -> bool {
        self.archives == 0 && self.memory_encodes == 0
    }
}

impl NodeStore {
    /// Drops the records of the node database that no row stands on: an archive, or a pause's
    /// pending memory encode, whose checkpoint neither the sandbox's live row nor a sealing step
    /// names.
    pub fn reconcile(&self) -> Result<ReconcileReport> {
        let (archives, encodes) = self
            .node()
            .read(|view| Ok((view.archives()?, view.memory_encodes()?)))?;
        if archives.is_empty() && encodes.is_empty() {
            return Ok(ReconcileReport::default());
        }
        let sealing = self.shared().sealing.snapshot();
        let stands = |sandbox: &SandboxId, artifact: &ArtifactId| {
            sealing
                .iter()
                .any(|step| step.sandbox_id == *sandbox && step.artifact_id == *artifact)
                || self
                    .row(sandbox)
                    .is_some_and(|row| row.record.checkpoint() == Some(artifact))
        };
        let drop_archives: Vec<(SandboxId, ArtifactId)> = archives
            .iter()
            .filter(|archive| !stands(&archive.sandbox_id, &archive.artifact_id))
            .map(|archive| (archive.sandbox_id, archive.artifact_id))
            .collect();
        let drop_encodes: Vec<(ArtifactId, SandboxId)> = encodes
            .iter()
            .filter(|encode| encode.owner == EncodeOwner::Pause)
            .filter(|encode| !stands(&encode.sandbox_id, &encode.artifact_id))
            .map(|encode| (encode.artifact_id, encode.sandbox_id))
            .collect();
        if drop_archives.is_empty() && drop_encodes.is_empty() {
            return Ok(ReconcileReport::default());
        }
        let report = self.node().write(WriterUse::Reconcile, |txn| {
            let mut report = ReconcileReport::default();
            for (sandbox, artifact) in &drop_archives {
                if node_sql::delete_archive_of(txn.conn(), sandbox, artifact)
                    .map_err(|error| txn.writer().sql_error("drop an archive", error))?
                {
                    report.archives += 1;
                }
            }
            for (artifact, sandbox) in &drop_encodes {
                if node_sql::delete_pausing_encode(txn.conn(), artifact, sandbox)
                    .map_err(|error| txn.writer().sql_error("drop an encode", error))?
                {
                    report.memory_encodes += 1;
                }
            }
            Ok(report)
        })?;
        if !report.is_empty() {
            tracing::info!(
                archives = report.archives,
                memory_encodes = report.memory_encodes,
                "the reconcile dropped records no row stands on"
            );
        }
        Ok(report)
    }
}
