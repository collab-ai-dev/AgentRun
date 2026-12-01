//! The bodies of the node-to-cell calls of an archive (`archives:commit`, `archives:abandon`,
//! `archives:fail`), built from what the node holds: the paused row, the checkpoint's record as
//! its seal wrote it, and its publication's status. The transport and the node's credential
//! are the composing binary's.
//!
//! The node records no compatibility or boot fingerprint of a checkpoint: each is the canonical
//! digest of what the node does record (the backend, the CPU template and the agent wire; the
//! boot shape), so two checkpoints the node could restore alike carry the same one.

use std::collections::HashMap;

use agentrun_identity::Uuid;
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::ArchiveAttempt;
use agentrun_node::{Engine, PublicationStatus};
use agentrun_vmm_driver::Driver;

use crate::error::{NodeApiError, Result};
use crate::record::{Owner, disk_mib, node_record};
use crate::server::NodeApi;
use crate::start::digest_of;

/// The keys of a node record a restore specification carries.
const SPEC_KEYS: [&str; 18] = [
    "template_ref",
    "tools_image",
    "backend",
    "cpu_template",
    "resources",
    "class",
    "limits",
    "labels",
    "effective_lifecycle",
    "effective_network",
    "created_at",
    "vcpus_max",
    "mem_resize",
    "mounts",
    "live_fs",
    "toolkit_mounts",
    "export_path",
    "diagnostics",
];

/// The restore specification of a node record: its keys a restore carries.
pub(crate) fn restore_spec(
    record: &internal::NodeSandboxRecord,
) -> Result<internal::SandboxRestoreSpec> {
    let value = serde_json::to_value(record)
        .map_err(|error| NodeApiError::invalid(format!("a node record: {error}")))?;
    let kept: serde_json::Map<String, serde_json::Value> = value
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, value)| SPEC_KEYS.contains(&key.as_str()) && !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    serde_json::from_value(serde_json::Value::Object(kept))
        .map_err(|error| NodeApiError::invalid(format!("a restore specification: {error}")))
}

fn backend_name(backend: internal::NodeBackend) -> &'static str {
    match backend {
        internal::NodeBackend::Firecracker => "firecracker",
        internal::NodeBackend::CloudHv => "cloud-hv",
        internal::NodeBackend::Simulated => "simulated",
    }
}

/// The archived checkpoint as the commit names it.
fn archive_artifact<D: Driver + 'static>(
    engine: &Engine<D>,
    owner: &Owner,
    attempt: &ArchiveAttempt,
    status: Option<&PublicationStatus>,
) -> Result<internal::ArchiveArtifact> {
    let checkpoint = engine.checkpoint_record(&attempt.artifact)?;
    let content = status
        .and_then(|status| status.content.as_ref())
        .ok_or_else(|| {
            NodeApiError::invalid(format!(
                "the archive of {} has no encoded publication",
                attempt.artifact
            ))
        })?;
    let manifest: internal::ArtifactManifest = serde_json::from_str(&content.manifest)
        .map_err(|error| NodeApiError::invalid(format!("the archive's manifest: {error}")))?;
    let backend = backend_name(owner.backend);
    let agent_wire = format!("{}.0", checkpoint.agent_wire);
    let compatibility = HashMap::from([
        ("backend", backend.to_owned()),
        ("cpu_template", checkpoint.cpu_template.clone()),
        ("agent_wire", agent_wire.clone()),
    ]);
    let copies = status.map(|status| status.copies.as_slice()).unwrap_or(&[]);
    Ok(internal::ArchiveArtifact {
        artifact_id: attempt.artifact.to_string(),
        pause_operation_id: checkpoint.operation_id.uuid(),
        manifest,
        manifest_digest: content.manifest_digest.to_string(),
        compatibility_fingerprint: digest_of("a compatibility", &compatibility)?.to_string(),
        cpu_template: checkpoint.cpu_template.clone(),
        restore_format: internal::RestoreFormat {
            family: backend.to_owned(),
            revision: 1,
            virt: None,
        },
        agent_wire,
        memory_base: None,
        boot_fingerprint: digest_of("a boot shape", &checkpoint.boot_shape)?.to_string(),
        vcpus: checkpoint.size.vcpus(),
        mem_mib: checkpoint.size.mem_mib(),
        disk_mib: checkpoint.disk_mib,
        durable_locations: attempt.location.iter().cloned().collect(),
        memory_chain: content
            .memory_chain
            .as_ref()
            .map(|chain| internal::MemoryChainRef {
                document_digest: chain.to_string(),
            }),
        rootfs_chain: content
            .rootfs_chain
            .as_ref()
            .map(|chain| internal::RootfsChainRef {
                document_digest: chain.to_string(),
            }),
        object_digests: copies.iter().map(|copy| copy.name.to_string()).collect(),
        object_count: content.objects,
    })
}

