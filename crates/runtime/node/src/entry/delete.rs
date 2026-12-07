//! Delete of a row: cleanup of a row that holds no run, optionally only at an exact run. It is
//! not a kill: a row that may hold a VM is refused.

use agentrun_identity::{ExecutionGeneration, SandboxId};
use agentrun_node_store::WriterUse;
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::{Access, Engine};
use crate::entry::{Command, check_accepts};
use crate::error::{EngineError, NotFoundSnafu, Result, StoreSnafu};

impl<D: Driver + 'static> Engine<D> {
    /// Removes an ended row; with `generation`, only where the row is at that generation.
    /// Answers whether a row went.
    pub fn delete_row(
        &self,
        sandbox: SandboxId,
        generation: Option<ExecutionGeneration>,
    ) -> Result<bool> {
        let core = &self.core;
        core.check_alive()?;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        let entry = core
            .row_any(&sandbox)?
            .ok_or_else(|| NotFoundSnafu { sandbox }.build())?;
        check_accepts(&entry, Command::DeleteRow)?;
        if let Some(generation) = generation
            && entry.record.execution_generation != generation
        {
            return Err(EngineError::StaleRun {
                sandbox,
                location: snafu::location!(),
            });
        }
        core.check_alive()?;
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Step, |txn| txn.delete_row(&sandbox))
            .context(StoreSnafu)
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Drops this node's row of `artifact` of `tenant`, which nothing will consume here again,
    /// its checkpoint's files and the export a handoff laid out for it: idempotent, answers
    /// whether a row went. A checkpoint a row stands on, an archive owes, or a publication still
    /// works on is refused: the caller's notice raced a consumer. An export that cannot be
    /// reclaimed now is left to the sweep, which reclaims each export with no row.
    pub fn release_artifact(
        &self,
        tenant: agentrun_identity::TenantId,
        artifact: agentrun_identity::ArtifactId,
    ) -> Result<bool> {
        let core = &self.core;
        core.check_alive()?;
        if artifact.tenant() != tenant {
            return Err(EngineError::invalid(format!(
                "artifact {artifact} is not tenant {tenant}'s"
            )));
        }
        let Some(row) = core
            .store
            .node()
            .read(|view| view.artifact(&artifact))
            .context(StoreSnafu)?
        else {
            return Ok(false);
        };
        let stands = core
            .store
            .live_rows()
            .iter()
            .any(|entry| entry.record.checkpoint() == Some(&artifact));
        let archived = !core
            .store
            .node()
            .read(|view| view.archives_of_artifact(&artifact))
            .context(StoreSnafu)?
            .is_empty();
        let published = core
            .store
            .node()
            .read(|view| view.publication_intent(&artifact))
            .context(StoreSnafu)?
            .is_some_and(|row| {
                crate::entry::publish::JobPhase::OWED
                    .contains(&crate::entry::publish::JobPhase::read(&row.phase))
            });
        if stands || archived || published {
            return Err(EngineError::Unsupported {
                what: format!(
                    "a release of artifact {artifact}: a row, an archive or a publication still holds it"
                ),
                location: snafu::location!(),
            });
        }
        drop(row);
        // An export that cannot be reclaimed now is the sweep's once the row is gone.
        if let Err(error) = crate::entry::publish::reclaim_export(core, artifact) {
            tracing::info!(%artifact, %error, "a released artifact's export waits for the sweep");
        }
        if let Ok(record) = crate::entry::create::load_checkpoint(core, &artifact) {
            crate::entry::capture::remove_checkpoint(
                core,
                agentrun_identity::OperationId::new_create(),
                std::path::Path::new(&record.directory),
            )?;
        }
        core.store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                txn.delete_metadata(&crate::entry::recorder::recorded_key(artifact))?;
                txn.delete_metadata(&crate::entry::recorder::recorded_disk_key(artifact))?;
                txn.delete_artifact(&artifact)
            })
            .context(StoreSnafu)
    }
}
