//! Delete of a row: cleanup of a row that holds no run, optionally only at an exact run. It is
//! not a kill: a row that may hold a VM is refused.

use agentrun_identity::{ExecutionGeneration, SandboxId};
use agentrun_node_store::WriterUse;
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::{Access, Core, Engine};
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
        check_accepts(core, &entry, Command::DeleteRow)?;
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
    /// whether a row went. A checkpoint a paused sandbox stands on loses its row alone: its files
    /// stay with the sandbox until it ends, and the sweep then removes them as nothing names
    /// them. A checkpoint an archive owes, a publication still works on, an attempt holds in a
    /// custody not yet released, a replica holds or a memory encode owes is refused, each by
    /// name: the caller's notice raced a consumer. An export that cannot be reclaimed now is
    /// left to the sweep, which reclaims each export with no row.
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
        drop(row);
        let (archived, custody, replica, encoding) = core
            .store
            .node()
            .read(|view| {
                // A custody released holds nothing: its rows are history until they age out.
                let custody = match view.custody_checkpoint(&artifact)? {
                    Some(checkpoint) => view.custody(&checkpoint.attempt_id)?.is_some_and(|row| {
                        crate::entry::custody::CustodyPhase::parse(&row.phase)
                            != Some(crate::entry::custody::CustodyPhase::Released)
                    }),
                    None => false,
                };
                Ok((
                    !view.archives_of_artifact(&artifact)?.is_empty(),
                    custody,
                    view.replica_holds(&artifact)?,
                    view.memory_encode(&artifact)?.is_some(),
                ))
            })
            .context(StoreSnafu)?;
        let held = [
            (archived, "an archive"),
            (publication_owed(core, &artifact)?, "a publication"),
            (custody, "an attempt's custody"),
            (replica, "a replica"),
            (encoding, "a memory encode"),
        ]
        .into_iter()
        .find_map(|(holds, what)| holds.then_some(what));
        if let Some(what) = held {
            return Err(EngineError::Unsupported {
                what: format!("a release of artifact {artifact}: {what} still holds it"),
                location: snafu::location!(),
            });
        }
        let stands = core
            .store
            .live_rows()
            .iter()
            .any(|entry| entry.record.checkpoint() == Some(&artifact));
        if stands {
            // The row goes; the files stay with the paused sandbox, whose record names them,
            // until it ends.
            if let Err(error) = crate::entry::publish::reclaim_export(core, artifact) {
                tracing::info!(%artifact, %error, "a released artifact's export waits for the sweep");
            }
            return drop_record(core, artifact);
        }
        drop_checkpoint(core, artifact)
    }
}

/// Whether a publication of `artifact` still owes work.
pub(crate) fn publication_owed<D: Driver + 'static>(
    core: &Core<D>,
    artifact: &agentrun_identity::ArtifactId,
) -> Result<bool> {
    Ok(core
        .store
        .node()
        .read(|view| view.publication_intent(artifact))
        .context(StoreSnafu)?
        .is_some_and(|row| {
            crate::entry::publish::JobPhase::OWED
                .contains(&crate::entry::publish::JobPhase::read(&row.phase))
        }))
}

/// Drops the checkpoint `artifact` at once: the export a handoff laid out for it, its record and
/// the recorder's keys of it, then its files and hold. Answers whether a record went. Files a
/// failure leaves belong to no record, so no later restore or release finds a record naming
/// missing files: the sweep of unclaimed checkpoints takes them, as it reclaims an export that
/// cannot be reclaimed now.
pub(crate) fn drop_checkpoint<D: Driver + 'static>(
    core: &Core<D>,
    artifact: agentrun_identity::ArtifactId,
) -> Result<bool> {
    if let Err(error) = crate::entry::publish::reclaim_export(core, artifact) {
        tracing::info!(%artifact, %error, "a dropped checkpoint's export waits for the sweep");
    }
    let directory = crate::entry::create::load_checkpoint(core, &artifact)
        .ok()
        .map(|record| std::path::PathBuf::from(record.directory));
    let dropped = drop_record(core, artifact)?;
    if let Some(directory) = directory
        && let Err(error) = crate::entry::capture::remove_checkpoint(
            core,
            agentrun_identity::OperationId::new_create(),
            &directory,
        )
    {
        tracing::warn!(%artifact, %error,
            "a dropped checkpoint's files were not removed; the sweep of unclaimed checkpoints takes them");
    }
    Ok(dropped)
}

/// Drops the record of the checkpoint `artifact` and the recorder's keys of it: answers whether
/// a record went.
fn drop_record<D: Driver + 'static>(
    core: &Core<D>,
    artifact: agentrun_identity::ArtifactId,
) -> Result<bool> {
    core.store
        .node()
        .write(WriterUse::StepRecords, |txn| {
            txn.delete_metadata(&crate::entry::recorder::recorded_key(artifact))?;
            txn.delete_metadata(&crate::entry::recorder::image_reads_key(artifact))?;
            txn.delete_artifact(&artifact)
        })
        .context(StoreSnafu)
}

#[cfg(test)]
#[path = "delete.test.rs"]
mod tests;