impl<D: Driver + 'static> NodeApi<D> {
    /// `archives:commit` of `attempt`, whose attempt the node names `attempt_id`.
    pub fn archive_commit(
        &self,
        attempt: &ArchiveAttempt,
        attempt_id: Uuid,
    ) -> Result<internal::ArchiveCommitRequest> {
        let shared = self.shared();
        let engine = &shared.engine;
        let view = engine.get(attempt.sandbox)?;
        let record = node_record(&view, &shared.owner, disk_mib(engine, &view))?;
        let status = engine.publication_status(attempt.artifact)?;
        Ok(internal::ArchiveCommitRequest {
            sandbox_id: attempt.sandbox.to_string(),
            operation_id: attempt.operation.map(|operation| operation.uuid()),
            tenancy: attempt.tenancy.to_string(),
            archive_attempt_id: attempt_id,
            commit_not_after: attempt.commit_not_after_ms,
            network_policy_content: None,
            artifact: archive_artifact(engine, &shared.owner, attempt, status.as_ref())?,
            resume_mode: record
                .resume_mode
                .unwrap_or(internal::ResumeMode::MemoryRestore),
            restore_spec: restore_spec(&record)?,
            expires_at: record.expires_at,
        })
    }
}

/// `archives:abandon` of `attempt`, whose attempt the node names `attempt_id`.
pub fn archive_abandon(
    attempt: &ArchiveAttempt,
    attempt_id: Uuid,
) -> internal::ArchiveAbandonRequest {
    internal::ArchiveAbandonRequest {
        sandbox_id: attempt.sandbox.to_string(),
        artifact_id: attempt.artifact.to_string(),
        tenancy: attempt.tenancy.to_string(),
        archive_attempt_id: attempt_id,
        commit_not_after: attempt.commit_not_after_ms,
    }
}

/// `archives:fail` of an archive an operation owns; none for the node's own archive.
pub fn archive_fail(
    attempt: &ArchiveAttempt,
    reason: &str,
) -> Option<internal::ArchiveFailRequest> {
    let operation = attempt.operation?;
    Some(internal::ArchiveFailRequest {
        operation_id: operation.uuid(),
        sandbox_id: attempt.sandbox.to_string(),
        failure: internal::ArchiveFailure::PublicationFailed,
        outcome: None,
        message: reason.to_owned(),
    })
}

/// The engine's reading of an `archives:commit` answer.
pub fn commit_answer(
    answer: &internal::ArchiveCommitAnswer,
) -> Option<agentrun_node::subsystems::ArchiveAnswer> {
    use agentrun_node::subsystems::ArchiveAnswer as A;
    Some(match answer.outcome {
        internal::ArchiveCommitOutcome::Committed => A::Committed,
        internal::ArchiveCommitOutcome::Superseded => A::Superseded,
        internal::ArchiveCommitOutcome::Deleted => A::Deleted,
        internal::ArchiveCommitOutcome::Abandoned => A::Abandoned,
        internal::ArchiveCommitOutcome::Expired => A::Expired,
        // A refusal is no answer the archive moves on: the node asks again.
        internal::ArchiveCommitOutcome::Refused => return None,
    })
}

/// The engine's reading of an `archives:abandon` answer.
pub fn abandon_answer(
    answer: &internal::ArchiveAbandonAnswer,
) -> agentrun_node::subsystems::ArchiveAnswer {
    use agentrun_node::subsystems::ArchiveAnswer as A;
    match answer.outcome {
        internal::ArchiveAbandonOutcome::Committed => A::Committed,
        internal::ArchiveAbandonOutcome::Abandoned => A::Abandoned,
    }
}

#[cfg(test)]
#[path = "cell.test.rs"]
mod tests;
